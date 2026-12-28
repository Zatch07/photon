//! Windows Core Audio (WASAPI) per-application session enumeration and muting.
//!
//! Uses `IAudioSessionManager2` + `ISimpleAudioVolume` with zero external drivers
//! and zero Admin privileges. Sessions muted by Photon are tracked by PID and
//! automatically restored when hosting stops or Photon exits (without unmuting
//! apps the user had already muted manually).

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use windows::core::{Interface, PWSTR};
use windows::Win32::Foundation::{CloseHandle, RPC_E_CHANGED_MODE};
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::audio::is_excluded;
use crate::models::AudioAppStream;

static MUTED_PIDS: OnceLock<Mutex<HashSet<u32>>> = OnceLock::new();

fn muted_pids() -> &'static Mutex<HashSet<u32>> {
    MUTED_PIDS.get_or_init(|| Mutex::new(HashSet::new()))
}

struct ComGuard(bool);

impl ComGuard {
    fn init() -> Result<Self, String> {
        // Safety: standard COM initialization for this thread; balanced by Drop.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            Ok(Self(true))
        } else if hr == RPC_E_CHANGED_MODE {
            // Thread already initialized COM in STA mode — safe to proceed without uninitializing.
            Ok(Self(false))
        } else {
            Err(format!("CoInitializeEx failed: {hr:?}"))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Lists all active audio playback apps on the default Windows output device.
pub fn list_sessions(excluded_apps: &[String]) -> Vec<AudioAppStream> {
    let _com = match ComGuard::init() {
        Ok(g) => g,
        Err(err) => {
            tracing::debug!(%err, "Failed to initialize COM for audio session listing");
            return Vec::new();
        }
    };

    let current_pid = std::process::id();
    let mut seen_names = HashSet::new();
    let mut streams = Vec::new();

    with_session_enumerator(|session_mgr| {
        let enumerator = unsafe { session_mgr.GetSessionEnumerator() }.ok()?;
        let count = unsafe { enumerator.GetCount() }.ok()?;

        for idx in 0..count {
            let Ok(control) = (unsafe { enumerator.GetSession(idx) }) else {
                continue;
            };
            let Ok(control2) = control.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let pid = unsafe { control2.GetProcessId() }.unwrap_or(0);
            if pid == 0 || pid == current_pid {
                continue;
            }

            let binary = process_exe_name(pid);
            let display = control_display_name(&control2);
            let name = derive_friendly_name(binary.as_deref(), display.as_deref());
            if name.is_empty() || !seen_names.insert(name.to_lowercase()) {
                continue;
            }

            let excluded = is_excluded(&name, binary.as_deref(), excluded_apps);
            streams.push(AudioAppStream {
                id: pid.to_string(),
                name,
                binary,
                excluded,
            });
        }
        Some(())
    });

    streams.sort_by_key(|a| a.name.to_lowercase());
    streams
}

/// Finds the top-level (root) PID for the first running Windows process matching `excluded_apps`.
/// Walking up `parent_pid` ensures `PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE` catches
/// multi-process apps like Discord/Vesktop/Chrome instead of only a child audio helper.
pub fn find_excluded_root_pid(excluded_apps: &[String]) -> Option<u32> {
    if excluded_apps.is_empty() {
        return None;
    }

    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?;
    let mut entries = std::collections::HashMap::<u32, (u32, String)>::new();
    let mut pe = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };

    if unsafe { Process32FirstW(snapshot, &mut pe) }.is_ok() {
        loop {
            let end = pe
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(pe.szExeFile.len());
            let exe = String::from_utf16_lossy(&pe.szExeFile[..end]);
            entries.insert(pe.th32ProcessID, (pe.th32ParentProcessID, exe));
            if unsafe { Process32NextW(snapshot, &mut pe) }.is_err() {
                break;
            }
        }
    }
    let _ = unsafe { CloseHandle(snapshot) };

    let current_pid = std::process::id();
    let mut matches: Vec<(u32, String)> = entries
        .iter()
        .filter(|(&pid, (_, exe))| {
            pid != 0 && pid != current_pid && is_excluded(exe, Some(exe), excluded_apps)
        })
        .map(|(&pid, (_, exe))| (pid, exe.to_lowercase()))
        .collect();
    matches.sort_by_key(|(pid, _)| *pid);

    let (start_pid, exe_lower) = matches.into_iter().next()?;
    let mut cur = start_pid;
    let mut visited = HashSet::new();
    while visited.insert(cur) {
        let Some(&(parent_pid, _)) = entries.get(&cur) else {
            break;
        };
        if parent_pid == 0 || parent_pid == cur {
            break;
        }
        let Some((_, ref p_name)) = entries.get(&parent_pid) else {
            break;
        };
        if p_name.eq_ignore_ascii_case(&exe_lower) {
            cur = parent_pid;
        } else {
            break;
        }
    }
    Some(cur)
}

/// Mutes active Windows audio sessions matching `excluded_apps`.
/// Only records PIDs that were previously unmuted so restoration never overrides user mutes.
#[allow(dead_code)]
pub fn mute_matching_sessions(excluded_apps: &[String]) {
    if excluded_apps.is_empty() {
        return;
    }
    let Ok(_com) = ComGuard::init() else {
        return;
    };

    let current_pid = std::process::id();
    let mut newly_muted = Vec::new();

    with_session_enumerator(|session_mgr| {
        let enumerator = unsafe { session_mgr.GetSessionEnumerator() }.ok()?;
        let count = unsafe { enumerator.GetCount() }.ok()?;

        for idx in 0..count {
            let Ok(control) = (unsafe { enumerator.GetSession(idx) }) else {
                continue;
            };
            let Ok(control2) = control.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let pid = unsafe { control2.GetProcessId() }.unwrap_or(0);
            if pid == 0 || pid == current_pid {
                continue;
            }

            let binary = process_exe_name(pid);
            let display = control_display_name(&control2);
            let name = derive_friendly_name(binary.as_deref(), display.as_deref());
            if !is_excluded(&name, binary.as_deref(), excluded_apps) {
                continue;
            }

            let Ok(volume) = control.cast::<ISimpleAudioVolume>() else {
                continue;
            };
            let already_muted = unsafe { volume.GetMute() }
                .map(|b| b.as_bool())
                .unwrap_or(false);
            if already_muted {
                continue;
            }

            if unsafe { volume.SetMute(true, std::ptr::null()) }.is_ok() {
                tracing::info!(pid, app = %name, "Muted Windows app audio for Host session");
                newly_muted.push(pid);
            }
        }
        Some(())
    });

    if !newly_muted.is_empty() {
        if let Ok(mut set) = muted_pids().lock() {
            for pid in newly_muted {
                set.insert(pid);
            }
        }
    }
}

/// Restores (unmutes) every Windows audio session that Photon previously muted.
pub fn restore_muted_sessions() {
    let pids: Vec<u32> = {
        let Ok(mut set) = muted_pids().lock() else {
            return;
        };
        if set.is_empty() {
            return;
        }
        set.drain().collect()
    };

    let Ok(_com) = ComGuard::init() else {
        return;
    };

    with_session_enumerator(|session_mgr| {
        let enumerator = unsafe { session_mgr.GetSessionEnumerator() }.ok()?;
        let count = unsafe { enumerator.GetCount() }.ok()?;

        for idx in 0..count {
            let Ok(control) = (unsafe { enumerator.GetSession(idx) }) else {
                continue;
            };
            let Ok(control2) = control.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let pid = unsafe { control2.GetProcessId() }.unwrap_or(0);
            if !pids.contains(&pid) {
                continue;
            }
            if let Ok(volume) = control.cast::<ISimpleAudioVolume>() {
                if unsafe { volume.SetMute(false, std::ptr::null()) }.is_ok() {
                    tracing::info!(pid, "Restored Windows app audio");
                }
            }
        }
        Some(())
    });
}

/// Unmutes a specific matching app when the user unchecks it mid-session.
pub fn unmute_matching_app(app_name: &str) {
    let needle = [app_name.to_owned()];
    let Ok(_com) = ComGuard::init() else {
        return;
    };
    let mut unmuted = Vec::new();

    with_session_enumerator(|session_mgr| {
        let enumerator = unsafe { session_mgr.GetSessionEnumerator() }.ok()?;
        let count = unsafe { enumerator.GetCount() }.ok()?;

        for idx in 0..count {
            let Ok(control) = (unsafe { enumerator.GetSession(idx) }) else {
                continue;
            };
            let Ok(control2) = control.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let pid = unsafe { control2.GetProcessId() }.unwrap_or(0);
            if pid == 0 {
                continue;
            }
            let was_muted_by_photon = muted_pids()
                .lock()
                .map(|s| s.contains(&pid))
                .unwrap_or(false);
            if !was_muted_by_photon {
                continue;
            }

            let binary = process_exe_name(pid);
            let display = control_display_name(&control2);
            let name = derive_friendly_name(binary.as_deref(), display.as_deref());
            if !is_excluded(&name, binary.as_deref(), &needle) {
                continue;
            }

            if let Ok(volume) = control.cast::<ISimpleAudioVolume>() {
                if unsafe { volume.SetMute(false, std::ptr::null()) }.is_ok() {
                    unmuted.push(pid);
                }
            }
        }
        Some(())
    });

    if !unmuted.is_empty() {
        if let Ok(mut set) = muted_pids().lock() {
            for pid in unmuted {
                set.remove(&pid);
            }
        }
    }
}

fn with_session_enumerator<F>(f: F)
where
    F: FnOnce(&IAudioSessionManager2) -> Option<()>,
{
    unsafe {
        let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return;
        };
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
            return;
        };
        let Ok(session_mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
            return;
        };
        let _ = f(&session_mgr);
    }
}

fn process_exe_name(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        let filename = full.rsplit(['\\', '/']).next()?.trim();
        if filename.is_empty() {
            None
        } else {
            Some(filename.to_owned())
        }
    }
}

fn control_display_name(control2: &IAudioSessionControl2) -> Option<String> {
    unsafe {
        let raw = control2.GetDisplayName().ok()?;
        let text = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const _));
        text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
    }
}

fn derive_friendly_name(binary: Option<&str>, display: Option<&str>) -> String {
    if let Some(d) = display.filter(|s| !s.starts_with('@') && !s.is_empty()) {
        return d.to_owned();
    }
    if let Some(bin) = binary {
        let stripped = bin
            .strip_suffix(".exe")
            .or_else(|| bin.strip_suffix(".EXE"))
            .unwrap_or(bin);
        if !stripped.is_empty() {
            return stripped.to_owned();
        }
    }
    String::new()
}

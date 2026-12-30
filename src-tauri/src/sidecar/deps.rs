//! Cross-platform detection and guided installation of Sunshine and Moonlight.
//! Supports Windows (`winget`), macOS (`brew`), Arch Linux / CachyOS (`pacman` / `paru` / `yay`),
//! and Ubuntu / Debian / other Linux distros (`flatpak` / `apt`).

use std::path::{Path, PathBuf};

use crate::error::{AppError, AppResult};
use crate::models::DependencyStatus;

/// Minimum file size (1 MiB) to treat a binary as a real Sunshine/Moonlight executable
/// rather than a CI/dev placeholder stub (~140 KiB on Windows).
pub const MIN_REAL_BINARY_BYTES: u64 = 1_048_576;

/// Direct download URL for the patched Windows Sunshine installer (adds `excluded_audio_pid`
/// WASAPI Process Loopback support for zero-driver per-app stream audio muting).
pub const PATCHED_SUNSHINE_INSTALLER_URL: &str =
    "https://github.com/Zatch07/patched-Sunshine-for-windows/releases/download/photon-win-latest/Sunshine-Windows-installer.exe";

/// Locates a real `sunshine` executable on the host system.
pub fn find_sunshine() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["sunshine.exe", "sunshine"]
    } else {
        &["sunshine"]
    };
    let extras: &[&str] = if cfg!(windows) {
        &[
            r"C:\Program Files\Sunshine\sunshine.exe",
            r"C:\Program Files (x86)\Sunshine\sunshine.exe",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/opt/homebrew/bin/sunshine",
            "/usr/local/bin/sunshine",
            "/Applications/Sunshine.app/Contents/MacOS/sunshine",
        ]
    } else {
        &["/usr/bin/sunshine", "/usr/local/bin/sunshine"]
    };
    locate_binary(names, extras)
}

/// Locates a real `moonlight` / `moonlight-qt` executable on the host system.
pub fn find_moonlight() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["Moonlight.exe", "moonlight.exe", "moonlight"]
    } else {
        &["moonlight-qt", "moonlight"]
    };
    let extras: &[&str] = if cfg!(windows) {
        &[
            r"C:\Program Files\Moonlight Game Streaming\Moonlight.exe",
            r"C:\Program Files (x86)\Moonlight Game Streaming\Moonlight.exe",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/Applications/Moonlight.app/Contents/MacOS/Moonlight",
            "/opt/homebrew/bin/moonlight",
            "/usr/local/bin/moonlight",
        ]
    } else {
        &[
            "/usr/bin/moonlight-qt",
            "/usr/bin/moonlight",
            "/usr/local/bin/moonlight-qt",
            "/usr/local/bin/moonlight",
        ]
    };
    locate_binary(names, extras)
}

/// Checks system installs (and optional Flatpak installs on Linux) plus Host virtual gamepad
/// support (Windows ViGEmBus, Linux `/dev/uinput`, macOS client-ready status), and builds the
/// right distro-specific installation command for anything missing.
pub fn check_dependencies() -> DependencyStatus {
    let sunshine = find_sunshine().or_else(|| find_flatpak("dev.lizardbyte.app.Sunshine"));
    let moonlight = find_moonlight().or_else(|| find_flatpak("com.moonlight_stream.Moonlight"));
    let (gamepad_installed, gamepad_supported, gamepad_label, gamepad_detail) =
        check_gamepad_support();

    let (platform_id, platform_label) = detect_platform();
    let need_gamepad = gamepad_supported && !gamepad_installed;
    let install_command = build_install_command(
        &platform_id,
        sunshine.is_none(),
        moonlight.is_none(),
        need_gamepad,
    );
    let sunshine_kms_ready = check_sunshine_kms_cap(sunshine.as_deref());
    let blackhole_installed = check_blackhole_2ch_installed();
    let sunshine_patched_audio = check_sunshine_has_process_loopback(sunshine.as_deref());
    let macos_input_ready = check_macos_input_permission();
    let (recommended_linux_capture, recommended_linux_capture_reason) =
        detect_recommended_linux_capture(sunshine.as_deref());
    let auto_install_supported = !install_command.is_empty();

    DependencyStatus {
        sunshine_installed: sunshine.is_some(),
        sunshine_path: sunshine.map(|p| p.display().to_string()),
        moonlight_installed: moonlight.is_some(),
        moonlight_path: moonlight.map(|p| p.display().to_string()),
        gamepad_installed,
        gamepad_supported,
        gamepad_label,
        gamepad_detail,
        sunshine_kms_ready,
        blackhole_installed,
        sunshine_patched_audio,
        macos_input_ready,
        recommended_linux_capture,
        recommended_linux_capture_reason,
        platform_id,
        platform_label,
        install_command,
        auto_install_supported,
    }
}

/// Automatically selects the most reliable Linux Sunshine capture backend based on
/// virtual GPU detection (VMware/VirtualBox/QEMU), `cap_sys_admin` availability, and
/// active desktop/compositor (`Hyprland`, `KDE`, `GNOME`, `X11`).
pub fn detect_recommended_linux_capture(
    sunshine_path: Option<&Path>,
) -> (Option<String>, Option<String>) {
    #[cfg(target_os = "linux")]
    {
        let kms_ready = check_sunshine_kms_cap(sunshine_path);
        let is_vm = is_linux_virtual_gpu();
        let session_type = std::env::var("XDG_SESSION_TYPE")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let desktop = std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let is_wayland = session_type == "wayland" || std::env::var_os("WAYLAND_DISPLAY").is_some();
        let is_hyprland =
            std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() || desktop.contains("hyprland");
        let is_kde = desktop.contains("kde") || desktop.contains("plasma");

        if is_vm {
            if is_wayland {
                return (
                    Some("portal".to_owned()),
                    Some("VM virtual GPU + Wayland detected".to_owned()),
                );
            }
            return (
                Some("x11".to_owned()),
                Some("VM virtual GPU + X11 detected".to_owned()),
            );
        }

        if kms_ready {
            return (
                Some("kms".to_owned()),
                Some("Real GPU with CAP_SYS_ADMIN (works across Hyprland/KDE/GNOME/X11)".to_owned()),
            );
        }

        if is_kde && is_wayland {
            return (
                Some("portal".to_owned()),
                Some("KDE Wayland (grant KMS permission for lowest latency)".to_owned()),
            );
        }

        if is_hyprland {
            return (
                Some("portal".to_owned()),
                Some("Hyprland without CAP_SYS_ADMIN (grant KMS permission to switch to kms)".to_owned()),
            );
        }

        if is_wayland {
            return (
                Some("portal".to_owned()),
                Some("Wayland without CAP_SYS_ADMIN (grant KMS permission for kms)".to_owned()),
            );
        }

        if session_type == "x11" {
            return (
                Some("x11".to_owned()),
                Some("X11 session detected".to_owned()),
            );
        }

        (
            Some("auto".to_owned()),
            Some("Using Sunshine default auto-detection".to_owned()),
        )
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = sunshine_path;
        (None, None)
    }
}

#[cfg(target_os = "linux")]
fn is_linux_virtual_gpu() -> bool {
    if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
        for entry in entries.flatten() {
            let vendor_path = entry.path().join("device").join("vendor");
            if let Ok(raw) = std::fs::read_to_string(vendor_path) {
                let v = raw.trim().to_ascii_lowercase();
                // VMware (0x15ad), VirtIO (0x1af4), Bochs/QEMU (0x1234), VirtualBox (0x80ee).
                if matches!(v.as_str(), "0x15ad" | "0x1af4" | "0x1234" | "0x80ee") {
                    return true;
                }
            }
        }
    }
    for dmi in [
        "/sys/class/dmi/id/sys_vendor",
        "/sys/class/dmi/id/product_name",
    ] {
        if let Ok(raw) = std::fs::read_to_string(dmi) {
            let lower = raw.to_ascii_lowercase();
            if ["vmware", "virtualbox", "qemu", "kvm", "bochs", "hyper-v"]
                .iter()
                .any(|sig| lower.contains(sig))
            {
                return true;
            }
        }
    }
    false
}

/// Automatically picks the most reliable Sunshine hardware encoder on Linux.
/// On real AMD (`0x1002`) / Intel (`0x8086`) GPUs without NVIDIA, prefers `vaapi`
/// because Sunshine probes `vulkan` first and `hevc_vulkan` on AMD RADV can
/// emit black frames under KMS capture.
pub fn detect_recommended_linux_encoder() -> Option<&'static str> {
    #[cfg(target_os = "linux")]
    {
        if is_linux_virtual_gpu() {
            return None;
        }
        let mut has_nvidia = false;
        let mut has_amd_or_intel = false;
        if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
            for entry in entries.flatten() {
                let vendor_path = entry.path().join("device").join("vendor");
                if let Ok(raw) = std::fs::read_to_string(vendor_path) {
                    match raw.trim().to_ascii_lowercase().as_str() {
                        "0x10de" => has_nvidia = true,
                        "0x1002" | "0x8086" => has_amd_or_intel = true,
                        _ => {}
                    }
                }
            }
        }
        if has_amd_or_intel && !has_nvidia {
            return Some("vaapi");
        }
        None
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Checks whether the installed Windows `sunshine.exe` includes Photon's
/// `excluded_audio_pid` WASAPI Process Loopback patch.
/// Always returns `true` on Linux/macOS where the Windows patch does not apply.
pub fn check_sunshine_has_process_loopback(sunshine_path: Option<&Path>) -> bool {
    #[cfg(target_os = "windows")]
    {
        let Some(path) = sunshine_path else {
            return false;
        };
        const NEEDLE: &[u8] = b"excluded_audio_pid";
        let Ok(mut file) = std::fs::File::open(path) else {
            return false;
        };
        use std::io::Read;
        let mut buf = vec![0u8; 256 * 1024];
        let mut carry = Vec::new();
        while let Ok(n) = file.read(&mut buf) {
            if n == 0 {
                break;
            }
            let mut window = Vec::with_capacity(carry.len() + n);
            window.extend_from_slice(&carry);
            window.extend_from_slice(&buf[..n]);
            if window.windows(NEEDLE.len()).any(|w| w == NEEDLE) {
                return true;
            }
            let keep = NEEDLE.len().saturating_sub(1).min(window.len());
            carry.clear();
            carry.extend_from_slice(&window[window.len() - keep..]);
        }
        false
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = sunshine_path;
        true
    }
}

/// On Windows, opens a visible PowerShell window that stops/uninstalls any existing
/// standalone Sunshine, downloads the forked Sunshine installer (`excluded_audio_pid`
/// WASAPI Process Loopback), and launches it.
pub fn launch_patched_sunshine_installer() -> AppResult<()> {
    #[cfg(target_os = "windows")]
    {
        let script = format!(
            "$Host.UI.RawUI.WindowTitle = 'Photon — Forked Sunshine Installer'; \
             $ErrorActionPreference = 'Continue'; \
             Write-Host 'Stopping any running Sunshine service...' -ForegroundColor Cyan; \
             Stop-Service SunshineService -Force -ErrorAction SilentlyContinue; \
             sc.exe stop SunshineService | Out-Null; \
             taskkill /F /IM sunshine.exe 2>$null | Out-Null; \
             $roots = @('HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*','HKLM:\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*','HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*'); \
             $found = Get-ItemProperty $roots -ErrorAction SilentlyContinue | Where-Object {{ $_.DisplayName -match '^Sunshine' }}; \
             foreach ($app in $found) {{ \
               Write-Host ('Uninstalling existing ' + $app.DisplayName + '...') -ForegroundColor Yellow; \
               $u = $app.UninstallString; \
               if ($u -match '\\{{[0-9A-Fa-f-]+\\}}') {{ Start-Process msiexec.exe -ArgumentList ('/x ' + $matches[0] + ' /qn /norestart') -Wait }} \
               elseif ($u) {{ $exe = $u.Trim('\"'); if ($exe -match 'unins.*\\.exe') {{ Start-Process $exe -ArgumentList '/VERYSILENT /NORESTART' -Wait }} else {{ Start-Process cmd.exe -ArgumentList ('/c ' + $u) -Wait }} }} \
             }}; \
             $out = Join-Path $env:TEMP 'Sunshine-Windows-installer.exe'; \
             Write-Host 'Downloading forked Sunshine (WASAPI Process Loopback)...' -ForegroundColor Cyan; \
             try {{ \
               Invoke-WebRequest -Uri '{PATCHED_SUNSHINE_INSTALLER_URL}' -OutFile $out -UseBasicParsing; \
               Write-Host 'Launching forked Sunshine installer...' -ForegroundColor Green; \
               Start-Process $out -Wait; \
               Write-Host ''; \
               Write-Host 'Done! Return to Photon and click Re-check.' -ForegroundColor Green; \
             }} catch {{ \
               Write-Host ('Could not download forked Sunshine: ' + $_.Exception.Message) -ForegroundColor Red; \
               Write-Host 'If the GitHub Action on Zatch07/patched-Sunshine-for-windows is still building, wait for it to finish and try again.' -ForegroundColor Yellow; \
             }}; \
             Pause"
        );
        std::process::Command::new("powershell")
            .args(["-NoExit", "-ExecutionPolicy", "Bypass", "-Command", &script])
            .spawn()
            .map_err(|e| AppError::Internal(format!("Failed to launch PowerShell: {e}")))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(())
    }
}

/// Checks whether macOS has granted Post Event (mouse/keyboard injection) access to Photon.
/// On macOS 27.2.1 this is **Device Control and Data Access**; on older macOS it is **Accessibility**.
/// Always returns `true` on Windows/Linux.
pub fn check_macos_input_permission() -> bool {
    #[cfg(target_os = "macos")]
    {
        #[link(name = "CoreGraphics", kind = "framework")]
        extern "C" {
            fn CGPreflightPostEventAccess() -> bool;
        }
        unsafe { CGPreflightPostEventAccess() }
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// Prompts macOS for Post Event (mouse/keyboard) access and opens the Privacy & Security pane
/// (macOS 27.2.1 redirects `Privacy_Accessibility` to **Device Control and Data Access**).
pub fn request_macos_input_permission() -> AppResult<bool> {
    #[cfg(target_os = "macos")]
    {
        #[link(name = "CoreGraphics", kind = "framework")]
        extern "C" {
            fn CGRequestPostEventAccess() -> bool;
        }
        let granted = unsafe { CGRequestPostEventAccess() };
        if !granted {
            let _ = std::process::Command::new("open")
                .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
                .spawn();
        }
        Ok(granted)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(true)
    }
}

/// Checks whether BlackHole 2ch is installed on macOS (for per-app stream audio routing).
/// Always returns `true` on Windows/Linux where BlackHole does not apply.
pub fn check_blackhole_2ch_installed() -> bool {
    #[cfg(target_os = "macos")]
    {
        if Path::new("/Library/Audio/Plug-Ins/HAL/BlackHole2ch.driver").exists() {
            return true;
        }
        std::process::Command::new("brew")
            .args(["list", "--cask", "blackhole-2ch"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// Opens macOS Terminal to install BlackHole 2ch via Homebrew.
pub fn launch_blackhole_installer() -> AppResult<()> {
    #[cfg(target_os = "macos")]
    {
        if check_blackhole_2ch_installed() {
            return Ok(());
        }
        let osa = "tell application \"Terminal\" to do script \"brew install blackhole-2ch; echo; echo 'Done! Restart CoreAudio (or reboot your Mac), then return to Photon and click Re-check.'\"";
        std::process::Command::new("osascript")
            .args(["-e", osa])
            .spawn()
            .map_err(|e| AppError::Internal(format!("Failed to launch Terminal for BlackHole 2ch: {e}")))?;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}

/// Checks whether the installed Linux `sunshine` binary has `cap_sys_admin`
/// required for `capture = kms` (bypasses Hyprland/KDE/GNOME compositors).
/// Always returns `true` on Windows/macOS where KMS does not apply.
pub fn check_sunshine_kms_cap(sunshine_path: Option<&Path>) -> bool {
    #[cfg(target_os = "linux")]
    {
        let Some(path) = sunshine_path else {
            return false;
        };
        if path.to_string_lossy().starts_with("flatpak:") {
            return false;
        }
        let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        std::process::Command::new("getcap")
            .arg(&target)
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).to_ascii_lowercase().contains("cap_sys_admin"))
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = sunshine_path;
        true
    }
}

/// Returns the Linux shell command to grant `cap_sys_admin+p` for `capture = kms`.
pub fn grant_sunshine_kms_command(sunshine_path: &Path) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        if sunshine_path.to_string_lossy().starts_with("flatpak:") {
            return None;
        }
        let target = std::fs::canonicalize(sunshine_path).unwrap_or_else(|_| sunshine_path.to_path_buf());
        let escaped = target.to_string_lossy().replace('\'', "'\\''");
        Some(format!("sudo setcap cap_sys_admin+p '{escaped}'"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = sunshine_path;
        None
    }
}

/// Checks whether Host-side virtual gamepad support is ready for the current OS.
/// Returns `(installed, host_supported, label, detail)`.
fn check_gamepad_support() -> (bool, bool, String, String) {
    #[cfg(target_os = "windows")]
    {
        let installed = check_vigembus_windows();
        let detail = if installed {
            "ViGEmBus driver detected (Xbox 360 / DualShock 4 ready)".to_owned()
        } else {
            "ViGEmBus missing (install via winget for Host controller support)".to_owned()
        };
        (
            installed,
            true,
            "ViGEmBus (Host Gamepads)".to_owned(),
            detail,
        )
    }

    #[cfg(target_os = "linux")]
    {
        let writable = std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/uinput")
            .is_ok();
        let detail = if writable {
            "/dev/uinput is writable (multi-controller ready)".to_owned()
        } else {
            "/dev/uinput needs input group access (log out & back in after)".to_owned()
        };
        (
            writable,
            true,
            "Linux uinput (Host Gamepads)".to_owned(),
            detail,
        )
    }

    #[cfg(target_os = "macos")]
    {
        (
            false,
            false,
            "Gamepad Support (macOS)".to_owned(),
            "Client controllers work out of the box; Host virtual gamepads require a signed DriverKit extension.".to_owned(),
        )
    }
}

#[cfg(target_os = "windows")]
fn check_vigembus_windows() -> bool {
    let paths = [
        r"C:\Windows\System32\drivers\ViGEmBus.sys",
        r"C:\Program Files\Nefarius Software Solutions\ViGEmBus",
        r"C:\Program Files\Nefarius Software Solutions\ViGEm Bus Driver",
    ];
    if paths.iter().any(|p| Path::new(p).exists()) {
        return true;
    }
    let mut cmd = std::process::Command::new("sc");
    crate::sidecar::hide_console_window(&mut cmd);
    cmd.args(["query", "ViGEmBus"])
        .output()
        .map(|out| {
            let text = String::from_utf8_lossy(&out.stdout).to_ascii_uppercase();
            text.contains("RUNNING") || text.contains("STOPPED")
        })
        .unwrap_or(false)
}

/// Launches the platform's native installer command in a visible terminal window so
/// the user sees download progress and can approve OS prompts (UAC / sudo).
pub fn launch_installer(status: &DependencyStatus) -> AppResult<()> {
    let need_gamepad = status.gamepad_supported && !status.gamepad_installed;
    if status.sunshine_installed && status.moonlight_installed && !need_gamepad {
        return Ok(());
    }
    if status.install_command.is_empty() {
        return Err(AppError::Internal(
            "No automatic installer command available for this platform".into(),
        ));
    }

    #[cfg(target_os = "windows")]
    {
        let script = format!(
            "$Host.UI.RawUI.WindowTitle = 'Photon Dependency Installer'; Write-Host 'Installing missing streaming engines...' -ForegroundColor Cyan; {}; Write-Host ''; Write-Host 'Done! Return to Photon and click Re-check.' -ForegroundColor Green; Pause",
            status.install_command
        );
        std::process::Command::new("powershell")
            .args(["-NoExit", "-Command", &script])
            .spawn()
            .map_err(|e| AppError::Internal(format!("Failed to launch PowerShell installer: {e}")))?;
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        let escaped = status.install_command.replace('"', "\\\"");
        let osa = format!(
            "tell application \"Terminal\" to do script \"{escaped}; echo; echo 'Done! Return to Photon and click Re-check.'\""
        );
        std::process::Command::new("osascript")
            .args(["-e", &osa])
            .spawn()
            .map_err(|e| AppError::Internal(format!("Failed to launch Terminal installer: {e}")))?;
        return Ok(());
    }

    #[cfg(target_os = "linux")]
    {
        let shell_cmd = format!(
            "{}; echo ''; echo 'Done! Press Enter to close and return to Photon.'; read -r _",
            status.install_command
        );
        if spawn_linux_terminal(&shell_cmd) {
            return Ok(());
        }
        Err(AppError::Internal(format!(
            "Could not detect a terminal emulator. Run manually:\n{}",
            status.install_command
        )))
    }
}

fn locate_binary(names: &[&str], extras: &[&str]) -> Option<PathBuf> {
    let self_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));

    // Check explicit standard install directories first so system Sunshine/Moonlight
    // always wins over anything accidentally in PATH or Photon's own directory.
    for raw in extras {
        let candidate = PathBuf::from(raw);
        if is_real_file(&candidate) {
            return Some(candidate);
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            // Skip empty/relative PATH segments (which caused cwd=Some("") -> os error 123 on Windows).
            if dir.as_os_str().is_empty() || !dir.is_absolute() {
                continue;
            }
            if self_dir.as_deref() == Some(dir.as_path()) {
                continue;
            }
            for name in names {
                let candidate = dir.join(name);
                if is_real_file(&candidate) {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn is_real_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.is_file() && m.len() >= MIN_REAL_BINARY_BYTES)
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn find_flatpak(app_id: &str) -> Option<PathBuf> {
    let ok = std::process::Command::new("flatpak")
        .args(["info", app_id])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        Some(PathBuf::from(format!("flatpak:{app_id}")))
    } else {
        None
    }
}

#[cfg(not(target_os = "linux"))]
fn find_flatpak(_app_id: &str) -> Option<PathBuf> {
    None
}

fn detect_platform() -> (String, String) {
    #[cfg(target_os = "windows")]
    {
        ("windows".to_owned(), "Windows".to_owned())
    }
    #[cfg(target_os = "macos")]
    {
        ("macos".to_owned(), "macOS".to_owned())
    }
    #[cfg(target_os = "linux")]
    {
        let raw = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
        let lower = raw.to_lowercase();
        if lower.contains("id=cachyos") || lower.contains("cachyos") {
            return ("cachyos".to_owned(), "CachyOS (Arch Linux)".to_owned());
        }
        if lower.contains("id=arch") || lower.contains("id_like=arch") || lower.contains("id_like=\"arch") {
            return ("arch".to_owned(), "Arch Linux".to_owned());
        }
        if lower.contains("id=ubuntu") {
            return ("ubuntu".to_owned(), "Ubuntu / Debian".to_owned());
        }
        if lower.contains("id=debian") || lower.contains("id_like=debian") {
            return ("debian".to_owned(), "Debian / Ubuntu".to_owned());
        }
        if lower.contains("id=fedora") {
            return ("fedora".to_owned(), "Fedora".to_owned());
        }
        ("linux".to_owned(), "Linux".to_owned())
    }
}

fn build_install_command(
    platform_id: &str,
    need_sunshine: bool,
    need_moonlight: bool,
    need_gamepad: bool,
) -> String {
    if !need_sunshine && !need_moonlight && !need_gamepad {
        return String::new();
    }

    match platform_id {
        "windows" => {
            let mut cmds = Vec::new();
            if need_sunshine {
                cmds.push("winget install -e --id LizardByte.Sunshine --accept-source-agreements --accept-package-agreements");
            }
            if need_moonlight {
                cmds.push("winget install -e --id MoonlightGameStreamingProject.Moonlight --accept-source-agreements --accept-package-agreements");
            }
            if need_gamepad {
                cmds.push("winget install -e --id ViGEm.ViGEmBus --accept-source-agreements --accept-package-agreements");
            }
            cmds.join("; ")
        }
        "macos" => {
            let mut cmds = Vec::new();
            if need_sunshine {
                cmds.push("brew install lizardbyte/homebrew/sunshine");
            }
            if need_moonlight {
                cmds.push("brew install --cask moonlight");
            }
            cmds.join(" && ")
        }
        "cachyos" => {
            let mut cmds = Vec::new();
            let mut pkgs = Vec::new();
            if need_sunshine {
                pkgs.push("sunshine");
            }
            if need_moonlight {
                pkgs.push("moonlight-qt");
            }
            if !pkgs.is_empty() {
                // CachyOS ships sunshine & moonlight-qt in its repos; fall back to AUR helper if needed.
                cmds.push(format!(
                    "if command -v paru >/dev/null 2>&1; then paru -S --needed {}; else sudo pacman -S --needed {}; fi",
                    pkgs.join(" "),
                    pkgs.join(" ")
                ));
            }
            if need_sunshine {
                cmds.push(
                    "if command -v sunshine >/dev/null 2>&1; then sudo setcap cap_sys_admin+p \"$(readlink -f \"$(command -v sunshine)\")\"; fi".to_owned(),
                );
            }
            if need_gamepad {
                cmds.push(
                    "sudo usermod -aG input \"$USER\" && echo 'Granted input group access for /dev/uinput — log out and back in to apply.'".to_owned(),
                );
            }
            cmds.join(" && ")
        }
        "arch" => {
            let mut cmds = Vec::new();
            if need_moonlight {
                cmds.push("sudo pacman -S --needed moonlight-qt".to_owned());
            }
            if need_sunshine {
                cmds.push(
                    "if command -v paru >/dev/null 2>&1; then paru -S --needed sunshine; elif command -v yay >/dev/null 2>&1; then yay -S --needed sunshine; else flatpak install -y flathub dev.lizardbyte.app.Sunshine; fi".to_owned(),
                );
                cmds.push(
                    "if command -v sunshine >/dev/null 2>&1; then sudo setcap cap_sys_admin+p \"$(readlink -f \"$(command -v sunshine)\")\"; fi".to_owned(),
                );
            }
            if need_gamepad {
                cmds.push(
                    "sudo usermod -aG input \"$USER\" && echo 'Granted input group access for /dev/uinput — log out and back in to apply.'".to_owned(),
                );
            }
            cmds.join(" && ")
        }
        "ubuntu" | "debian" | "fedora" | "linux" => {
            let mut cmds = Vec::new();
            let mut apps = Vec::new();
            if need_sunshine {
                apps.push("dev.lizardbyte.app.Sunshine");
            }
            if need_moonlight {
                apps.push("com.moonlight_stream.Moonlight");
            }
            if !apps.is_empty() {
                cmds.push(format!("flatpak install -y flathub {}", apps.join(" ")));
            }
            if need_gamepad {
                cmds.push(
                    "sudo usermod -aG input \"$USER\" && echo 'Granted input group access for /dev/uinput — log out and back in to apply.'".to_owned(),
                );
            }
            cmds.join(" && ")
        }
        _ => String::new(),
    }
}

#[cfg(target_os = "linux")]
pub fn launch_shell_in_terminal(shell_cmd: &str) -> bool {
    spawn_linux_terminal(shell_cmd)
}

#[cfg(target_os = "linux")]
fn spawn_linux_terminal(shell_cmd: &str) -> bool {
    // Respect $TERMINAL first (commonly configured on Hyprland / CachyOS / Arch).
    if let Ok(env_term) = std::env::var("TERMINAL") {
        let term = env_term.trim();
        if !term.is_empty() && locate_binary(&[term], &[]).is_some() {
            let mut cmd = std::process::Command::new(term);
            let lower = term.to_ascii_lowercase();
            if lower.contains("wezterm") {
                cmd.args(["start", "--", "sh", "-c"]);
            } else if lower.contains("gnome-terminal") {
                cmd.args(["--", "sh", "-c"]);
            } else if lower.contains("xfce4-terminal") {
                cmd.arg("-e");
            } else if lower.contains("kitty") || lower.contains("foot") {
                cmd.args(["sh", "-c"]);
            } else {
                cmd.args(["-e", "sh", "-c"]);
            }
            cmd.arg(shell_cmd);
            if cmd.spawn().is_ok() {
                return true;
            }
        }
    }

    let candidates: &[(&str, &[&str])] = &[
        ("konsole", &["-e", "sh", "-c"]),
        ("kitty", &["sh", "-c"]),
        ("alacritty", &["-e", "sh", "-c"]),
        ("ghostty", &["-e", "sh", "-c"]),
        ("wezterm", &["start", "--", "sh", "-c"]),
        ("gnome-terminal", &["--", "sh", "-c"]),
        ("xfce4-terminal", &["-e"]),
        ("cosmic-term", &["-e", "sh", "-c"]),
        ("foot", &["sh", "-c"]),
        ("xterm", &["-e", "sh", "-c"]),
    ];

    for (term, args) in candidates {
        let found = locate_binary(&[term], &[]).is_some();
        if !found {
            continue;
        }
        let mut cmd = std::process::Command::new(term);
        cmd.args(*args);
        cmd.arg(shell_cmd);
        if cmd.spawn().is_ok() {
            return true;
        }
    }
    false
}

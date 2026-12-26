//! Zero-dependency cross-platform "Start Photon on Login" helper.
//!
//! - **Windows:** Writes/removes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Photon`.
//! - **Linux:** Writes/removes `$XDG_CONFIG_HOME/autostart/photon.desktop` (fallback `~/.config/autostart`).
//! - **macOS:** Writes/removes `~/Library/LaunchAgents/dev.photon.streaming.plist`.

use crate::error::{AppError, AppResult};

#[cfg(target_os = "windows")]
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(target_os = "windows")]
const RUN_VALUE: &str = "Photon";

pub fn is_enabled() -> bool {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("reg");
        crate::sidecar::hide_console_window(&mut cmd);
        cmd.args(["query", RUN_KEY, "/v", RUN_VALUE])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    #[cfg(target_os = "linux")]
    {
        linux_desktop_path().map(|p| p.exists()).unwrap_or(false)
    }

    #[cfg(target_os = "macos")]
    {
        macos_plist_path().map(|p| p.exists()).unwrap_or(false)
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        false
    }
}

pub fn set_enabled(enabled: bool) -> AppResult<()> {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("reg");
        crate::sidecar::hide_console_window(&mut cmd);
        if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| AppError::Internal(format!("Could not locate Photon exe: {e}")))?;
            let data = format!("\"{}\"", exe.display());
            cmd.args(["add", RUN_KEY, "/v", RUN_VALUE, "/t", "REG_SZ", "/d", &data, "/f"]);
        } else {
            cmd.args(["delete", RUN_KEY, "/v", RUN_VALUE, "/f"]);
        }
        let out = cmd
            .output()
            .map_err(|e| AppError::Internal(format!("Failed updating Windows startup key: {e}")))?;
        if enabled && !out.status.success() {
            return Err(AppError::Internal(format!(
                "Could not enable Start on Login: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    {
        let path = linux_desktop_path()
            .ok_or_else(|| AppError::Internal("Could not resolve autostart directory".into()))?;
        if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| AppError::Internal(format!("Could not locate Photon binary: {e}")))?;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let content = format!(
                "[Desktop Entry]\nType=Application\nName=Photon\nComment=Lightweight P2P game streaming\nExec=\"{}\"\nIcon=photon\nTerminal=false\nCategories=Game;Network;\nX-GNOME-Autostart-enabled=true\n",
                exe.display()
            );
            std::fs::write(&path, content)?;
        } else if path.exists() {
            std::fs::remove_file(&path)?;
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        let path = macos_plist_path()
            .ok_or_else(|| AppError::Internal("Could not resolve LaunchAgents directory".into()))?;
        if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| AppError::Internal(format!("Could not locate Photon binary: {e}")))?;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let content = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key><string>dev.photon.streaming</string>\n  <key>ProgramArguments</key><array><string>{}</string></array>\n  <key>RunAtLoad</key><true/>\n</dict>\n</plist>\n",
                exe.display()
            );
            std::fs::write(&path, content)?;
        } else if path.exists() {
            std::fs::remove_file(&path)?;
        }
        Ok(())
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        let _ = enabled;
        Err(AppError::Internal("Start on Login is not supported on this OS".into()))
    }
}

#[cfg(target_os = "linux")]
fn linux_desktop_path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))?;
    Some(base.join("autostart").join("photon.desktop"))
}

#[cfg(target_os = "macos")]
fn macos_plist_path() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from)?;
    Some(
        home.join("Library")
            .join("LaunchAgents")
            .join("dev.photon.streaming.plist"),
    )
}

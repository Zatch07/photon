pub mod deps;
pub mod moonlight;
pub mod sunshine;

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_plugin_shell::process::CommandChild;
use tauri_plugin_shell::ShellExt;
use tokio::task::AbortHandle;

use crate::audio;
use crate::error::{AppError, AppResult};
use crate::models::{InputPermissions, StreamingSettings};

enum RunningProcess {
    Sidecar(CommandChild),
    System(std::process::Child),
}

impl RunningProcess {
    fn id(&self) -> u32 {
        match self {
            RunningProcess::Sidecar(c) => c.pid(),
            RunningProcess::System(c) => c.id(),
        }
    }

    fn kill(self) -> std::io::Result<()> {
        match self {
            RunningProcess::Sidecar(c) => c.kill().map_err(std::io::Error::other),
            RunningProcess::System(mut c) => c.kill(),
        }
    }
}

/// Manages live `sunshine` and `moonlight` processes (either bundled sidecars or
/// system-installed binaries) and guarantees clean teardown on exit.
#[derive(Default)]
pub struct SidecarManager {
    sunshine_child: Mutex<Option<RunningProcess>>,
    moonlight_child: Mutex<Option<RunningProcess>>,
    pairing_task: Mutex<Option<AbortHandle>>,
}

impl std::fmt::Debug for SidecarManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SidecarManager")
            .field("sunshine_running", &self.is_sunshine_running())
            .field("moonlight_running", &self.is_moonlight_running())
            .finish_non_exhaustive()
    }
}

impl SidecarManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_sunshine_running(&self) -> bool {
        self.sunshine_child
            .lock()
            .map(|c| c.is_some())
            .unwrap_or(false)
    }

    pub fn is_moonlight_running(&self) -> bool {
        self.moonlight_child
            .lock()
            .map(|c| c.is_some())
            .unwrap_or(false)
    }

    /// Configures & spawns Sunshine (prefers system install if bundled sidecar is a stub),
    /// applies PipeWire audio exclusions, and starts the auto-pairing watcher.
    pub async fn start_sunshine_host(
        &self,
        app: &AppHandle,
        permissions: InputPermissions,
        streaming: &StreamingSettings,
        excluded_audio_apps: &[String],
        peer_username: String,
    ) -> AppResult<String> {
        self.stop_sunshine();

        let runtime_dir = app
            .path()
            .app_data_dir()
            .map_err(|e| AppError::Internal(format!("Failed to resolve app data dir: {e}")))?
            .join("sunshine");

        let virtual_sink = audio::apply_capture_exclusions(excluded_audio_apps);
        let (conf_path, creds) = sunshine::prepare_sunshine_files(
            &runtime_dir,
            permissions,
            streaming,
            virtual_sink.as_deref(),
        )?;

        let conf_arg = conf_path.to_string_lossy().to_string();
        let proc = if let Some(system_bin) = deps::find_sunshine() {
            seed_system_sunshine_creds(&system_bin, &conf_arg, &creds);
            let child = std::process::Command::new(&system_bin)
                .arg(&conf_arg)
                .spawn()
                .map_err(|e| AppError::Internal(format!("Failed to start Sunshine: {e}")))?;
            RunningProcess::System(child)
        } else if has_real_bundled_sidecar("sunshine") {
            let _ = sunshine::ensure_sunshine_creds(app, &conf_path, &creds).await;
            let (_rx, child) = app
                .shell()
                .sidecar("sunshine")
                .map_err(|e| AppError::Internal(format!("Sunshine sidecar unavailable: {e}")))?
                .arg(&conf_arg)
                .spawn()
                .map_err(|e| AppError::Internal(format!("Failed to spawn Sunshine sidecar: {e}")))?;
            RunningProcess::Sidecar(child)
        } else {
            return Err(AppError::NotFound(
                "Sunshine is not installed. Use Settings → Streaming Engines to install it.".into(),
            ));
        };

        let pid = proc.id();
        if let Ok(mut guard) = self.sunshine_child.lock() {
            *guard = Some(proc);
        }
        tracing::info!(pid, "Started Sunshine bound to 127.0.0.1");

        let pin = sunshine::generate_pairing_pin();
        let pin_for_task = pin.clone();
        let join = tokio::spawn(async move {
            if let Err(err) = sunshine::auto_approve_pairing(
                creds,
                pin_for_task,
                peer_username,
                Duration::from_secs(45),
            )
            .await
            {
                tracing::warn!(%err, "Sunshine auto-pairing did not complete");
            }
        });

        if let Ok(mut task_guard) = self.pairing_task.lock() {
            *task_guard = Some(join.abort_handle());
        }

        Ok(pin)
    }

    /// Pairs (when a one-time PIN is provided) and launches Moonlight targeting `127.0.0.1`.
    pub async fn start_moonlight_client(
        &self,
        app: &AppHandle,
        streaming: &StreamingSettings,
        pairing_pin: Option<&str>,
    ) -> AppResult<()> {
        self.stop_moonlight();

        let stream_args = moonlight::stream_args(moonlight::DEFAULT_APP_NAME, streaming);

        let proc = if let Some(system_bin) = deps::find_moonlight() {
            if let Some(pin) = pairing_pin.filter(|p| !p.trim().is_empty()) {
                let pair_args = moonlight::pair_args(pin.trim());
                let _ = tokio::process::Command::new(&system_bin)
                    .args(&pair_args)
                    .output()
                    .await;
            }
            let child = std::process::Command::new(&system_bin)
                .args(&stream_args)
                .spawn()
                .map_err(|e| AppError::Internal(format!("Failed to start Moonlight: {e}")))?;
            RunningProcess::System(child)
        } else if has_real_bundled_sidecar("moonlight") {
            if let Some(pin) = pairing_pin.filter(|p| !p.trim().is_empty()) {
                let pair_args = moonlight::pair_args(pin.trim());
                let _ = app
                    .shell()
                    .sidecar("moonlight")
                    .map_err(|e| AppError::Internal(format!("Moonlight sidecar unavailable: {e}")))?
                    .args(pair_args)
                    .output()
                    .await;
            }
            let (_rx, child) = app
                .shell()
                .sidecar("moonlight")
                .map_err(|e| AppError::Internal(format!("Moonlight sidecar unavailable: {e}")))?
                .args(stream_args)
                .spawn()
                .map_err(|e| AppError::Internal(format!("Failed to spawn Moonlight sidecar: {e}")))?;
            RunningProcess::Sidecar(child)
        } else {
            return Err(AppError::NotFound(
                "Moonlight is not installed. Use Settings → Streaming Engines to install it.".into(),
            ));
        };

        let pid = proc.id();
        if let Ok(mut guard) = self.moonlight_child.lock() {
            *guard = Some(proc);
        }
        tracing::info!(pid, "Started Moonlight targeting 127.0.0.1");
        Ok(())
    }

    pub fn stop_sunshine(&self) {
        if let Ok(mut task) = self.pairing_task.lock() {
            if let Some(handle) = task.take() {
                handle.abort();
            }
        }
        if let Ok(mut guard) = self.sunshine_child.lock() {
            if let Some(child) = guard.take() {
                let pid = child.id();
                if let Err(err) = child.kill() {
                    tracing::warn!(pid, %err, "Failed to kill Sunshine");
                } else {
                    tracing::info!(pid, "Stopped Sunshine");
                }
            }
        }
    }

    pub fn stop_moonlight(&self) {
        if let Ok(mut guard) = self.moonlight_child.lock() {
            if let Some(child) = guard.take() {
                let pid = child.id();
                if let Err(err) = child.kill() {
                    tracing::warn!(pid, %err, "Failed to kill Moonlight");
                } else {
                    tracing::info!(pid, "Stopped Moonlight");
                }
            }
        }
    }

    /// Terminates both managed streaming child processes cleanly.
    pub fn stop_all(&self) {
        self.stop_sunshine();
        self.stop_moonlight();
    }
}

fn has_real_bundled_sidecar(base_name: &str) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(dir) = exe.parent() else {
        return false;
    };
    let filename = if cfg!(windows) {
        format!("{base_name}.exe")
    } else {
        base_name.to_owned()
    };
    let candidate: PathBuf = dir.join(filename);
    std::fs::metadata(candidate)
        .map(|m| m.is_file() && m.len() >= deps::MIN_REAL_BINARY_BYTES)
        .unwrap_or(false)
}

fn seed_system_sunshine_creds(
    bin: &PathBuf,
    conf_arg: &str,
    creds: &sunshine::SunshineCredentials,
) {
    let ok = std::process::Command::new(bin)
        .args([conf_arg, "--creds", &creds.username, &creds.password])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        let _ = std::process::Command::new(bin)
            .args(["creds", &creds.username, &creds.password])
            .status();
    }
}

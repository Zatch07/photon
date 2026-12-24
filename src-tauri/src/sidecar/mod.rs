pub mod moonlight;
pub mod sunshine;

use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_plugin_shell::process::CommandChild;
use tauri_plugin_shell::ShellExt;
use tokio::task::AbortHandle;

use crate::audio;
use crate::error::{AppError, AppResult};
use crate::models::{InputPermissions, StreamingSettings};

/// Manages live `sunshine` and `moonlight` sidecar child processes and guarantees
/// clean teardown on disconnect or application exit.
#[derive(Default)]
pub struct SidecarManager {
    sunshine_child: Mutex<Option<CommandChild>>,
    moonlight_child: Mutex<Option<CommandChild>>,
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

    /// Configures & spawns the `sunshine` host sidecar bound to `127.0.0.1`,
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

        // Best-effort credential seed (non-fatal if binary not yet placed in dev).
        let _ = sunshine::ensure_sunshine_creds(app, &conf_path, &creds).await;

        let (_rx, child) = app
            .shell()
            .sidecar("sunshine")
            .map_err(|e| AppError::Internal(format!("Sunshine sidecar unavailable: {e}")))?
            .arg(conf_path.to_string_lossy().to_string())
            .spawn()
            .map_err(|e| AppError::Internal(format!("Failed to spawn Sunshine sidecar: {e}")))?;

        let pid = child.pid();
        if let Ok(mut guard) = self.sunshine_child.lock() {
            *guard = Some(child);
        }
        tracing::info!(pid, "Started Sunshine sidecar bound to 127.0.0.1");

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

    /// Pairs (when a one-time PIN is provided) and launches the `moonlight` sidecar
    /// targeting `127.0.0.1` over the active QUIC tunnel.
    pub async fn start_moonlight_client(
        &self,
        app: &AppHandle,
        streaming: &StreamingSettings,
        pairing_pin: Option<&str>,
    ) -> AppResult<()> {
        self.stop_moonlight();

        if let Some(pin) = pairing_pin.filter(|p| !p.trim().is_empty()) {
            let pair_args = moonlight::pair_args(pin.trim());
            tracing::info!("Pairing Moonlight sidecar against 127.0.0.1");
            let pair_output = app
                .shell()
                .sidecar("moonlight")
                .map_err(|e| AppError::Internal(format!("Moonlight sidecar unavailable: {e}")))?
                .args(pair_args)
                .output()
                .await
                .map_err(|e| AppError::Internal(format!("Failed to run moonlight pair: {e}")))?;

            if !pair_output.status.success() {
                tracing::warn!(
                    code = ?pair_output.status.code(),
                    stderr = %String::from_utf8_lossy(&pair_output.stderr),
                    "moonlight pair returned non-zero (continuing to stream in case already paired)"
                );
            }
        }

        let stream_args = moonlight::stream_args(moonlight::DEFAULT_APP_NAME, streaming);
        let (_rx, child) = app
            .shell()
            .sidecar("moonlight")
            .map_err(|e| AppError::Internal(format!("Moonlight sidecar unavailable: {e}")))?
            .args(stream_args)
            .spawn()
            .map_err(|e| AppError::Internal(format!("Failed to spawn Moonlight sidecar: {e}")))?;

        let pid = child.pid();
        if let Ok(mut guard) = self.moonlight_child.lock() {
            *guard = Some(child);
        }
        tracing::info!(pid, "Started Moonlight sidecar targeting 127.0.0.1");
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
                let pid = child.pid();
                if let Err(err) = child.kill() {
                    tracing::warn!(pid, %err, "Failed to kill Sunshine sidecar");
                } else {
                    tracing::info!(pid, "Stopped Sunshine sidecar");
                }
            }
        }
    }

    pub fn stop_moonlight(&self) {
        if let Ok(mut guard) = self.moonlight_child.lock() {
            if let Some(child) = guard.take() {
                let pid = child.pid();
                if let Err(err) = child.kill() {
                    tracing::warn!(pid, %err, "Failed to kill Moonlight sidecar");
                } else {
                    tracing::info!(pid, "Stopped Moonlight sidecar");
                }
            }
        }
    }

    /// Terminates both managed sidecar child processes cleanly.
    pub fn stop_all(&self) {
        self.stop_sunshine();
        self.stop_moonlight();
    }
}

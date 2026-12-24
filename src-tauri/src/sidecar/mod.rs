pub mod moonlight;
pub mod sunshine;

use std::sync::Mutex;

/// Tracks active `sunshine` and `moonlight` sidecar processes and guarantees
/// clean teardown on application exit.
#[derive(Debug, Default)]
pub struct SidecarManager {
    sunshine_pid: Mutex<Option<u32>>,
    moonlight_pid: Mutex<Option<u32>>,
}

impl SidecarManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_sunshine_running(&self) -> bool {
        self.sunshine_pid
            .lock()
            .map(|pid| pid.is_some())
            .unwrap_or(false)
    }

    pub fn is_moonlight_running(&self) -> bool {
        self.moonlight_pid
            .lock()
            .map(|pid| pid.is_some())
            .unwrap_or(false)
    }

    /// Terminates any managed sidecar child processes (wired to actual handles in Phase 4).
    pub fn stop_all(&self) {
        if let Ok(mut pid) = self.sunshine_pid.lock() {
            if let Some(p) = pid.take() {
                tracing::info!(pid = p, "Stopping Sunshine sidecar");
            }
        }
        if let Ok(mut pid) = self.moonlight_pid.lock() {
            if let Some(p) = pid.take() {
                tracing::info!(pid = p, "Stopping Moonlight sidecar");
            }
        }
    }
}

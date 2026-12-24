use std::sync::Arc;

use tokio::sync::RwLock;

use crate::models::{AppMode, InputPermissions};
use crate::net::presence::PresenceTracker;
use crate::net::NetworkHandle;
use crate::sidecar::SidecarManager;
use crate::storage::Storage;

/// Shared application state managed by Tauri.
pub struct AppState {
    pub storage: Arc<Storage>,
    pub mode: Arc<RwLock<AppMode>>,
    pub presence: Arc<PresenceTracker>,
    pub network: RwLock<Option<NetworkHandle>>,
    pub sidecars: SidecarManager,
    pub active_session: RwLock<Option<ActiveSession>>,
}

/// Tracks the currently active streaming session (used in Phases 3–4).
#[derive(Debug, Clone)]
pub struct ActiveSession {
    pub session_id: String,
    pub peer_endpoint_id: String,
    pub peer_username: String,
    pub role: AppMode,
    pub permissions: InputPermissions,
}

impl AppState {
    pub fn new(storage: Storage) -> Self {
        let initial_mode = storage
            .get_settings()
            .map(|s| s.default_mode)
            .unwrap_or_default();

        Self {
            storage: Arc::new(storage),
            mode: Arc::new(RwLock::new(initial_mode)),
            presence: Arc::new(PresenceTracker::new()),
            network: RwLock::new(None),
            sidecars: SidecarManager::new(),
            active_session: RwLock::new(None),
        }
    }
}

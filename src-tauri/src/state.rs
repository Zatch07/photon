use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::{oneshot, RwLock};

use crate::models::{ActiveSessionInfo, AppMode, InputPermissions};
use crate::net::presence::PresenceTracker;
use crate::net::protocol::SessionResponse;
use crate::net::tunnel::{TunnelHandle, SUNSHINE_TCP_PORTS, SUNSHINE_UDP_PORTS};
use crate::net::NetworkHandle;
use crate::sidecar::SidecarManager;
use crate::storage::Storage;

/// Shared application state managed by Tauri.
pub struct AppState {
    pub storage: Arc<Storage>,
    pub mode: Arc<RwLock<AppMode>>,
    pub presence: Arc<PresenceTracker>,
    pub pending_sessions: Arc<PendingSessions>,
    pub active_session: Arc<RwLock<Option<ActiveSession>>>,
    pub network: RwLock<Option<NetworkHandle>>,
    pub sidecars: SidecarManager,
    pub client_tunnel: Arc<RwLock<Option<TunnelHandle>>>,
}

/// Tracks incoming Host `SessionRequest` approvals awaiting a user click on the modal.
#[derive(Default)]
pub struct PendingSessions {
    waiters: Mutex<HashMap<String, oneshot::Sender<SessionResponse>>>,
}

impl std::fmt::Debug for PendingSessions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingSessions").finish_non_exhaustive()
    }
}

impl PendingSessions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&self, session_id: String) -> oneshot::Receiver<SessionResponse> {
        let (tx, rx) = oneshot::channel();
        if let Ok(mut map) = self.waiters.lock() {
            map.insert(session_id, tx);
        }
        rx
    }

    pub fn resolve(&self, session_id: &str, response: SessionResponse) -> bool {
        let sender = self.waiters.lock().ok().and_then(|mut map| map.remove(session_id));
        if let Some(tx) = sender {
            tx.send(response).is_ok()
        } else {
            false
        }
    }

    pub fn remove(&self, session_id: &str) {
        if let Ok(mut map) = self.waiters.lock() {
            map.remove(session_id);
        }
    }
}

/// Tracks the currently active streaming session (authorized peer for `/stream-app/tunnel/1`).
#[derive(Debug, Clone)]
pub struct ActiveSession {
    pub session_id: String,
    pub peer_endpoint_id: String,
    pub peer_username: String,
    pub role: AppMode,
    pub permissions: InputPermissions,
    pub tunnel_active: bool,
}

impl ActiveSession {
    pub fn to_info(&self) -> ActiveSessionInfo {
        ActiveSessionInfo {
            session_id: self.session_id.clone(),
            peer_endpoint_id: self.peer_endpoint_id.clone(),
            peer_username: self.peer_username.clone(),
            role: self.role,
            permissions: self.permissions,
            tunnel_active: self.tunnel_active,
            tcp_ports: SUNSHINE_TCP_PORTS.to_vec(),
            udp_ports: SUNSHINE_UDP_PORTS.to_vec(),
        }
    }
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
            pending_sessions: Arc::new(PendingSessions::new()),
            active_session: Arc::new(RwLock::new(None)),
            network: RwLock::new(None),
            sidecars: SidecarManager::new(),
            client_tunnel: Arc::new(RwLock::new(None)),
        }
    }
}

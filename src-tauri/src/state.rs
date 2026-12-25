use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use iroh::endpoint::Connection;
use tauri::{AppHandle, Emitter};
use tokio::sync::{oneshot, RwLock};

use crate::models::{ActiveSessionInfo, AppMode, InputPermissions};
use crate::net::presence::PresenceTracker;
use crate::net::protocol::SessionResponse;
use crate::net::tunnel::{
    TunnelHandle, EVENT_SESSIONS_STATE, EVENT_SESSION_STATE, SUNSHINE_TCP_PORTS,
    SUNSHINE_UDP_PORTS,
};
use crate::net::NetworkHandle;
use crate::sidecar::SidecarManager;
use crate::storage::Storage;

/// Maximum simultaneous friends connected to a Host (matches XInput's 4-controller limit).
pub const MAX_HOST_SESSIONS: usize = 4;

/// Shared application state managed by Tauri.
pub struct AppState {
    pub storage: Arc<Storage>,
    pub mode: Arc<RwLock<AppMode>>,
    pub presence: Arc<PresenceTracker>,
    pub pending_sessions: Arc<PendingSessions>,
    pub active_sessions: Arc<RwLock<HashMap<String, ActiveSession>>>,
    pub network: RwLock<Option<NetworkHandle>>,
    pub sidecars: Arc<SidecarManager>,
    pub client_tunnel: Arc<RwLock<Option<TunnelHandle>>>,
    pub host_tunnel_conns: Arc<RwLock<HashMap<String, Connection>>>,
    pub quitting: AtomicBool,
}

/// Returns a stably sorted snapshot of all active sessions for UI emission.
pub fn sessions_snapshot(map: &HashMap<String, ActiveSession>) -> Vec<ActiveSessionInfo> {
    let mut list: Vec<ActiveSessionInfo> = map.values().map(ActiveSession::to_info).collect();
    list.sort_by_key(|s| s.peer_username.to_lowercase());
    list
}

/// Emits both `photon://sessions-state` (list) and `photon://session-state` (first/legacy).
pub fn emit_sessions_state(app: &AppHandle, list: &[ActiveSessionInfo]) {
    let _ = app.emit(EVENT_SESSIONS_STATE, list);
    let _ = app.emit(EVENT_SESSION_STATE, list.first().cloned());
}

struct PendingWaiter {
    peer_username: String,
    tx: oneshot::Sender<SessionResponse>,
}

/// Tracks incoming Host `SessionRequest` approvals awaiting a user click on the modal.
#[derive(Default)]
pub struct PendingSessions {
    waiters: Mutex<HashMap<String, PendingWaiter>>,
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

    pub fn insert(
        &self,
        session_id: String,
        peer_username: String,
    ) -> oneshot::Receiver<SessionResponse> {
        let (tx, rx) = oneshot::channel();
        if let Ok(mut map) = self.waiters.lock() {
            map.insert(session_id, PendingWaiter { peer_username, tx });
        }
        rx
    }

    /// Returns the pending peer's display username (used for Sunshine auto-pairing).
    pub fn peer_username(&self, session_id: &str) -> Option<String> {
        self.waiters
            .lock()
            .ok()
            .and_then(|map| map.get(session_id).map(|w| w.peer_username.clone()))
    }

    pub fn take(&self, session_id: &str) -> Option<(String, oneshot::Sender<SessionResponse>)> {
        self.waiters
            .lock()
            .ok()
            .and_then(|mut map| map.remove(session_id).map(|w| (w.peer_username, w.tx)))
    }

    pub fn resolve(&self, session_id: &str, response: SessionResponse) -> bool {
        let waiter = self
            .waiters
            .lock()
            .ok()
            .and_then(|mut map| map.remove(session_id));
        if let Some(w) = waiter {
            w.tx.send(response).is_ok()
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
            active_sessions: Arc::new(RwLock::new(HashMap::new())),
            network: RwLock::new(None),
            sidecars: Arc::new(SidecarManager::new()),
            client_tunnel: Arc::new(RwLock::new(None)),
            host_tunnel_conns: Arc::new(RwLock::new(HashMap::new())),
            quitting: AtomicBool::new(false),
        }
    }

    pub fn request_quit(&self) {
        self.quitting.store(true, Ordering::SeqCst);
    }

    pub fn is_quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }
}

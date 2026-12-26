use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use iroh::endpoint::Connection;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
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
    list.sort_by(|a, b| {
        a.player_slot
            .unwrap_or(u32::MAX)
            .cmp(&b.player_slot.unwrap_or(u32::MAX))
            .then_with(|| a.peer_username.to_lowercase().cmp(&b.peer_username.to_lowercase()))
    });
    list
}

/// Returns the lowest available 1-based co-op player slot (`1, 2, 3, ...`) for a new Host session.
pub fn next_free_player_slot(map: &HashMap<String, ActiveSession>) -> u32 {
    let used: std::collections::HashSet<u32> = map.values().filter_map(|s| s.player_slot).collect();
    (1..).find(|n| !used.contains(n)).unwrap_or(1)
}

/// Shows a native OS notification if enabled in Settings (optionally skipped when window is focused).
pub fn notify_user(
    app: &AppHandle,
    storage: &Storage,
    title: &str,
    body: &str,
    only_when_unfocused: bool,
) {
    let enabled = storage
        .get_settings()
        .map(|s| s.desktop_notifications)
        .unwrap_or(true);
    if !enabled {
        return;
    }
    if only_when_unfocused {
        if let Some(win) = app.get_webview_window("main") {
            let visible = win.is_visible().unwrap_or(false);
            let focused = win.is_focused().unwrap_or(false);
            if visible && focused {
                return;
            }
        }
    }
    if let Err(err) = app.notification().builder().title(title).body(body).show() {
        tracing::debug!(%err, "Native notification could not be displayed");
    }
}

/// Emits both `photon://sessions-state` (list) and `photon://session-state` (first/legacy).
pub fn emit_sessions_state(app: &AppHandle, list: &[ActiveSessionInfo]) {
    let _ = app.emit(EVENT_SESSIONS_STATE, list);
    let _ = app.emit(EVENT_SESSION_STATE, list.first().cloned());
}

struct PendingWaiter {
    peer_endpoint_id: String,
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
        peer_endpoint_id: String,
        peer_username: String,
    ) -> oneshot::Receiver<SessionResponse> {
        let (tx, rx) = oneshot::channel();
        if let Ok(mut map) = self.waiters.lock() {
            map.insert(
                session_id,
                PendingWaiter {
                    peer_endpoint_id,
                    peer_username,
                    tx,
                },
            );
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

    pub fn take(&self, session_id: &str) -> Option<(String, String, oneshot::Sender<SessionResponse>)> {
        self.waiters.lock().ok().and_then(|mut map| {
            map.remove(session_id)
                .map(|w| (w.peer_endpoint_id, w.peer_username, w.tx))
        })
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
    pub player_slot: Option<u32>,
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
            player_slot: self.player_slot,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_session(id: &str, slot: Option<u32>) -> ActiveSession {
        ActiveSession {
            session_id: id.to_owned(),
            peer_endpoint_id: id.to_owned(),
            peer_username: id.to_owned(),
            role: AppMode::Host,
            permissions: InputPermissions::default(),
            tunnel_active: true,
            player_slot: slot,
        }
    }

    #[test]
    fn assigns_lowest_free_player_slot() {
        let mut map = HashMap::new();
        assert_eq!(next_free_player_slot(&map), 1);
        map.insert("a".into(), dummy_session("a", Some(1)));
        map.insert("c".into(), dummy_session("c", Some(3)));
        assert_eq!(next_free_player_slot(&map), 2);
        map.insert("b".into(), dummy_session("b", Some(2)));
        assert_eq!(next_free_player_slot(&map), 4);
    }
}

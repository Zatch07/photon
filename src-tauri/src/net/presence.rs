use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use iroh::Endpoint;
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio::sync::RwLock;

use crate::models::{Friend, PresenceStatus};
use crate::net::control::ping_peer;
use crate::storage::Storage;

pub const EVENT_PRESENCE_UPDATED: &str = "photon://presence";
pub const PRESENCE_INTERVAL: Duration = Duration::from_secs(20);
pub const PRESENCE_TIMEOUT: Duration = Duration::from_secs(5);

fn notify_friend_online(app: &AppHandle, storage: &Storage, display_name: &str) {
    // Skip initial startup wave so opening Photon doesn't spam notifications for already-online friends.
    static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let started = STARTED.get_or_init(Instant::now);
    if started.elapsed() < Duration::from_secs(15) {
        return;
    }
    crate::state::notify_user(
        app,
        storage,
        "Photon — Friend Online",
        &format!("{display_name} is now online."),
        true,
    );
}

/// Event payload emitted to the frontend whenever friend presence updates.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresenceUpdatePayload {
    pub endpoint_id: String,
    pub status: PresenceStatus,
    pub username: Option<String>,
    pub last_seen_at: Option<String>,
    pub latency_ms: Option<u32>,
    #[serde(default)]
    pub peer_os: Option<String>,
}

/// In-memory live presence state for saved friends.
#[derive(Debug, Default)]
pub struct PresenceTracker {
    statuses: RwLock<HashMap<String, PresenceStatus>>,
    latencies: RwLock<HashMap<String, u32>>,
    peer_oses: RwLock<HashMap<String, String>>,
}

impl PresenceTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn status_of(&self, endpoint_id: &str) -> PresenceStatus {
        self.statuses
            .read()
            .await
            .get(endpoint_id)
            .copied()
            .unwrap_or(PresenceStatus::Offline)
    }

    pub async fn latency_of(&self, endpoint_id: &str) -> Option<u32> {
        self.latencies.read().await.get(endpoint_id).copied()
    }

    /// Updates a friend's live status; returns `true` if the status changed.
    pub async fn set_status(&self, endpoint_id: &str, next: PresenceStatus) -> bool {
        let mut map = self.statuses.write().await;
        let prev = map.insert(endpoint_id.to_owned(), next);
        if next == PresenceStatus::Offline {
            self.latencies.write().await.remove(endpoint_id);
        }
        prev != Some(next)
    }

    /// Updates a friend's measured RTT in milliseconds; returns `true` if it changed.
    pub async fn set_latency(&self, endpoint_id: &str, rtt_ms: u32) -> bool {
        let mut map = self.latencies.write().await;
        let prev = map.insert(endpoint_id.to_owned(), rtt_ms);
        prev != Some(rtt_ms)
    }

    pub async fn set_peer_os(&self, endpoint_id: &str, peer_os: Option<String>) -> bool {
        let mut map = self.peer_oses.write().await;
        match peer_os {
            Some(os) if !os.is_empty() => {
                let prev = map.insert(endpoint_id.to_owned(), os.clone());
                prev.as_deref() != Some(os.as_str())
            }
            _ => false,
        }
    }

    pub async fn peer_os_of(&self, endpoint_id: &str) -> Option<String> {
        self.peer_oses.read().await.get(endpoint_id).cloned()
    }

    pub async fn remove(&self, endpoint_id: &str) {
        self.statuses.write().await.remove(endpoint_id);
        self.latencies.write().await.remove(endpoint_id);
        self.peer_oses.write().await.remove(endpoint_id);
    }

    /// Applies live status dots, measured RTT, and peer OS onto a list of friends fetched from SQLite.
    pub async fn apply_to_friends(&self, mut friends: Vec<Friend>) -> Vec<Friend> {
        let map = self.statuses.read().await;
        let lat_map = self.latencies.read().await;
        let os_map = self.peer_oses.read().await;
        for friend in &mut friends {
            friend.status = map
                .get(&friend.endpoint_id)
                .copied()
                .unwrap_or(PresenceStatus::Offline);
            friend.latency_ms = if friend.status == PresenceStatus::Online {
                lat_map.get(&friend.endpoint_id).copied()
            } else {
                None
            };
            friend.peer_os = os_map.get(&friend.endpoint_id).cloned();
        }
        friends
    }
}

/// Measures round-trip latency (ms) to a single saved friend using `PresencePing`/`PresencePong`.
pub async fn ping_friend_latency(
    app: &AppHandle,
    endpoint: &Endpoint,
    storage: &Storage,
    presence: &PresenceTracker,
    endpoint_id: &str,
) -> Option<u32> {
    let start = Instant::now();
    match ping_peer(endpoint, endpoint_id, PRESENCE_TIMEOUT).await {
        Ok((remote_username, _mode, peer_os)) => {
            let rtt_ms = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
            let now = Utc::now().to_rfc3339();
            let display_name = storage
                .touch_friend_last_seen(endpoint_id, Some(&remote_username))
                .ok()
                .flatten()
                .unwrap_or(remote_username);
            let _ = presence.set_status(endpoint_id, PresenceStatus::Online).await;
            let _ = presence.set_latency(endpoint_id, rtt_ms).await;
            let _ = presence.set_peer_os(endpoint_id, peer_os).await;
            let resolved_os = presence.peer_os_of(endpoint_id).await;
            let _ = app.emit(
                EVENT_PRESENCE_UPDATED,
                PresenceUpdatePayload {
                    endpoint_id: endpoint_id.to_owned(),
                    status: PresenceStatus::Online,
                    username: Some(display_name),
                    last_seen_at: Some(now),
                    latency_ms: Some(rtt_ms),
                    peer_os: resolved_os,
                },
            );
            Some(rtt_ms)
        }
        Err(err) => {
            tracing::debug!(peer = %endpoint_id, %err, "Presence ping did not reach friend");
            let changed = presence
                .set_status(endpoint_id, PresenceStatus::Offline)
                .await;
            if changed {
                let _ = app.emit(
                    EVENT_PRESENCE_UPDATED,
                    PresenceUpdatePayload {
                        endpoint_id: endpoint_id.to_owned(),
                        status: PresenceStatus::Offline,
                        username: None,
                        last_seen_at: None,
                        latency_ms: None,
                        peer_os: None,
                    },
                );
            }
            None
        }
    }
}

/// Runs a single presence sweep over all saved friends concurrently.
pub async fn sweep_presence(
    app: &AppHandle,
    endpoint: &Endpoint,
    storage: &Storage,
    presence: &PresenceTracker,
) {
    let friends = match storage.list_friends() {
        Ok(list) => list,
        Err(err) => {
            tracing::warn!(%err, "Failed to load friends for presence sweep");
            return;
        }
    };

    if friends.is_empty() {
        return;
    }

    let mut handles = Vec::with_capacity(friends.len());
    for friend in friends {
        let ep = endpoint.clone();
        let target = friend.endpoint_id;
        handles.push(tokio::spawn(async move {
            let start = Instant::now();
            let result = ping_peer(&ep, &target, PRESENCE_TIMEOUT).await;
            let rtt_ms = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
            (target, result, rtt_ms)
        }));
    }

    for handle in handles {
        let Ok((endpoint_id, result, rtt_ms)) = handle.await else {
            continue;
        };

        match result {
            Ok((remote_username, _mode, peer_os)) => {
                let now = Utc::now().to_rfc3339();
                let display_name = storage
                    .touch_friend_last_seen(&endpoint_id, Some(&remote_username))
                    .ok()
                    .flatten()
                    .unwrap_or(remote_username);
                let status_changed = presence
                    .set_status(&endpoint_id, PresenceStatus::Online)
                    .await;
                let lat_changed = presence.set_latency(&endpoint_id, rtt_ms).await;
                let os_changed = presence.set_peer_os(&endpoint_id, peer_os).await;
                if status_changed {
                    notify_friend_online(&app, &storage, &display_name);
                }
                if status_changed || lat_changed || os_changed {
                    let resolved_os = presence.peer_os_of(&endpoint_id).await;
                    let _ = app.emit(
                        EVENT_PRESENCE_UPDATED,
                        PresenceUpdatePayload {
                            endpoint_id,
                            status: PresenceStatus::Online,
                            username: Some(display_name),
                            last_seen_at: Some(now),
                            latency_ms: Some(rtt_ms),
                            peer_os: resolved_os,
                        },
                    );
                }
            }
            Err(err) => {
                tracing::debug!(peer = %endpoint_id, %err, "Presence ping did not reach friend");
                let changed = presence
                    .set_status(&endpoint_id, PresenceStatus::Offline)
                    .await;
                if changed {
                    let _ = app.emit(
                        EVENT_PRESENCE_UPDATED,
                        PresenceUpdatePayload {
                            endpoint_id,
                            status: PresenceStatus::Offline,
                            username: None,
                            last_seen_at: None,
                            latency_ms: None,
                            peer_os: None,
                        },
                    );
                }
            }
        }
    }
}

/// Spawns the periodic presence ping loop until aborted during shutdown.
pub fn spawn_presence_loop(
    app: AppHandle,
    endpoint: Endpoint,
    storage: Arc<Storage>,
    presence: Arc<PresenceTracker>,
) -> tokio::task::AbortHandle {
    let join = tokio::spawn(async move {
        // Brief pause so the endpoint finishes binding relays before initial sweep.
        tokio::time::sleep(Duration::from_secs(2)).await;
        let mut ticker = tokio::time::interval(PRESENCE_INTERVAL);
        loop {
            ticker.tick().await;
            sweep_presence(&app, &endpoint, &storage, &presence).await;
        }
    });
    join.abort_handle()
}

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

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

/// Event payload emitted to the frontend whenever friend presence updates.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresenceUpdatePayload {
    pub endpoint_id: String,
    pub status: PresenceStatus,
    pub username: Option<String>,
    pub last_seen_at: Option<String>,
}

/// In-memory live presence state for saved friends.
#[derive(Debug, Default)]
pub struct PresenceTracker {
    statuses: RwLock<HashMap<String, PresenceStatus>>,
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

    /// Updates a friend's live status; returns `true` if the status changed.
    pub async fn set_status(&self, endpoint_id: &str, next: PresenceStatus) -> bool {
        let mut map = self.statuses.write().await;
        let prev = map.insert(endpoint_id.to_owned(), next);
        prev != Some(next)
    }

    pub async fn remove(&self, endpoint_id: &str) {
        self.statuses.write().await.remove(endpoint_id);
    }

    /// Applies live status dots onto a list of friends fetched from SQLite.
    pub async fn apply_to_friends(&self, mut friends: Vec<Friend>) -> Vec<Friend> {
        let map = self.statuses.read().await;
        for friend in &mut friends {
            friend.status = map
                .get(&friend.endpoint_id)
                .copied()
                .unwrap_or(PresenceStatus::Offline);
        }
        friends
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
            let result = ping_peer(&ep, &target, PRESENCE_TIMEOUT).await;
            (target, result)
        }));
    }

    for handle in handles {
        let Ok((endpoint_id, result)) = handle.await else {
            continue;
        };

        match result {
            Ok((username, _mode)) => {
                let now = Utc::now().to_rfc3339();
                let _ = storage.touch_friend_last_seen(&endpoint_id, Some(&username));
                let changed = presence.set_status(&endpoint_id, PresenceStatus::Online).await;
                if changed {
                    let _ = app.emit(
                        EVENT_PRESENCE_UPDATED,
                        PresenceUpdatePayload {
                            endpoint_id,
                            status: PresenceStatus::Online,
                            username: Some(username),
                            last_seen_at: Some(now),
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

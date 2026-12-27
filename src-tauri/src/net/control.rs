use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use iroh::{
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
    Endpoint, EndpointId,
};
use tauri::{AppHandle, Emitter};
use tokio::sync::RwLock;

use crate::error::{AppError, AppResult};
use crate::models::{
    AppMode, IncomingSessionPrompt, PresenceStatus,
};
use crate::net::presence::{PresenceTracker, PresenceUpdatePayload, EVENT_PRESENCE_UPDATED};
use crate::net::protocol::{
    decode_message, encode_message, ControlMessage, SessionResponse, MAX_CONTROL_MSG_BYTES,
};
use crate::net::tunnel::TunnelHandle;
use crate::net::CONTROL_ALPN;
use crate::sidecar::SidecarManager;
use crate::state::{emit_sessions_state, next_free_player_slot, notify_user, sessions_snapshot, ActiveSession, PendingSessions};
use crate::storage::Storage;

pub const EVENT_FRIEND_REQUEST: &str = "photon://friend-request";
pub const EVENT_FRIEND_ACCEPTED: &str = "photon://friend-accepted";
pub const EVENT_SESSION_REQUEST: &str = "photon://session-request";

const CONTROL_CALL_TIMEOUT: Duration = Duration::from_secs(8);
/// Allow the Host user to approve the modal + Sunshine cold encoder boot before timing out.
const SESSION_APPROVAL_TIMEOUT: Duration = Duration::from_secs(110);
const CLOSE_CODE_UNAUTHORIZED: u32 = 403;

/// Handles incoming `/stream-app/control/1` connections over iroh.
///
/// Security model (strict friends-only whitelist):
/// - Unknown `EndpointId`s are dropped unless they send an explicit
///   `FriendRequest` (or a `FriendAccept` matching a pending outgoing request).
/// - Claimed `endpoint_id` fields inside JSON are verified against the
///   cryptographically authenticated QUIC `connection.remote_id()`.
#[derive(Clone)]
pub struct ControlHandler {
    app: AppHandle,
    storage: Arc<Storage>,
    presence: Arc<PresenceTracker>,
    mode: Arc<RwLock<AppMode>>,
    pending_sessions: Arc<PendingSessions>,
    active_sessions: Arc<RwLock<HashMap<String, ActiveSession>>>,
    client_tunnel: Arc<RwLock<Option<TunnelHandle>>>,
    host_tunnel_conns: Arc<RwLock<HashMap<String, Connection>>>,
    sidecars: Arc<SidecarManager>,
}

impl std::fmt::Debug for ControlHandler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ControlHandler").finish_non_exhaustive()
    }
}

impl ControlHandler {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        app: AppHandle,
        storage: Arc<Storage>,
        presence: Arc<PresenceTracker>,
        mode: Arc<RwLock<AppMode>>,
        pending_sessions: Arc<PendingSessions>,
        active_sessions: Arc<RwLock<HashMap<String, ActiveSession>>>,
        client_tunnel: Arc<RwLock<Option<TunnelHandle>>>,
        host_tunnel_conns: Arc<RwLock<HashMap<String, Connection>>>,
        sidecars: Arc<SidecarManager>,
    ) -> Self {
        Self {
            app,
            storage,
            presence,
            mode,
            pending_sessions,
            active_sessions,
            client_tunnel,
            host_tunnel_conns,
            sidecars,
        }
    }

    async fn handle_message(
        &self,
        remote_id: EndpointId,
        msg: ControlMessage,
    ) -> Result<Option<ControlMessage>, &'static [u8]> {
        let remote_str = remote_id.to_string();
        let is_friend = self.storage.is_friend(&remote_str).unwrap_or(false);

        match msg {
            ControlMessage::FriendRequest {
                endpoint_id,
                username,
            } => {
                if endpoint_id != remote_str {
                    tracing::warn!(
                        remote = %remote_str,
                        claimed = %endpoint_id,
                        "Dropping spoofed FriendRequest"
                    );
                    return Err(b"endpoint-id-mismatch");
                }

                if is_friend {
                    let _ = self
                        .storage
                        .touch_friend_last_seen(&remote_str, Some(&username));
                    return Ok(Some(ControlMessage::Ack {
                        accepted: true,
                        message: Some("Already friends".into()),
                    }));
                }

                match self
                    .storage
                    .upsert_incoming_friend_request(&remote_str, &username)
                {
                    Ok(Some(record)) => {
                        tracing::info!(peer = %remote_str, user = %record.username, "Received friend request");
                        let _ = self.app.emit(EVENT_FRIEND_REQUEST, &record);
                        notify_user(
                            &self.app,
                            &self.storage,
                            "Photon — Friend Request",
                            &format!("{} wants to add you as a friend.", record.username),
                            true,
                        );
                        Ok(Some(ControlMessage::Ack {
                            accepted: true,
                            message: None,
                        }))
                    }
                    Ok(None) => Ok(Some(ControlMessage::Ack {
                        accepted: true,
                        message: None,
                    })),
                    Err(err) => {
                        tracing::warn!(%err, "Failed to persist incoming friend request");
                        Err(b"storage-error")
                    }
                }
            }

            ControlMessage::FriendAccept {
                endpoint_id,
                username,
            } => {
                if endpoint_id != remote_str {
                    tracing::warn!(
                        remote = %remote_str,
                        claimed = %endpoint_id,
                        "Dropping spoofed FriendAccept"
                    );
                    return Err(b"endpoint-id-mismatch");
                }

                let allowed = is_friend
                    || self
                        .storage
                        .has_pending_outgoing_request(&remote_str)
                        .unwrap_or(false);
                if !allowed {
                    tracing::warn!(remote = %remote_str, "Dropping unsolicited FriendAccept");
                    return Err(b"no-pending-request");
                }

                if let Ok(Some(friend)) =
                    self.storage.accept_friend_from_peer(&remote_str, &username)
                {
                    self.presence
                        .set_status(&remote_str, PresenceStatus::Online)
                        .await;
                    let _ = self.app.emit(EVENT_FRIEND_ACCEPTED, &friend);
                    notify_user(
                        &self.app,
                        &self.storage,
                        "Photon — Friend Accepted",
                        &format!("{} accepted your friend request.", friend.username),
                        true,
                    );
                }

                Ok(Some(ControlMessage::Ack {
                    accepted: true,
                    message: None,
                }))
            }

            // Everything below requires strict whitelist membership.
            ControlMessage::PresencePing { timestamp_ms } => {
                if !is_friend {
                    tracing::warn!(remote = %remote_str, "Dropping PresencePing from non-friend");
                    return Err(b"not-a-friend");
                }

                let now = Utc::now().to_rfc3339();
                let _ = self.storage.touch_friend_last_seen(&remote_str, None);
                if self
                    .presence
                    .set_status(&remote_str, PresenceStatus::Online)
                    .await
                {
                    let latency_ms = self.presence.latency_of(&remote_str).await;
                    let peer_os = self.presence.peer_os_of(&remote_str).await;
                    let _ = self.app.emit(
                        EVENT_PRESENCE_UPDATED,
                        PresenceUpdatePayload {
                            endpoint_id: remote_str,
                            status: PresenceStatus::Online,
                            username: None,
                            last_seen_at: Some(now),
                            latency_ms,
                            peer_os,
                        },
                    );
                }

                let my_username = self
                    .storage
                    .get_identity()
                    .map(|i| i.username)
                    .unwrap_or_else(|_| "photon-pc".into());
                let my_mode = *self.mode.read().await;

                Ok(Some(ControlMessage::PresencePong {
                    timestamp_ms,
                    username: my_username,
                    mode: my_mode,
                    peer_os: Some(std::env::consts::OS.to_owned()),
                }))
            }

            ControlMessage::SessionRequest {
                session_id,
                endpoint_id,
                username,
                requester_mode,
                peer_os: _,
            } => {
                if !is_friend {
                    tracing::warn!(remote = %remote_str, "Dropping SessionRequest from non-friend");
                    return Err(b"not-a-friend");
                }
                if endpoint_id != remote_str {
                    tracing::warn!(remote = %remote_str, claimed = %endpoint_id, "Dropping spoofed SessionRequest");
                    return Err(b"endpoint-id-mismatch");
                }

                // Enforce one-way Client -> Host requests: only Hosts receive the approval
                // modal (with Gamepad / Mouse / Keyboard toggles).
                if *self.mode.read().await != AppMode::Host {
                    return Ok(Some(ControlMessage::SessionResponse(
                        SessionResponse::Declined {
                            session_id,
                            reason: Some(format!(
                                "{} is in Client mode and is not hosting right now.",
                                self.storage
                                    .get_identity()
                                    .map(|i| i.username)
                                    .unwrap_or_else(|_| "Peer".into())
                            )),
                        },
                    )));
                }

                if requester_mode != AppMode::Client {
                    return Ok(Some(ControlMessage::SessionResponse(
                        SessionResponse::Declined {
                            session_id,
                            reason: Some(
                                "Only friends in Client mode can request a streaming session."
                                    .into(),
                            ),
                        },
                    )));
                }

                // Unlimited by default; respect optional Host connection limit from Settings.
                let (existing_count, existing_perms, is_reconnecting) = {
                    let guard = self.active_sessions.read().await;
                    let shared = guard.values().next().map(|s| s.permissions);
                    (guard.len(), shared, guard.contains_key(&remote_str))
                };
                let max_sessions = self
                    .storage
                    .get_settings()
                    .ok()
                    .and_then(|s| s.max_host_sessions);
                if let Some(limit) = max_sessions {
                    if !is_reconnecting && existing_count >= limit as usize {
                        return Ok(Some(ControlMessage::SessionResponse(
                            SessionResponse::Declined {
                                session_id,
                                reason: Some(format!(
                                    "Host is full ({limit}/{limit} friends connected)."
                                )),
                            },
                        )));
                    }
                }

                let permissions_locked = existing_perms.is_some() && !is_reconnecting;
                let friend_record = self.storage.get_friend(&remote_str).ok().flatten();
                let display_username = friend_record
                    .as_ref()
                    .map(|f| f.username.clone())
                    .unwrap_or_else(|| username.clone());
                let saved_permissions = existing_perms.unwrap_or_else(|| {
                    friend_record
                        .as_ref()
                        .map(|f| f.default_permissions)
                        .unwrap_or_default()
                });
                let is_auto_accept = friend_record
                    .as_ref()
                    .map(|f| f.auto_accept)
                    .unwrap_or(false);

                let response = if is_auto_accept {
                    let settings = match self.storage.get_settings() {
                        Ok(s) => s,
                        Err(err) => {
                            return Ok(Some(ControlMessage::SessionResponse(
                                SessionResponse::Declined {
                                    session_id,
                                    reason: Some(format!("Host failed to load settings: {err}")),
                                },
                            )));
                        }
                    };
                    let host_streaming = friend_record
                        .as_ref()
                        .and_then(|f| f.streaming_profile.clone())
                        .unwrap_or_else(|| settings.streaming.clone());
                    match self
                        .sidecars
                        .start_sunshine_host(
                            &self.app,
                            saved_permissions,
                            &host_streaming,
                            &settings.excluded_audio_apps,
                            &settings.macos_audio_mode,
                            &settings.gamepad_mode,
                            &settings.linux_capture,
                            &settings.host_encoder,
                            display_username.clone(),
                            existing_count > 0 || self.sidecars.is_sunshine_running(),
                        )
                        .await
                    {
                        Ok(pin) => {
                            tracing::info!(peer = %remote_str, user = %display_username, "Auto-accepted trusted friend session");
                            notify_user(
                                &self.app,
                                &self.storage,
                                "Photon — Trusted Friend Connected",
                                &format!("{display_username} auto-connected with your saved permissions."),
                                true,
                            );
                            SessionResponse::Accepted {
                                session_id: session_id.clone(),
                                permissions: saved_permissions,
                                pairing_pin: Some(pin),
                                host_streaming: Some(host_streaming),
                            }
                        }
                        Err(err) => {
                            tracing::error!(%err, "Sunshine failed to launch for auto-accepted friend");
                            let _ = self.app.emit("photon://sidecar-warning", err.to_string());
                            SessionResponse::Declined {
                                session_id: session_id.clone(),
                                reason: Some(format!("Host failed to start Sunshine: {err}")),
                            }
                        }
                    }
                } else {
                    let rx = self.pending_sessions.insert(
                        session_id.clone(),
                        remote_str.clone(),
                        display_username.clone(),
                    );
                    let prompt = IncomingSessionPrompt {
                        session_id: session_id.clone(),
                        peer_endpoint_id: remote_str.clone(),
                        peer_username: display_username.clone(),
                        requested_mode: requester_mode,
                        suggested_permissions: saved_permissions,
                        permissions_locked,
                    };

                    let _ = self.app.emit(EVENT_SESSION_REQUEST, &prompt);
                    notify_user(
                        &self.app,
                        &self.storage,
                        "Photon — Incoming Session Request",
                        &format!("{display_username} wants to connect. Click to review and approve."),
                        true,
                    );

                    match tokio::time::timeout(SESSION_APPROVAL_TIMEOUT, rx).await {
                        Ok(Ok(reply)) => reply,
                        _ => {
                            self.pending_sessions.remove(&session_id);
                            let _ = self.app.emit("photon://session-request-cleared", &session_id);
                            SessionResponse::Declined {
                                session_id: session_id.clone(),
                                reason: Some("Session request timed out.".into()),
                            }
                        }
                    }
                };

                if let SessionResponse::Accepted { permissions, .. } = &response {
                    let my_mode = *self.mode.read().await;
                    let mut guard = self.active_sessions.write().await;
                    let slot = if my_mode == AppMode::Host {
                        Some(next_free_player_slot(&guard))
                    } else {
                        None
                    };
                    let session = ActiveSession {
                        session_id: session_id.clone(),
                        peer_endpoint_id: remote_str.clone(),
                        peer_username: display_username,
                        role: my_mode,
                        permissions: *permissions,
                        tunnel_active: false,
                        player_slot: slot,
                    };
                    guard.insert(remote_str, session);
                    let snap = sessions_snapshot(&guard);
                    emit_sessions_state(&self.app, &snap);
                }

                Ok(Some(ControlMessage::SessionResponse(response)))
            }

            ControlMessage::SessionEnd { session_id } => {
                if !is_friend {
                    return Err(b"not-a-friend");
                }
                let (removed, remaining_snap, empty) = {
                    let mut guard = self.active_sessions.write().await;
                    let matches = guard
                        .get(&remote_str)
                        .map(|s| s.session_id == session_id)
                        .unwrap_or(false);
                    if matches {
                        guard.remove(&remote_str);
                        (true, sessions_snapshot(&guard), guard.is_empty())
                    } else {
                        (false, Vec::new(), guard.is_empty())
                    }
                };
                if removed {
                    self.host_tunnel_conns.write().await.remove(&remote_str);
                    if let Some(tunnel) = self.client_tunnel.write().await.take() {
                        tunnel.stop();
                    }
                    if empty {
                        self.sidecars.stop_all();
                    }
                    emit_sessions_state(&self.app, &remaining_snap);
                }
                Ok(Some(ControlMessage::Ack {
                    accepted: true,
                    message: None,
                }))
            }

            other => {
                if !is_friend {
                    tracing::warn!(remote = %remote_str, ?other, "Dropping control message from non-friend");
                    return Err(b"not-a-friend");
                }
                Ok(Some(ControlMessage::Ack {
                    accepted: true,
                    message: None,
                }))
            }
        }
    }
}

impl ProtocolHandler for ControlHandler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let remote_id = connection.remote_id();

        let (mut send, mut recv) = connection.accept_bi().await?;
        let raw = recv
            .read_to_end(MAX_CONTROL_MSG_BYTES)
            .await
            .map_err(AcceptError::from_err)?;
        let msg = decode_message(&raw).map_err(|e| {
            AcceptError::from_err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                e.to_string(),
            ))
        })?;

        match self.handle_message(remote_id, msg).await {
            Ok(Some(reply)) => {
                let bytes = encode_message(&reply).map_err(|e| {
                    AcceptError::from_err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        e.to_string(),
                    ))
                })?;
                send.write_all(&bytes).await.map_err(AcceptError::from_err)?;
                send.finish().map_err(AcceptError::from_err)?;
                let _ = tokio::time::timeout(Duration::from_secs(2), connection.closed()).await;
            }
            Ok(None) => {
                send.finish().map_err(AcceptError::from_err)?;
            }
            Err(reason) => {
                connection.close(CLOSE_CODE_UNAUTHORIZED.into(), reason);
            }
        }

        Ok(())
    }
}

/// Sends a single JSON request/response message over `/stream-app/control/1`.
pub async fn send_control_message(
    endpoint: &Endpoint,
    peer_id_str: &str,
    msg: &ControlMessage,
    timeout: Duration,
) -> AppResult<ControlMessage> {
    let peer_id: EndpointId = peer_id_str
        .trim()
        .parse()
        .map_err(|e| AppError::InvalidInput(format!("Invalid EndpointId: {e}")))?;

    let payload = encode_message(msg)?;

    tokio::time::timeout(timeout, async move {
        let conn = endpoint
            .connect(peer_id, CONTROL_ALPN)
            .await
            .map_err(|e| AppError::Internal(format!("Could not connect to peer: {e}")))?;

        let (mut send, mut recv) = conn
            .open_bi()
            .await
            .map_err(|e| AppError::Internal(format!("Failed to open control stream: {e}")))?;

        send.write_all(&payload)
            .await
            .map_err(|e| AppError::Internal(format!("Failed to send control message: {e}")))?;
        send.finish()
            .map_err(|e| AppError::Internal(format!("Failed to finish control stream: {e}")))?;

        let resp_bytes = recv
            .read_to_end(MAX_CONTROL_MSG_BYTES)
            .await
            .map_err(|e| AppError::Internal(format!("Failed to read control reply: {e}")))?;

        conn.close(0u32.into(), b"done");
        decode_message(&resp_bytes)
    })
    .await
    .map_err(|_| AppError::Internal("Control request timed out (peer may be offline)".into()))?
}

/// Sends a `FriendRequest` to a remote peer.
pub async fn send_friend_request(
    endpoint: &Endpoint,
    target_endpoint_id: &str,
    my_endpoint_id: &str,
    my_username: &str,
) -> AppResult<()> {
    let msg = ControlMessage::FriendRequest {
        endpoint_id: my_endpoint_id.to_owned(),
        username: my_username.to_owned(),
    };
    match send_control_message(endpoint, target_endpoint_id, &msg, CONTROL_CALL_TIMEOUT).await? {
        ControlMessage::Ack { accepted: true, .. } => Ok(()),
        ControlMessage::Ack {
            accepted: false,
            message,
        } => Err(AppError::Internal(
            message.unwrap_or_else(|| "Friend request rejected by peer".into()),
        )),
        _ => Ok(()),
    }
}

/// Sends a `FriendAccept` back to the peer whose request we just accepted.
pub async fn send_friend_accept(
    endpoint: &Endpoint,
    target_endpoint_id: &str,
    my_endpoint_id: &str,
    my_username: &str,
) -> AppResult<()> {
    let msg = ControlMessage::FriendAccept {
        endpoint_id: my_endpoint_id.to_owned(),
        username: my_username.to_owned(),
    };
    let _ = send_control_message(endpoint, target_endpoint_id, &msg, CONTROL_CALL_TIMEOUT).await?;
    Ok(())
}

/// Sends a `PresencePing` and returns the peer's `(username, mode, peer_os)` on `PresencePong`.
pub async fn ping_peer(
    endpoint: &Endpoint,
    target_endpoint_id: &str,
    timeout: Duration,
) -> AppResult<(String, AppMode, Option<String>)> {
    let msg = ControlMessage::PresencePing {
        timestamp_ms: Utc::now().timestamp_millis(),
    };
    match send_control_message(endpoint, target_endpoint_id, &msg, timeout).await? {
        ControlMessage::PresencePong {
            username,
            mode,
            peer_os,
            ..
        } => Ok((username, mode, peer_os)),
        other => Err(AppError::Internal(format!(
            "Unexpected presence response: {other:?}"
        ))),
    }
}

/// Sends a `SessionRequest` and waits for the Host's Accept/Decline response.
pub async fn send_session_request(
    endpoint: &Endpoint,
    target_endpoint_id: &str,
    session_id: &str,
    my_endpoint_id: &str,
    my_username: &str,
    requester_mode: AppMode,
) -> AppResult<SessionResponse> {
    let msg = ControlMessage::SessionRequest {
        session_id: session_id.to_owned(),
        endpoint_id: my_endpoint_id.to_owned(),
        username: my_username.to_owned(),
        requester_mode,
        peer_os: Some(std::env::consts::OS.to_owned()),
    };
    match send_control_message(
        endpoint,
        target_endpoint_id,
        &msg,
        SESSION_APPROVAL_TIMEOUT + Duration::from_secs(10),
    )
    .await?
    {
        ControlMessage::SessionResponse(resp) => Ok(resp),
        other => Err(AppError::Internal(format!(
            "Unexpected session response: {other:?}"
        ))),
    }
}

/// Notifies the peer that the active session was disconnected.
pub async fn send_session_end(
    endpoint: &Endpoint,
    target_endpoint_id: &str,
    session_id: &str,
) -> AppResult<()> {
    let msg = ControlMessage::SessionEnd {
        session_id: session_id.to_owned(),
    };
    let _ = send_control_message(endpoint, target_endpoint_id, &msg, CONTROL_CALL_TIMEOUT).await;
    Ok(())
}

use std::sync::Arc;

use data_encoding::HEXLOWER;
use iroh::SecretKey;
use tauri::{AppHandle, Emitter, State};

use crate::audio;
use crate::error::{AppError, AppResult};
use crate::logging::{LogStore, LogsSnapshot};
use crate::models::{
    AppMode, AppSettings, AudioAppStream, BootstrapPayload, ChatMessagePayload,
    DependencyStatus, Friend, FriendRequestRecord, IdentityInfo, InputActivityPayload,
    InputPermissions, NetworkStatusPayload, PresenceStatus, SendFriendRequestResult,
    SessionRequestOutcome, UpdateCheckResult, UpdateInstallResult,
};
use crate::net::control;
use crate::net::presence::{ping_friend_latency, sweep_presence};
use crate::net::protocol::SessionResponse;
use crate::net::start_network;
use crate::net::tunnel::{
    detect_external_sunshine_conflict, make_chat_payload, preflight_client_ports,
    send_chat_on_connection, start_client_tunnel, stop_external_sunshine,
};
use crate::sidecar::deps;
use crate::state::{emit_sessions_state, sessions_snapshot, ActiveSession, AppState};
use crate::updater;

/// Loads the initial dashboard snapshot with live friend presence and session state overlaid.
#[tauri::command]
pub async fn get_bootstrap(state: State<'_, AppState>) -> AppResult<BootstrapPayload> {
    let identity = state.storage.get_identity()?;
    let settings = state.storage.get_settings()?;
    let friends = state
        .presence
        .apply_to_friends(state.storage.list_friends()?)
        .await;
    let friend_requests = state.storage.list_friend_requests()?;
    let mode = *state.mode.read().await;
    let network_ready = state.network.read().await.is_some();
    let active_sessions = sessions_snapshot(&*state.active_sessions.read().await);
    let active_session = active_sessions.first().cloned();

    Ok(BootstrapPayload {
        identity,
        mode,
        settings,
        friends,
        friend_requests,
        network_ready,
        active_session,
        active_sessions,
    })
}

/// Returns the device's permanent `EndpointId` and current username.
#[tauri::command]
pub fn get_identity(state: State<'_, AppState>) -> AppResult<IdentityInfo> {
    state.storage.get_identity()
}

/// Returns live status of the embedded `iroh::Endpoint` / `Router`.
#[tauri::command]
pub async fn get_network_status(state: State<'_, AppState>) -> AppResult<NetworkStatusPayload> {
    let identity = state.storage.get_identity()?;
    let guard = state.network.read().await;
    let (ready, custom_relay_url) = match guard.as_ref() {
        Some(handle) => (true, handle.custom_relay_url.clone()),
        None => (false, state.storage.get_settings()?.custom_relay_url),
    };
    Ok(NetworkStatusPayload {
        ready,
        endpoint_id: identity.endpoint_id,
        custom_relay_url,
        error: None,
    })
}

/// Switches between Host and Client operating modes and persists the preference.
/// Blocked while a streaming session is active; stops the opposite Photon-managed engine otherwise.
#[tauri::command]
pub async fn set_mode(state: State<'_, AppState>, mode: AppMode) -> AppResult<AppMode> {
    let current = *state.mode.read().await;
    if mode == current {
        return Ok(current);
    }
    if !state.active_sessions.read().await.is_empty() {
        return Err(AppError::Conflict(
            "Disconnect all active sessions before switching between Host and Client mode.".into(),
        ));
    }
    state.storage.set_default_mode(mode)?;
    *state.mode.write().await = mode;
    match mode {
        AppMode::Client => state.sidecars.stop_sunshine(),
        AppMode::Host => state.sidecars.stop_moonlight(),
    }
    Ok(mode)
}

/// Returns the strictly whitelisted saved friends list with live presence dots.
#[tauri::command]
pub async fn list_friends(state: State<'_, AppState>) -> AppResult<Vec<Friend>> {
    let friends = state.storage.list_friends()?;
    Ok(state.presence.apply_to_friends(friends).await)
}

/// Measures round-trip latency (ms) to a single saved friend on demand.
#[tauri::command]
pub async fn ping_friend(
    app: AppHandle,
    state: State<'_, AppState>,
    endpoint_id: String,
) -> AppResult<Option<u32>> {
    if !state.storage.is_friend(&endpoint_id)? {
        return Err(AppError::InvalidInput(
            "Only saved friends can be pinged".into(),
        ));
    }
    let ep = state
        .network
        .read()
        .await
        .as_ref()
        .map(|h| h.endpoint.clone())
        .ok_or_else(|| AppError::Internal("P2P endpoint is not ready yet".into()))?;
    Ok(ping_friend_latency(&app, &ep, &state.storage, &state.presence, &endpoint_id).await)
}

/// Triggers an immediate presence ping sweep over all saved friends.
#[tauri::command]
pub async fn refresh_presence(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<Vec<Friend>> {
    let endpoint = state.network.read().await.as_ref().map(|h| h.endpoint.clone());
    if let Some(ep) = endpoint {
        sweep_presence(&app, &ep, &state.storage, &state.presence).await;
    }
    let friends = state.storage.list_friends()?;
    Ok(state.presence.apply_to_friends(friends).await)
}

/// Removes a friend from local storage and clears their runtime presence entry.
#[tauri::command]
pub async fn remove_friend(state: State<'_, AppState>, endpoint_id: String) -> AppResult<()> {
    state.storage.remove_friend(&endpoint_id)?;
    state.presence.remove(&endpoint_id).await;
    Ok(())
}

/// Saves default input permissions and trusted auto-accept setting for a friend.
#[tauri::command]
pub async fn update_friend_permissions(
    state: State<'_, AppState>,
    endpoint_id: String,
    permissions: InputPermissions,
    auto_accept: bool,
) -> AppResult<Friend> {
    let mut friend =
        state
            .storage
            .update_friend_permissions(&endpoint_id, permissions, auto_accept)?;
    let with_presence = state.presence.apply_to_friends(vec![friend.clone()]).await;
    if let Some(updated) = with_presence.into_iter().next() {
        friend = updated;
    }
    Ok(friend)
}

/// Lists pending incoming and outgoing friend requests.
#[tauri::command]
pub fn list_friend_requests(state: State<'_, AppState>) -> AppResult<Vec<FriendRequestRecord>> {
    state.storage.list_friend_requests()
}

/// Persists an outgoing friend request and transmits `ControlMessage::FriendRequest` over iroh.
#[tauri::command]
pub async fn send_friend_request(
    state: State<'_, AppState>,
    endpoint_id: String,
    alias: Option<String>,
) -> AppResult<SendFriendRequestResult> {
    let request = state
        .storage
        .create_outgoing_friend_request(&endpoint_id, alias.as_deref())?;
    let identity = state.storage.get_identity()?;

    let endpoint = state.network.read().await.as_ref().map(|h| h.endpoint.clone());
    let Some(ep) = endpoint else {
        return Ok(SendFriendRequestResult {
            request,
            delivered: false,
            note: Some("P2P endpoint is still starting; request saved locally.".into()),
        });
    };

    match control::send_friend_request(
        &ep,
        &request.endpoint_id,
        &identity.endpoint_id,
        &identity.username,
    )
    .await
    {
        Ok(()) => Ok(SendFriendRequestResult {
            request,
            delivered: true,
            note: None,
        }),
        Err(err) => {
            tracing::debug!(peer = %request.endpoint_id, %err, "FriendRequest not delivered yet");
            Ok(SendFriendRequestResult {
                request,
                delivered: false,
                note: Some(format!("Saved locally (peer unreachable right now): {err}")),
            })
        }
    }
}

/// Retries delivering an existing pending outgoing friend request over iroh.
#[tauri::command]
pub async fn retry_friend_request(
    state: State<'_, AppState>,
    endpoint_id: String,
) -> AppResult<SendFriendRequestResult> {
    if !state.storage.has_pending_outgoing_request(&endpoint_id)? {
        return Err(AppError::NotFound(
            "No pending outgoing request found for this EndpointId".into(),
        ));
    }
    let identity = state.storage.get_identity()?;
    let request = state
        .storage
        .list_friend_requests()?
        .into_iter()
        .find(|r| r.endpoint_id == endpoint_id)
        .ok_or_else(|| AppError::NotFound("Pending request not found".into()))?;

    let ep = state
        .network
        .read()
        .await
        .as_ref()
        .map(|h| h.endpoint.clone())
        .ok_or_else(|| AppError::Internal("P2P endpoint is not ready yet".into()))?;

    control::send_friend_request(
        &ep,
        &endpoint_id,
        &identity.endpoint_id,
        &identity.username,
    )
    .await?;

    Ok(SendFriendRequestResult {
        request,
        delivered: true,
        note: None,
    })
}

/// Sets or clears a friend's local custom nickname (persists across presence pings).
#[tauri::command]
pub async fn update_friend_nickname(
    state: State<'_, AppState>,
    endpoint_id: String,
    nickname: Option<String>,
) -> AppResult<Friend> {
    let mut friend = state
        .storage
        .update_friend_nickname(&endpoint_id, nickname.as_deref())?;
    let with_presence = state.presence.apply_to_friends(vec![friend.clone()]).await;
    if let Some(updated) = with_presence.into_iter().next() {
        friend = updated;
    }
    Ok(friend)
}

/// Saves or clears a friend's per-friend streaming quality profile (used when connecting as Client).
#[tauri::command]
pub async fn update_friend_streaming_profile(
    state: State<'_, AppState>,
    endpoint_id: String,
    profile: Option<crate::models::StreamingSettings>,
) -> AppResult<Friend> {
    let mut friend = state
        .storage
        .update_friend_streaming_profile(&endpoint_id, profile.as_ref())?;
    let with_presence = state.presence.apply_to_friends(vec![friend.clone()]).await;
    if let Some(updated) = with_presence.into_iter().next() {
        friend = updated;
    }
    Ok(friend)
}

/// Applies updated Host input permissions mid-session by reloading Sunshine with the new config.
/// Upstream Sunshine reads `mouse`/`keyboard`/`controller` at startup rather than on `/api/config`,
/// so this briefly restarts Sunshine (~2–3s) while keeping Photon's QUIC sessions alive.
#[tauri::command]
pub async fn update_live_permissions(
    app: AppHandle,
    state: State<'_, AppState>,
    permissions: InputPermissions,
) -> AppResult<Vec<crate::models::ActiveSessionInfo>> {
    let mode = *state.mode.read().await;
    if mode != AppMode::Host {
        return Err(AppError::InvalidInput(
            "Only Host mode can change live input permissions.".into(),
        ));
    }
    let first_peer = {
        let guard = state.active_sessions.read().await;
        match guard.values().next() {
            Some(s) => s.peer_username.clone(),
            None => {
                return Err(AppError::InvalidInput(
                    "No active Host session to update.".into(),
                ));
            }
        }
    };
    let settings = state.storage.get_settings()?;
    state.sidecars.stop_sunshine();
    state
        .sidecars
        .start_sunshine_host(
            &app,
            permissions,
            &settings.streaming,
            &settings.excluded_audio_apps,
            &settings.macos_audio_mode,
            &settings.gamepad_mode,
            &settings.linux_capture,
            &settings.host_encoder,
            first_peer,
            false,
        )
        .await?;

    let snap = {
        let mut guard = state.active_sessions.write().await;
        for session in guard.values_mut() {
            session.permissions = permissions;
        }
        sessions_snapshot(&guard)
    };
    emit_sessions_state(&app, &snap);
    Ok(snap)
}

/// Returns whether Photon is configured to launch automatically on OS login.
#[tauri::command]
pub fn get_autostart() -> bool {
    crate::autostart::is_enabled()
}

/// Enables or disables starting Photon automatically on OS login.
#[tauri::command]
pub fn set_autostart(enabled: bool) -> AppResult<bool> {
    crate::autostart::set_enabled(enabled)?;
    Ok(crate::autostart::is_enabled())
}

/// Accepts a pending friend request, saves the peer permanently (with optional local nickname),
/// and replies with `FriendAccept`.
#[tauri::command]
pub async fn accept_friend_request(
    state: State<'_, AppState>,
    endpoint_id: String,
    alias: Option<String>,
) -> AppResult<Friend> {
    let mut friend = state
        .storage
        .accept_friend_request(&endpoint_id, alias.as_deref())?;
    let identity = state.storage.get_identity()?;

    let endpoint = state.network.read().await.as_ref().map(|h| h.endpoint.clone());
    if let Some(ep) = endpoint {
        if control::send_friend_accept(
            &ep,
            &endpoint_id,
            &identity.endpoint_id,
            &identity.username,
        )
        .await
        .is_ok()
        {
            state
                .presence
                .set_status(&endpoint_id, PresenceStatus::Online)
                .await;
            friend.status = PresenceStatus::Online;
        }
    }

    Ok(friend)
}

/// Rejects (or cancels) a pending friend request.
#[tauri::command]
pub fn reject_friend_request(state: State<'_, AppState>, endpoint_id: String) -> AppResult<()> {
    state.storage.reject_friend_request(&endpoint_id)
}

/// Returns persisted application settings.
#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppResult<AppSettings> {
    state.storage.get_settings()
}

/// Saves updated settings. Restarts the `iroh::Endpoint` if `custom_relay_url` changed.
#[tauri::command]
pub async fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> AppResult<AppSettings> {
    let prev_relay = state.storage.get_settings()?.custom_relay_url;
    let updated = state.storage.update_settings(&settings)?;

    if updated.custom_relay_url != prev_relay {
        tracing::info!(
            prev = ?prev_relay,
            next = ?updated.custom_relay_url,
            "Custom relay URL changed; restarting iroh endpoint"
        );
        if let Some(tunnel) = state.client_tunnel.write().await.take() {
            tunnel.stop();
        }
        let old_handle = state.network.write().await.take();
        if let Some(handle) = old_handle {
            handle.shutdown().await;
        }

        let new_handle = start_network(
            app,
            Arc::clone(&state.storage),
            Arc::clone(&state.presence),
            Arc::clone(&state.mode),
            Arc::clone(&state.pending_sessions),
            Arc::clone(&state.active_sessions),
            Arc::clone(&state.client_tunnel),
            Arc::clone(&state.host_tunnel_conns),
            Arc::clone(&state.sidecars),
            updated.custom_relay_url.clone(),
        )
        .await?;
        *state.network.write().await = Some(new_handle);
    }

    Ok(updated)
}

/// Lists active Linux PipeWire audio streams (wired in Phase 4).
#[tauri::command]
pub fn list_audio_apps(state: State<'_, AppState>) -> AppResult<Vec<AudioAppStream>> {
    let excluded = state.storage.get_settings()?.excluded_audio_apps;
    Ok(audio::list_running_streams(&excluded))
}

/// Toggles muting/exclusion of a specific audio app during Host sessions.
/// If actively hosting, applies or restores the mute immediately.
#[tauri::command]
pub async fn set_audio_app_excluded(
    state: State<'_, AppState>,
    app_name: String,
    excluded: bool,
) -> AppResult<Vec<String>> {
    let list = state.storage.set_audio_app_excluded(&app_name, excluded)?;
    if state.sidecars.is_sunshine_running() {
        audio::sync_app_exclusion_live(&app_name, excluded);
    }
    Ok(list)
}

/// Sends a `SessionRequest` to a saved friend. On `Accepted`, immediately starts the
/// local `127.0.0.1` QUIC TCP+UDP tunnel so Moonlight can connect to localhost.
#[tauri::command]
pub async fn send_session_request(
    app: AppHandle,
    state: State<'_, AppState>,
    endpoint_id: String,
) -> AppResult<SessionRequestOutcome> {
    if !state.storage.is_friend(&endpoint_id)? {
        return Err(AppError::InvalidInput(
            "Only saved friends can receive session requests".into(),
        ));
    }

    if !state.active_sessions.read().await.is_empty() {
        return Err(AppError::Conflict(
            "Disconnect the current session before starting a new one".into(),
        ));
    }

    let ep = state
        .network
        .read()
        .await
        .as_ref()
        .map(|h| h.endpoint.clone())
        .ok_or_else(|| AppError::Internal("P2P endpoint is not ready yet".into()))?;

    let identity = state.storage.get_identity()?;
    let my_mode = *state.mode.read().await;

    // Only Clients can initiate session requests; Hosts wait for incoming requests
    // and choose Gamepad / Mouse / Keyboard permissions when accepting.
    if my_mode != AppMode::Client {
        return Err(AppError::InvalidInput(
            "Switch to Client mode to connect to a host. In Host mode, wait for friends to send you a request.".into(),
        ));
    }

    // Pre-flight check BEFORE bothering the Host: stop any leftover Photon-managed
    // Sunshine and verify local 127.0.0.1 tunnel ports are free.
    state.sidecars.stop_sunshine();
    preflight_client_ports().await?;

    let session_id = generate_session_id();
    let peer_username = state
        .storage
        .list_friends()?
        .into_iter()
        .find(|f| f.endpoint_id == endpoint_id)
        .map(|f| f.username)
        .unwrap_or_else(|| endpoint_id.clone());

    let response = control::send_session_request(
        &ep,
        &endpoint_id,
        &session_id,
        &identity.endpoint_id,
        &identity.username,
        my_mode,
    )
    .await?;

    match response {
        SessionResponse::Accepted {
            session_id: resp_id,
            permissions,
            pairing_pin,
            host_streaming,
        } => {
            // Establish the Client-side 127.0.0.1 TCP+UDP QUIC tunnel immediately.
            // If a local port conflict occurred after approval, notify Host so it never hangs on "Negotiating".
            let tunnel = match start_client_tunnel(
                app.clone(),
                &ep,
                &endpoint_id,
                peer_username.clone(),
            )
            .await
            {
                Ok(t) => t,
                Err(err) => {
                    tracing::error!(%err, "Failed to start local client tunnel; notifying Host");
                    let _ = control::send_session_end(&ep, &endpoint_id, &resp_id).await;
                    let _ = app.emit("photon://sidecar-warning", err.to_string());
                    return Err(err);
                }
            };
            *state.client_tunnel.write().await = Some(tunnel);

            // Prefer Host's chosen resolution/FPS/bitrate (Parsec-style), falling back to Client's
            // per-friend override or global preset when connecting to an older Host.
            let settings = state.storage.get_settings()?;
            let effective_streaming = host_streaming.unwrap_or_else(|| {
                state
                    .storage
                    .get_friend(&endpoint_id)
                    .ok()
                    .flatten()
                    .and_then(|f| f.streaming_profile)
                    .unwrap_or_else(|| settings.streaming.clone())
            });
            tracing::info!(
                w = effective_streaming.resolution.width,
                h = effective_streaming.resolution.height,
                fps = effective_streaming.fps,
                bitrate_kbps = effective_streaming.bitrate_kbps,
                codec = %settings.client_video_codec,
                "Launching Moonlight with effective streaming profile"
            );
            if let Err(err) = state
                .sidecars
                .start_moonlight_client(
                    &app,
                    &endpoint_id,
                    &effective_streaming,
                    &settings.client_mouse_mode,
                    &settings.client_video_codec,
                    pairing_pin.as_deref(),
                )
                .await
            {
                tracing::warn!(%err, "Moonlight client did not launch");
                if let Some(tunnel) = state.client_tunnel.write().await.take() {
                    tunnel.stop();
                }
                let _ = control::send_session_end(&ep, &endpoint_id, &resp_id).await;
                let _ = app.emit("photon://sidecar-warning", err.to_string());
                return Err(err);
            }

            let session = ActiveSession {
                session_id: resp_id,
                peer_endpoint_id: endpoint_id.clone(),
                peer_username,
                role: my_mode,
                permissions,
                tunnel_active: true,
                player_slot: None,
            };
            let info = session.to_info();
            let snap = {
                let mut guard = state.active_sessions.write().await;
                guard.insert(endpoint_id, session);
                sessions_snapshot(&guard)
            };
            emit_sessions_state(&app, &snap);

            Ok(SessionRequestOutcome {
                accepted: true,
                session: Some(info),
                reason: None,
            })
        }
        SessionResponse::Declined { reason, .. } => Ok(SessionRequestOutcome {
            accepted: false,
            session: None,
            reason,
        }),
    }
}

/// Resolves an incoming Host `SessionRequest` modal with Accept/Decline and input flags.
/// When accepted in Host mode, configures Sunshine with the selected input permissions
/// and PipeWire audio exclusions, spawns the sidecar on `127.0.0.1`, and starts auto-pairing.
#[tauri::command]
pub async fn respond_session_request(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    accepted: bool,
    permissions: InputPermissions,
) -> AppResult<()> {
    // Claim the pending request immediately so double-clicks cannot spawn Sunshine twice.
    let Some((peer_endpoint_id, peer_name, tx)) = state.pending_sessions.take(&session_id) else {
        return Err(AppError::NotFound(
            "Session request expired or was already handled".into(),
        ));
    };

    let response = if accepted {
        let mode = *state.mode.read().await;
        if mode != AppMode::Host {
            let decline = SessionResponse::Declined {
                session_id: session_id.clone(),
                reason: Some("Host is no longer in Host mode.".into()),
            };
            let _ = tx.send(decline);
            return Err(AppError::InvalidInput(
                "Only Host mode can accept incoming sessions and assign input permissions.".into(),
            ));
        }

        // When already hosting Friend 1+, reuse shared permissions and keep Sunshine alive
        // so accepting Friend 2..4 never restarts the stream or kicks anyone out.
        let (already_hosting, effective_perms) = {
            let guard = state.active_sessions.read().await;
            match guard.values().next() {
                Some(first) => (true, first.permissions),
                None => (state.sidecars.is_sunshine_running(), permissions),
            }
        };

        let settings = state.storage.get_settings()?;
        let host_streaming = state
            .storage
            .get_friend(&peer_endpoint_id)
            .ok()
            .flatten()
            .and_then(|f| f.streaming_profile)
            .unwrap_or_else(|| settings.streaming.clone());
        let pairing_pin = match state
            .sidecars
            .start_sunshine_host(
                &app,
                effective_perms,
                &host_streaming,
                &settings.excluded_audio_apps,
                &settings.macos_audio_mode,
                &settings.gamepad_mode,
                &settings.linux_capture,
                &settings.host_encoder,
                peer_name,
                already_hosting,
            )
            .await
        {
            Ok(pin) => Some(pin),
            Err(err) => {
                tracing::error!(%err, "Sunshine failed to launch; declining session cleanly");
                let _ = app.emit("photon://sidecar-warning", err.to_string());
                let decline = SessionResponse::Declined {
                    session_id: session_id.clone(),
                    reason: Some(format!("Host failed to start Sunshine: {err}")),
                };
                let _ = tx.send(decline);
                return Err(err);
            }
        };

        SessionResponse::Accepted {
            session_id: session_id.clone(),
            permissions: effective_perms,
            pairing_pin,
            host_streaming: Some(host_streaming),
        }
    } else {
        SessionResponse::Declined {
            session_id: session_id.clone(),
            reason: Some("Declined by host.".into()),
        }
    };

    if tx.send(response).is_err() {
        return Err(AppError::NotFound(
            "Session request expired before response could be delivered".into(),
        ));
    }

    Ok(())
}

/// Forwards boolean-only Client input activity over the active QUIC tunnel to the Host.
/// No-op when not in an active Client session.
#[tauri::command]
pub async fn report_client_input(
    state: State<'_, AppState>,
    activity: InputActivityPayload,
) -> AppResult<()> {
    if let Some(tunnel) = state.client_tunnel.read().await.as_ref() {
        tunnel.send_input_activity(&activity);
    }
    Ok(())
}

/// Sends an encrypted quick chat / clipboard message over the active QUIC tunnel.
#[tauri::command]
pub async fn send_chat_message(
    state: State<'_, AppState>,
    text: String,
) -> AppResult<ChatMessagePayload> {
    let trimmed = text.trim().to_owned();
    let my_name = state
        .storage
        .get_identity()
        .map(|i| i.username)
        .unwrap_or_else(|_| "Me".into());

    if let Some(tunnel) = state.client_tunnel.read().await.as_ref() {
        tunnel.send_chat(&trimmed)?;
        return Ok(make_chat_payload(my_name, trimmed, true));
    }

    let conns: Vec<_> = state.host_tunnel_conns.read().await.values().cloned().collect();
    if !conns.is_empty() {
        let mut sent_any = false;
        let mut last_err = None;
        for conn in &conns {
            match send_chat_on_connection(conn, &trimmed) {
                Ok(()) => sent_any = true,
                Err(e) => last_err = Some(e),
            }
        }
        if sent_any {
            return Ok(make_chat_payload(my_name, trimmed, true));
        }
        if let Some(err) = last_err {
            return Err(err);
        }
    }

    Err(AppError::Conflict(
        "Connect to a friend before sending quick chat messages.".into(),
    ))
}

/// Disconnects a specific peer (when `peer_endpoint_id` is supplied) or ALL active sessions.
/// Sunshine stops only when the last connected guest disconnects.
#[tauri::command]
pub async fn stop_session(
    app: AppHandle,
    state: State<'_, AppState>,
    peer_endpoint_id: Option<String>,
) -> AppResult<()> {
    let ep_opt = state.network.read().await.as_ref().map(|h| h.endpoint.clone());

    if let Some(target_id) = peer_endpoint_id.filter(|s| !s.trim().is_empty()) {
        let (removed, remaining_snap, empty) = {
            let mut guard = state.active_sessions.write().await;
            let removed = guard.remove(&target_id);
            (removed, sessions_snapshot(&guard), guard.is_empty())
        };
        if let Some(conn) = state.host_tunnel_conns.write().await.remove(&target_id) {
            conn.close(0u32.into(), b"session-ended");
        }
        if let Some(session) = removed {
            if session.role == crate::models::AppMode::Client {
                if let Some(tunnel) = state.client_tunnel.write().await.take() {
                    tunnel.stop();
                }
            }
            if let Some(ep) = ep_opt {
                let _ = control::send_session_end(&ep, &session.peer_endpoint_id, &session.session_id).await;
            }
        }
        if empty {
            state.sidecars.stop_all();
        }
        emit_sessions_state(&app, &remaining_snap);
        return Ok(());
    }

    // Disconnect ALL active sessions.
    let drained: Vec<ActiveSession> = {
        let mut guard = state.active_sessions.write().await;
        guard.drain().map(|(_, s)| s).collect()
    };

    if let Some(tunnel) = state.client_tunnel.write().await.take() {
        tunnel.stop();
    }
    for (_, conn) in state.host_tunnel_conns.write().await.drain() {
        conn.close(0u32.into(), b"session-ended");
    }
    state.sidecars.stop_all();

    if let Some(ep) = ep_opt {
        for session in drained {
            let _ = control::send_session_end(&ep, &session.peer_endpoint_id, &session.session_id)
                .await;
        }
    }

    emit_sessions_state(&app, &[]);
    Ok(())
}

/// Checks whether an external Sunshine service/process is blocking Photon's ports.
/// Ignores Sunshine when managed by Photon itself.
#[tauri::command]
pub async fn check_port_conflict(state: State<'_, AppState>) -> AppResult<Option<String>> {
    if !state.active_sessions.read().await.is_empty() || state.sidecars.is_sunshine_running() {
        return Ok(None);
    }
    Ok(detect_external_sunshine_conflict().await)
}

/// Stops an external background Sunshine service/process (single UAC prompt on Windows;
/// sets `SunshineService` startup to Manual so it stops auto-launching on reboot).
#[tauri::command]
pub async fn stop_conflicting_sunshine(state: State<'_, AppState>) -> AppResult<Option<String>> {
    if !state.active_sessions.read().await.is_empty() {
        return Err(AppError::Conflict(
            "Disconnect all active sessions before stopping background streaming engines.".into(),
        ));
    }
    state.sidecars.stop_sunshine();
    tokio::task::spawn_blocking(stop_external_sunshine)
        .await
        .map_err(|e| AppError::Internal(format!("Conflict cleanup task failed: {e}")))??;
    // Give Windows a brief moment to release TCP sockets after stopping the service.
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
    Ok(detect_external_sunshine_conflict().await)
}

/// Checks whether Sunshine and Moonlight are installed on this system.
#[tauri::command]
pub fn get_dependency_status() -> DependencyStatus {
    deps::check_dependencies()
}

/// Launches the native installer command (winget / brew / paru / pacman / flatpak)
/// to install any missing Sunshine or Moonlight dependency.
#[tauri::command]
pub fn install_dependencies() -> AppResult<DependencyStatus> {
    let status = deps::check_dependencies();
    deps::launch_installer(&status)?;
    Ok(status)
}

/// On Linux, opens a terminal to grant `cap_sys_admin+p` on the installed `sunshine` binary
/// so `capture = kms` works across Hyprland, KDE, GNOME, Sway, and X11.
#[tauri::command]
pub fn grant_sunshine_kms() -> AppResult<DependencyStatus> {
    #[cfg(target_os = "linux")]
    {
        let Some(bin) = deps::find_sunshine() else {
            return Err(AppError::NotFound(
                "Sunshine is not installed yet. Install Sunshine first.".into(),
            ));
        };
        if deps::check_sunshine_kms_cap(Some(&bin)) {
            return Ok(deps::check_dependencies());
        }
        let Some(cmd) = deps::grant_sunshine_kms_command(&bin) else {
            return Err(AppError::InvalidInput(
                "Flatpak Sunshine does not support host setcap. Use the native pacman/paru Sunshine package for KMS capture.".into(),
            ));
        };
        let shell_cmd = format!(
            "echo 'Granting CAP_SYS_ADMIN for Sunshine KMS capture (Hyprland/KDE/GNOME/X11)...'; {cmd} && (if command -v getcap >/dev/null 2>&1; then getcap \"$(readlink -f \"$(command -v sunshine)\")\"; fi); echo ''; echo 'Done! Return to Photon and click Re-check. Press Enter to close.'; read -r _"
        );
        if !deps::launch_shell_in_terminal(&shell_cmd) {
            return Err(AppError::Internal(format!(
                "Could not detect a terminal emulator. Run manually:\n{cmd}"
            )));
        }
        Ok(deps::check_dependencies())
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok(deps::check_dependencies())
    }
}

/// On macOS, opens Terminal to install BlackHole 2ch via Homebrew for per-app audio routing.
#[tauri::command]
pub fn install_blackhole_2ch() -> AppResult<DependencyStatus> {
    deps::launch_blackhole_installer()?;
    Ok(deps::check_dependencies())
}

/// On macOS, requests Post Event (mouse/keyboard) permission and opens the right System Settings pane.
#[tauri::command]
pub fn request_macos_input_permission() -> AppResult<DependencyStatus> {
    let _ = deps::request_macos_input_permission()?;
    Ok(deps::check_dependencies())
}

/// On Windows, opens PowerShell to uninstall any previous Sunshine and install the forked
/// Sunshine build with `excluded_audio_pid` WASAPI Process Loopback support.
#[tauri::command]
pub fn install_patched_sunshine() -> AppResult<DependencyStatus> {
    deps::launch_patched_sunshine_installer()?;
    Ok(deps::check_dependencies())
}

/// Checks GitHub Releases (`Zatch07/photon`) for a newer version.
#[tauri::command]
pub async fn check_for_updates() -> AppResult<UpdateCheckResult> {
    updater::check_for_updates().await
}

/// Downloads the verified GitHub Release installer for this OS and launches it.
/// Exits Photon cleanly on Windows/AppImage once the installer starts.
#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    asset_url: String,
    asset_name: String,
) -> AppResult<UpdateInstallResult> {
    let result = updater::download_and_install(&asset_url, &asset_name).await?;
    if result.should_exit {
        let app_handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(650)).await;
            if let Some(state) = tauri::Manager::try_state::<AppState>(&app_handle) {
                state.request_quit();
            }
            app_handle.exit(0);
        });
    }
    Ok(result)
}

/// Returns the in-memory diagnostic log buffer and `photon.log` file path.
#[tauri::command]
pub fn get_logs() -> LogsSnapshot {
    LogStore::global().snapshot()
}

/// Clears the in-memory diagnostic log buffer shown in the Logs tab.
#[tauri::command]
pub fn clear_logs() {
    LogStore::global().clear();
}

fn generate_session_id() -> String {
    let bytes = SecretKey::generate().to_bytes();
    HEXLOWER.encode(&bytes[..16])
}

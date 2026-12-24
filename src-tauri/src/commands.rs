use tauri::State;

use crate::audio;
use crate::error::{AppError, AppResult};
use crate::models::{
    AppMode, AppSettings, AudioAppStream, BootstrapPayload, Friend, FriendRequestRecord,
    IdentityInfo, InputPermissions,
};
use crate::state::AppState;

/// Loads the initial dashboard snapshot (identity, mode, settings, friends, requests).
#[tauri::command]
pub async fn get_bootstrap(state: State<'_, AppState>) -> AppResult<BootstrapPayload> {
    let identity = state.storage.get_identity()?;
    let settings = state.storage.get_settings()?;
    let friends = state.storage.list_friends()?;
    let friend_requests = state.storage.list_friend_requests()?;
    let mode = *state.mode.read().await;
    let network_ready = state.network.read().await.is_some();

    Ok(BootstrapPayload {
        identity,
        mode,
        settings,
        friends,
        friend_requests,
        network_ready,
    })
}

/// Returns the device's permanent `EndpointId` and current username.
#[tauri::command]
pub fn get_identity(state: State<'_, AppState>) -> AppResult<IdentityInfo> {
    state.storage.get_identity()
}

/// Switches between Host and Client operating modes and persists the preference.
#[tauri::command]
pub async fn set_mode(state: State<'_, AppState>, mode: AppMode) -> AppResult<AppMode> {
    state.storage.set_default_mode(mode)?;
    *state.mode.write().await = mode;
    Ok(mode)
}

/// Returns the strictly whitelisted saved friends list.
#[tauri::command]
pub fn list_friends(state: State<'_, AppState>) -> AppResult<Vec<Friend>> {
    state.storage.list_friends()
}

/// Removes a friend from local storage.
#[tauri::command]
pub fn remove_friend(state: State<'_, AppState>, endpoint_id: String) -> AppResult<()> {
    state.storage.remove_friend(&endpoint_id)
}

/// Lists pending incoming and outgoing friend requests.
#[tauri::command]
pub fn list_friend_requests(state: State<'_, AppState>) -> AppResult<Vec<FriendRequestRecord>> {
    state.storage.list_friend_requests()
}

/// Validates and records an outgoing friend request.
/// Phase 2 will also transmit `ControlMessage::FriendRequest` over iroh.
#[tauri::command]
pub fn send_friend_request(
    state: State<'_, AppState>,
    endpoint_id: String,
    alias: Option<String>,
) -> AppResult<FriendRequestRecord> {
    state
        .storage
        .create_outgoing_friend_request(&endpoint_id, alias.as_deref())
}

/// Accepts a pending friend request and saves the peer permanently.
#[tauri::command]
pub fn accept_friend_request(state: State<'_, AppState>, endpoint_id: String) -> AppResult<Friend> {
    state.storage.accept_friend_request(&endpoint_id)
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

/// Saves updated profile, networking, streaming, and audio exclusion settings.
#[tauri::command]
pub fn update_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> AppResult<AppSettings> {
    state.storage.update_settings(&settings)
}

/// Lists active Linux PipeWire audio streams (empty placeholder on non-Linux or Phase 1).
#[tauri::command]
pub fn list_audio_apps(state: State<'_, AppState>) -> AppResult<Vec<AudioAppStream>> {
    let excluded = state.storage.get_settings()?.excluded_audio_apps;
    Ok(audio::list_running_streams(&excluded))
}

/// Toggles exclusion/muting of a specific PipeWire audio app from Sunshine capture.
#[tauri::command]
pub fn set_audio_app_excluded(
    state: State<'_, AppState>,
    app_name: String,
    excluded: bool,
) -> AppResult<Vec<String>> {
    state.storage.set_audio_app_excluded(&app_name, excluded)
}

/// Initiates a session request to a saved, online friend (implemented in Phase 3).
#[tauri::command]
pub async fn send_session_request(
    state: State<'_, AppState>,
    endpoint_id: String,
) -> AppResult<()> {
    if !state.storage.is_friend(&endpoint_id)? {
        return Err(AppError::InvalidInput(
            "Only saved friends can receive session requests".into(),
        ));
    }
    Err(AppError::NotImplemented(
        "Session signaling & QUIC tunneling will be enabled in Phase 3",
    ))
}

/// Responds to an incoming Host session request modal (implemented in Phase 3).
#[tauri::command]
pub async fn respond_session_request(
    _session_id: String,
    _accepted: bool,
    _permissions: InputPermissions,
) -> AppResult<()> {
    Err(AppError::NotImplemented(
        "Session responses & Sunshine orchestration will be enabled in Phase 3–4",
    ))
}

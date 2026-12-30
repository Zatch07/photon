use serde::{Deserialize, Serialize};

/// Active operating role for the local device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AppMode {
    Host,
    #[default]
    Client,
}

/// Public identity exposed to the frontend and exchanged with friends.
/// The underlying `iroh::SecretKey` is never serialized over IPC.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityInfo {
    pub endpoint_id: String,
    pub username: String,
}

/// Live presence state for a saved friend (populated in Phase 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PresenceStatus {
    Online,
    #[default]
    Offline,
}

/// A permanently saved, whitelisted friend.
/// Only entries in this list are displayed on the Dashboard and permitted to
/// initiate session requests.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Friend {
    pub endpoint_id: String,
    /// Effective display name (custom `nickname` if set, otherwise `remote_username`).
    pub username: String,
    #[serde(default)]
    pub nickname: Option<String>,
    #[serde(default)]
    pub remote_username: String,
    pub status: PresenceStatus,
    #[serde(default)]
    pub latency_ms: Option<u32>,
    pub added_at: String,
    pub last_seen_at: Option<String>,
    #[serde(default)]
    pub default_permissions: InputPermissions,
    #[serde(default)]
    pub auto_accept: bool,
    /// Optional per-friend streaming quality override (falls back to global `settings.streaming`).
    #[serde(default)]
    pub streaming_profile: Option<StreamingSettings>,
    /// Remote peer's OS reported via `PresencePong` (e.g. `"windows"`, `"linux"`, `"macos"`).
    #[serde(default)]
    pub peer_os: Option<String>,
}

/// Direction of a pending friend request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RequestDirection {
    Incoming,
    Outgoing,
}

/// Lifecycle state of a friend request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RequestState {
    Pending,
    Accepted,
    Rejected,
}

/// Stored incoming or outgoing friend request.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendRequestRecord {
    pub endpoint_id: String,
    pub username: String,
    pub direction: RequestDirection,
    pub state: RequestState,
    pub created_at: String,
}

/// Per-session input permissions granted by the Host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputPermissions {
    pub gamepad: bool,
    pub mouse: bool,
    pub keyboard: bool,
}

/// Boolean-only live input activity telemetry sent from Client to Host
/// during an active session (never contains key codes, text, or coordinates).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputActivityPayload {
    #[serde(default)]
    pub peer_endpoint_id: Option<String>,
    pub mouse: bool,
    pub keyboard: bool,
    pub gamepad: bool,
    pub gamepad_connected: bool,
}

/// Live QUIC tunnel telemetry (path type, RTT, throughput) emitted every second.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionTelemetry {
    #[serde(default)]
    pub peer_endpoint_id: Option<String>,
    pub connected: bool,
    /// `"direct"`, `"relay"`, or `"unknown"`.
    pub path_kind: String,
    pub rtt_ms: Option<u32>,
    pub tx_mbps: f32,
    pub rx_mbps: f32,
    pub relay_url: Option<String>,
}

/// Encrypted quick chat / clipboard message exchanged over the active QUIC tunnel.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessagePayload {
    pub id: String,
    pub sender: String,
    pub text: String,
    pub timestamp_ms: i64,
    pub from_self: bool,
}

impl Default for InputPermissions {
    fn default() -> Self {
        Self {
            gamepad: true,
            mouse: true,
            keyboard: true,
        }
    }
}

/// Supported video resolution presets passed to Sunshine / Moonlight.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolutionPreset {
    pub width: u32,
    pub height: u32,
}

impl Default for ResolutionPreset {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
        }
    }
}

/// Streaming quality presets configured in Settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamingSettings {
    /// Target video bitrate in kbps (e.g. 20_000 = 20 Mbps).
    pub bitrate_kbps: u32,
    pub resolution: ResolutionPreset,
    pub fps: u32,
}

impl Default for StreamingSettings {
    fn default() -> Self {
        Self {
            bitrate_kbps: 20_000,
            resolution: ResolutionPreset::default(),
            fps: 60,
        }
    }
}

/// Persisted user settings returned to and updated by the Settings page.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub username: String,
    /// Optional self-hosted `iroh-relay` URL override. `None` uses `presets::N0`.
    pub custom_relay_url: Option<String>,
    pub streaming: StreamingSettings,
    /// PipeWire application names / node names excluded from host audio capture.
    pub excluded_audio_apps: Vec<String>,
    pub default_mode: AppMode,
    /// Optional cap on simultaneous Host connections (`None` = Unlimited, scales with bandwidth).
    #[serde(default)]
    pub max_host_sessions: Option<u32>,
    /// Sunshine virtual gamepad emulation mode: `"auto"`, `"x360"`, or `"ds4"`.
    #[serde(default = "default_gamepad_mode")]
    pub gamepad_mode: String,
    /// Linux Sunshine screen capture backend: `"smart"` (default), `"kms"`, `"auto"`, `"wlr"`, `"kwin"`, `"x11"`, `"portal"`, or `"nvfbc"`.
    #[serde(default = "default_linux_capture")]
    pub linux_capture: String,
    /// Client Moonlight mouse mode: `"desktop"` (`--absolute-mouse`, visible cursor) or `"game"` (relative FPS mouse-look).
    #[serde(default = "default_client_mouse_mode")]
    pub client_mouse_mode: String,
    /// Host Sunshine video encoder: `"smart"` (default: `vaapi` on Linux AMD/Intel), `"auto"`, `"vaapi"`, `"nvenc"`, `"vulkan"`, or `"software"`.
    #[serde(default = "default_host_encoder")]
    pub host_encoder: String,
    /// When `true` (default), closing the window hides Photon to the system tray so Host/P2P stays online.
    /// When `false`, clicking the window close button quits Photon and tears down sidecars immediately.
    #[serde(default = "default_close_to_tray")]
    pub close_to_tray: bool,
    /// When `true` (default), shows native OS notifications for requests, friend online, and chat while unfocused.
    #[serde(default = "default_desktop_notifications")]
    pub desktop_notifications: bool,
    /// Client Moonlight video codec preference: `"auto"`, `"H.264"`, `"HEVC"`, or `"AV1"`.
    #[serde(default = "default_client_video_codec")]
    pub client_video_codec: String,
    /// macOS Host audio channel: `"normal"` (system audio tap) or `"blackhole"` (uses `BlackHole 2ch` if installed).
    #[serde(default = "default_macos_audio_mode")]
    pub macos_audio_mode: String,
}

fn default_gamepad_mode() -> String {
    "auto".to_owned()
}

fn default_linux_capture() -> String {
    "smart".to_owned()
}

fn default_client_mouse_mode() -> String {
    "desktop".to_owned()
}

fn default_host_encoder() -> String {
    "smart".to_owned()
}

fn default_close_to_tray() -> bool {
    true
}

fn default_desktop_notifications() -> bool {
    true
}

fn default_client_video_codec() -> String {
    "auto".to_owned()
}

fn default_macos_audio_mode() -> String {
    "normal".to_owned()
}

/// A running Linux PipeWire audio stream shown in Settings -> App Audio Muting.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioAppStream {
    pub id: String,
    pub name: String,
    pub binary: Option<String>,
    pub excluded: bool,
}

/// Snapshot sent to the frontend on initial boot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapPayload {
    pub identity: IdentityInfo,
    pub mode: AppMode,
    pub settings: AppSettings,
    pub friends: Vec<Friend>,
    pub friend_requests: Vec<FriendRequestRecord>,
    pub network_ready: bool,
    pub active_session: Option<ActiveSessionInfo>,
    #[serde(default)]
    pub active_sessions: Vec<ActiveSessionInfo>,
}

/// Incoming session request payload shown in the Host approval modal (Phase 3).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomingSessionPrompt {
    pub session_id: String,
    pub peer_endpoint_id: String,
    pub peer_username: String,
    pub requested_mode: AppMode,
    pub suggested_permissions: InputPermissions,
    #[serde(default)]
    pub permissions_locked: bool,
}

/// Result of creating/sending an outgoing friend request.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendFriendRequestResult {
    pub request: FriendRequestRecord,
    pub delivered: bool,
    pub note: Option<String>,
}

/// Live P2P endpoint status sent to the frontend.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkStatusPayload {
    pub ready: bool,
    pub endpoint_id: String,
    pub custom_relay_url: Option<String>,
    pub error: Option<String>,
}

/// Active streaming session snapshot emitted to the UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveSessionInfo {
    pub session_id: String,
    pub peer_endpoint_id: String,
    pub peer_username: String,
    pub role: AppMode,
    pub permissions: InputPermissions,
    pub tunnel_active: bool,
    pub tcp_ports: Vec<u16>,
    pub udp_ports: Vec<u16>,
    /// Assigned 1-based co-op player slot (`P1`, `P2`, ...) on Host sessions.
    #[serde(default)]
    pub player_slot: Option<u32>,
}

/// Result returned from `send_session_request`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRequestOutcome {
    pub accepted: bool,
    pub session: Option<ActiveSessionInfo>,
    pub reason: Option<String>,
}

/// Detection status for Sunshine (Host), Moonlight (Client), and virtual gamepad support.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencyStatus {
    pub sunshine_installed: bool,
    pub sunshine_path: Option<String>,
    pub moonlight_installed: bool,
    pub moonlight_path: Option<String>,
    #[serde(default)]
    pub gamepad_installed: bool,
    #[serde(default)]
    pub gamepad_supported: bool,
    #[serde(default)]
    pub gamepad_label: String,
    #[serde(default)]
    pub gamepad_detail: String,
    #[serde(default)]
    pub sunshine_kms_ready: bool,
    #[serde(default)]
    pub blackhole_installed: bool,
    #[serde(default)]
    pub sunshine_patched_audio: bool,
    #[serde(default)]
    pub macos_input_ready: bool,
    #[serde(default)]
    pub recommended_linux_capture: Option<String>,
    #[serde(default)]
    pub recommended_linux_capture_reason: Option<String>,
    pub platform_id: String,
    pub platform_label: String,
    pub install_command: String,
    pub auto_install_supported: bool,
}

/// Result of checking GitHub Releases for a newer version of Photon.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub release_notes: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size_bytes: Option<u64>,
}

/// Result of downloading and launching an update installer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInstallResult {
    pub message: String,
    pub should_exit: bool,
}

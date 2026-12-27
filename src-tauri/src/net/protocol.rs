use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::models::{AppMode, InputPermissions, StreamingSettings};

/// Maximum JSON control frame size (64 KiB) to guard against oversized payloads.
pub const MAX_CONTROL_MSG_BYTES: usize = 64 * 1024;

/// JSON control messages exchanged over `/stream-app/control/1`.
/// Strict whitelist: unknown `EndpointId`s are dropped unless the message is
/// an explicit `FriendRequest` (or `FriendAccept` matching a pending outgoing request).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ControlMessage {
    FriendRequest {
        endpoint_id: String,
        username: String,
    },
    FriendAccept {
        endpoint_id: String,
        username: String,
    },
    PresencePing {
        timestamp_ms: i64,
    },
    PresencePong {
        timestamp_ms: i64,
        username: String,
        mode: AppMode,
        #[serde(default)]
        peer_os: Option<String>,
    },
    SessionRequest {
        session_id: String,
        endpoint_id: String,
        username: String,
        requester_mode: AppMode,
        #[serde(default)]
        peer_os: Option<String>,
    },
    SessionResponse(SessionResponse),
    SessionEnd {
        session_id: String,
    },
    Ack {
        accepted: bool,
        message: Option<String>,
    },
}

/// Host's reply to a `SessionRequest`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SessionResponse {
    Accepted {
        session_id: String,
        permissions: InputPermissions,
        /// Optional one-time PIN used for automated Sunshine/Moonlight pairing.
        pairing_pin: Option<String>,
        /// Host-chosen resolution, FPS, and bitrate applied by the Client's Moonlight launch.
        #[serde(default)]
        host_streaming: Option<StreamingSettings>,
    },
    Declined {
        session_id: String,
        reason: Option<String>,
    },
}

/// Serializes a control message to bounded JSON bytes.
pub fn encode_message(msg: &ControlMessage) -> AppResult<Vec<u8>> {
    let bytes = serde_json::to_vec(msg)?;
    if bytes.len() > MAX_CONTROL_MSG_BYTES {
        return Err(AppError::InvalidInput(
            "Control message exceeds maximum size".into(),
        ));
    }
    Ok(bytes)
}

/// Deserializes a control message from JSON bytes.
pub fn decode_message(bytes: &[u8]) -> AppResult<ControlMessage> {
    if bytes.len() > MAX_CONTROL_MSG_BYTES {
        return Err(AppError::InvalidInput(
            "Control message exceeds maximum size".into(),
        ));
    }
    Ok(serde_json::from_slice(bytes)?)
}

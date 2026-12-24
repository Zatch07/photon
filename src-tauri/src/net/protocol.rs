use serde::{Deserialize, Serialize};

use crate::models::{AppMode, InputPermissions};

/// JSON control messages exchanged over `/stream-app/control/1`.
/// Strict whitelist: unknown `EndpointId`s are dropped unless the message is
/// an explicit `FriendRequest`.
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
    },
    SessionRequest {
        session_id: String,
        endpoint_id: String,
        username: String,
        requester_mode: AppMode,
    },
    SessionResponse(SessionResponse),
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
    },
    Declined {
        session_id: String,
        reason: Option<String>,
    },
}

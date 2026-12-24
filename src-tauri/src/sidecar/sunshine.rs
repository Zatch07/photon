//! Sunshine host configuration builder (verified against `../Sunshine/src/config.cpp`).
//! Phase 4 wires spawning the `binaries/sunshine` sidecar and auto-pairing via its local API.

use crate::models::{InputPermissions, StreamingSettings};

/// Generates a localhost-bound Sunshine configuration applying the Host's
/// per-session input permissions and streaming presets.
pub fn render_sunshine_config(
    permissions: InputPermissions,
    streaming: &StreamingSettings,
    virtual_sink: Option<&str>,
) -> String {
    let mut lines = vec![
        "bind_address = 127.0.0.1".to_owned(),
        "upnp = disabled".to_owned(),
        format!("controller = {}", bool_flag(permissions.gamepad)),
        format!("keyboard = {}", bool_flag(permissions.keyboard)),
        format!("mouse = {}", bool_flag(permissions.mouse)),
        format!("max_bitrate = {}", streaming.bitrate_kbps),
        "stream_audio = enabled".to_owned(),
    ];

    if let Some(sink) = virtual_sink.filter(|s| !s.trim().is_empty()) {
        lines.push(format!("virtual_sink = {}", sink.trim()));
    }

    lines.join("\n")
}

fn bool_flag(enabled: bool) -> &'static str {
    if enabled {
        "enabled"
    } else {
        "disabled"
    }
}

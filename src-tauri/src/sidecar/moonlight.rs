//! Moonlight client CLI argument builders (verified against `../moonlight-qt/app/cli/commandlineparser.cpp`).
//! Phase 4 wires spawning the `binaries/moonlight` sidecar pointing at `127.0.0.1`.

use crate::models::StreamingSettings;

pub const TUNNEL_HOST: &str = "127.0.0.1";

/// Builds arguments for `moonlight pair 127.0.0.1 --pin <4-digit>`.
pub fn pair_args(pin: &str) -> Vec<String> {
    vec![
        "pair".to_owned(),
        TUNNEL_HOST.to_owned(),
        "--pin".to_owned(),
        pin.to_owned(),
    ]
}

/// Builds arguments for `moonlight stream 127.0.0.1 "<app>" --resolution WxH --fps F --bitrate K`.
pub fn stream_args(app_name: &str, streaming: &StreamingSettings) -> Vec<String> {
    vec![
        "stream".to_owned(),
        TUNNEL_HOST.to_owned(),
        app_name.to_owned(),
        "--resolution".to_owned(),
        format!("{}x{}", streaming.resolution.width, streaming.resolution.height),
        "--fps".to_owned(),
        streaming.fps.to_string(),
        "--bitrate".to_owned(),
        streaming.bitrate_kbps.to_string(),
    ]
}

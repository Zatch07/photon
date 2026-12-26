//! Moonlight client CLI argument builders (verified against `../moonlight-qt/app/cli/commandlineparser.cpp`).

use crate::models::StreamingSettings;

pub const TUNNEL_HOST: &str = "127.0.0.1";
pub const DEFAULT_APP_NAME: &str = "Desktop";
/// Keeps Moonlight RTP video packets cleanly under iroh QUIC `max_datagram_size()`.
/// Verified minimum in `../moonlight-qt/app/cli/commandlineparser.cpp` is 1024.
pub const QUIC_SAFE_PACKET_SIZE: u32 = 1024;

/// Builds arguments for `moonlight pair 127.0.0.1 --pin <4-digit>`.
pub fn pair_args(pin: &str) -> Vec<String> {
    vec![
        "pair".to_owned(),
        TUNNEL_HOST.to_owned(),
        "--pin".to_owned(),
        pin.to_owned(),
    ]
}

/// Builds arguments for `moonlight stream 127.0.0.1 "<app>" --resolution WxH --fps F --bitrate K --packet-size 1024 --audio-on-host --multi-controller <--absolute-mouse|--no-absolute-mouse>`.
pub fn stream_args(
    app_name: &str,
    streaming: &StreamingSettings,
    client_mouse_mode: &str,
) -> Vec<String> {
    let mouse_flag = if client_mouse_mode.eq_ignore_ascii_case("game") {
        "--no-absolute-mouse"
    } else {
        "--absolute-mouse"
    };
    vec![
        "stream".to_owned(),
        TUNNEL_HOST.to_owned(),
        app_name.to_owned(),
        "--resolution".to_owned(),
        format!(
            "{}x{}",
            streaming.resolution.width, streaming.resolution.height
        ),
        "--fps".to_owned(),
        streaming.fps.to_string(),
        "--bitrate".to_owned(),
        streaming.bitrate_kbps.to_string(),
        "--packet-size".to_owned(),
        QUIC_SAFE_PACKET_SIZE.to_string(),
        "--audio-on-host".to_owned(),
        "--multi-controller".to_owned(),
        mouse_flag.to_owned(),
    ]
}

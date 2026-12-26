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

/// Builds arguments for `moonlight stream 127.0.0.1 "<app>" --resolution WxH --fps F --bitrate K --packet-size 1024 --audio-on-host --multi-controller <--absolute-mouse|--no-absolute-mouse> [--video-codec H.264|HEVC|AV1]`.
pub fn stream_args(
    app_name: &str,
    streaming: &StreamingSettings,
    client_mouse_mode: &str,
    client_video_codec: &str,
) -> Vec<String> {
    let mouse_flag = if client_mouse_mode.eq_ignore_ascii_case("game") {
        "--no-absolute-mouse"
    } else {
        "--absolute-mouse"
    };
    let mut args = vec![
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
    ];
    let codec = match client_video_codec.trim().to_ascii_lowercase().as_str() {
        "h.264" | "h264" => Some("H.264"),
        "hevc" | "h265" | "h.265" => Some("HEVC"),
        "av1" => Some("AV1"),
        _ => None,
    };
    if let Some(c) = codec {
        args.push("--video-codec".to_owned());
        args.push(c.to_owned());
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn includes_video_codec_flag_when_not_auto() {
        let s = StreamingSettings::default();
        let auto_args = stream_args("Desktop", &s, "desktop", "auto");
        assert!(!auto_args.iter().any(|a| a == "--video-codec"));

        let av1_args = stream_args("Desktop", &s, "game", "AV1");
        assert!(av1_args.windows(2).any(|w| w == ["--video-codec", "AV1"]));
        assert!(av1_args.iter().any(|a| a == "--no-absolute-mouse"));
    }
}

//! Cross-platform per-application audio muting / capture exclusion.
//!
//! - **Windows:** Uses native Core Audio (WASAPI `IAudioSessionManager2` + `ISimpleAudioVolume`)
//!   to list active audio playback apps and mute selected ones during Host sessions (auto-restored
//!   when the session ends or Photon exits). Zero drivers or Admin privileges required.
//! - **Linux:** Queries active playback streams via `pw-dump` and isolates excluded apps
//!   (e.g. Discord) from Sunshine's virtual capture sink (`photon_capture`).

#[cfg(target_os = "windows")]
mod windows_audio;

use crate::models::AudioAppStream;

#[cfg(target_os = "linux")]
pub const PHOTON_VIRTUAL_SINK: &str = "photon_capture";

/// Returns currently running audio playback apps merged with persisted exclusions.
pub fn list_running_streams(excluded_apps: &[String]) -> Vec<AudioAppStream> {
    #[cfg(target_os = "windows")]
    {
        windows_audio::list_sessions(excluded_apps)
    }

    #[cfg(target_os = "linux")]
    {
        list_pipewire_streams(excluded_apps)
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = excluded_apps;
        Vec::new()
    }
}

/// Applies per-app audio muting/exclusion when starting a Host session.
/// Returns `Some(sink_name)` when Sunshine should capture from a virtual sink (Linux PipeWire).
pub fn apply_capture_exclusions(excluded_apps: &[String]) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        windows_audio::mute_matching_sessions(excluded_apps);
        None
    }

    #[cfg(target_os = "linux")]
    {
        if excluded_apps.is_empty() {
            return None;
        }
        if let Err(err) = ensure_virtual_sink_linux() {
            tracing::warn!(%err, "Could not create PipeWire virtual sink for audio exclusion");
            return None;
        }
        if let Err(err) = route_streams_linux(excluded_apps) {
            tracing::warn!(%err, "Failed to apply PipeWire app audio routing");
        }
        Some(PHOTON_VIRTUAL_SINK.to_owned())
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = excluded_apps;
        None
    }
}

/// Restores any app audio that Photon muted for the Host session (safe to call anytime).
pub fn restore_capture_exclusions() {
    #[cfg(target_os = "windows")]
    {
        windows_audio::restore_muted_sessions();
    }
}

/// Updates mute state immediately when a user toggles an app mid-session while hosting.
pub fn sync_app_exclusion_live(app_name: &str, excluded: bool) {
    #[cfg(target_os = "windows")]
    {
        if excluded {
            windows_audio::mute_matching_sessions(&[app_name.to_owned()]);
        } else {
            windows_audio::unmute_matching_app(app_name);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app_name, excluded);
    }
}

/// Parses `pw-dump` JSON output into `AudioAppStream` records.
pub fn parse_pw_dump(json_str: &str, excluded_apps: &[String]) -> Vec<AudioAppStream> {
    let Ok(objects) = serde_json::from_str::<serde_json::Value>(json_str) else {
        return Vec::new();
    };
    let Some(items) = objects.as_array() else {
        return Vec::new();
    };

    let mut seen_names = std::collections::HashSet::new();
    let mut streams = Vec::new();

    for obj in items {
        let Some(obj_type) = obj.get("type").and_then(|v| v.as_str()) else {
            continue;
        };
        if !obj_type.contains("Interface:Node") {
            continue;
        }

        let Some(props) = obj.pointer("/info/props") else {
            continue;
        };

        let media_class = props
            .get("media.class")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        if media_class != "Stream/Output/Audio" {
            continue;
        }

        let id = obj
            .get("id")
            .and_then(|v| v.as_u64())
            .map(|n| n.to_string())
            .unwrap_or_default();

        let name = props
            .get("application.name")
            .or_else(|| props.get("node.description"))
            .or_else(|| props.get("node.name"))
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown App")
            .trim()
            .to_owned();

        if name.is_empty() || !seen_names.insert(name.to_lowercase()) {
            continue;
        }

        let binary = props
            .get("application.process.binary")
            .and_then(|v| v.as_str())
            .map(str::to_owned);

        let excluded = is_excluded(&name, binary.as_deref(), excluded_apps);
        streams.push(AudioAppStream {
            id,
            name,
            binary,
            excluded,
        });
    }

    streams.sort_by_key(|a| a.name.to_lowercase());
    streams
}

pub(crate) fn is_excluded(name: &str, binary: Option<&str>, excluded_apps: &[String]) -> bool {
    let name_lower = name.to_lowercase();
    let bin_lower = binary.map(str::to_lowercase);
    excluded_apps.iter().any(|entry| {
        let needle = entry.trim().to_lowercase();
        !needle.is_empty()
            && (name_lower.contains(&needle)
                || bin_lower.as_deref().is_some_and(|b| b.contains(&needle)))
    })
}

#[cfg(target_os = "linux")]
fn list_pipewire_streams(excluded_apps: &[String]) -> Vec<AudioAppStream> {
    let output = match std::process::Command::new("pw-dump").output() {
        Ok(out) if out.status.success() => out,
        Ok(out) => {
            tracing::debug!(code = ?out.status.code(), "pw-dump exited non-zero");
            return Vec::new();
        }
        Err(err) => {
            tracing::debug!(%err, "pw-dump unavailable");
            return Vec::new();
        }
    };
    let text = String::from_utf8_lossy(&output.stdout);
    parse_pw_dump(&text, excluded_apps)
}

#[cfg(target_os = "linux")]
fn ensure_virtual_sink_linux() -> Result<(), String> {
    let list = std::process::Command::new("pactl")
        .args(["list", "sinks", "short"])
        .output()
        .map_err(|e| format!("pactl failed: {e}"))?;
    let sinks_text = String::from_utf8_lossy(&list.stdout);
    if sinks_text.contains(PHOTON_VIRTUAL_SINK) {
        return Ok(());
    }

    let status = std::process::Command::new("pactl")
        .args([
            "load-module",
            "module-null-sink",
            &format!("sink_name={PHOTON_VIRTUAL_SINK}"),
            "sink_properties=device.description=Photon_Game_Audio",
        ])
        .status()
        .map_err(|e| format!("Failed to create null sink: {e}"))?;

    if !status.success() {
        return Err("pactl load-module module-null-sink returned non-zero".into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn route_streams_linux(excluded_apps: &[String]) -> Result<(), String> {
    let default_sink_out = std::process::Command::new("pactl")
        .args(["get-default-sink"])
        .output()
        .map_err(|e| format!("pactl get-default-sink failed: {e}"))?;
    let default_sink = String::from_utf8_lossy(&default_sink_out.stdout)
        .trim()
        .to_owned();

    let streams = list_pipewire_streams(excluded_apps);
    for stream in streams {
        let target_sink = if stream.excluded {
            if default_sink.is_empty() || default_sink == PHOTON_VIRTUAL_SINK {
                continue;
            }
            default_sink.as_str()
        } else {
            PHOTON_VIRTUAL_SINK
        };

        let _ = std::process::Command::new("pactl")
            .args(["move-sink-input", &stream.id, target_sink])
            .status();
    }
    Ok(())
}

//! Cross-platform per-application audio muting / capture exclusion.
//!
//! - **Windows:** Uses native Core Audio (WASAPI `IAudioSessionManager2` + `ISimpleAudioVolume`)
//!   to list active audio playback apps and mute selected ones during Host sessions (auto-restored
//!   when the session ends or Photon exits). Zero drivers or Admin privileges required.
//! - **Linux (PipeWire / `pipewire-pulse`):** Uses `pactl` sink-input index mapping, creates a
//!   temporary `photon_capture` null sink + `module-loopback` back to the host's real speakers/headphones
//!   so the host hears both games and excluded apps (e.g. `discord-canary`) while friends hear
//!   game audio only with zero voice echo. Unloads everything cleanly on disconnect.
//! - **macOS:** Lists running `.app` bundles cleanly; native Core Audio Process Tap muting or
//!   BlackHole 2ch routing can be layered on top once tested on macOS 14.2+.

#[cfg(target_os = "macos")]
mod macos_audio;
#[cfg(target_os = "windows")]
mod windows_audio;

use crate::models::AudioAppStream;

#[cfg(target_os = "linux")]
pub const PHOTON_VIRTUAL_SINK: &str = "photon_capture";

#[cfg(target_os = "linux")]
#[derive(Debug, Default)]
struct LinuxAudioState {
    default_sink: String,
    null_sink_module_id: Option<String>,
    loopback_module_id: Option<String>,
}

#[cfg(target_os = "linux")]
static LINUX_AUDIO_STATE: std::sync::OnceLock<std::sync::Mutex<Option<LinuxAudioState>>> =
    std::sync::OnceLock::new();

#[cfg(target_os = "linux")]
fn linux_state() -> &'static std::sync::Mutex<Option<LinuxAudioState>> {
    LINUX_AUDIO_STATE.get_or_init(|| std::sync::Mutex::new(None))
}

/// Returns currently running audio playback apps merged with persisted exclusions.
pub fn list_running_streams(excluded_apps: &[String]) -> Vec<AudioAppStream> {
    #[cfg(target_os = "windows")]
    {
        windows_audio::list_sessions(excluded_apps)
    }

    #[cfg(target_os = "linux")]
    {
        list_linux_streams(excluded_apps)
    }

    #[cfg(target_os = "macos")]
    {
        macos_audio::list_running_apps(excluded_apps)
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        let _ = excluded_apps;
        Vec::new()
    }
}

/// Applies per-app audio muting/exclusion when starting a Host session.
/// Returns `Some(sink_name)` when Sunshine should capture from a virtual sink
/// (Linux PipeWire `photon_capture` or macOS `BlackHole 2ch` when selected and installed).
pub fn apply_capture_exclusions(excluded_apps: &[String], macos_audio_mode: &str) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        let _ = macos_audio_mode;
        // Do NOT mute apps via Windows WASAPI ISimpleAudioVolume — that silences Discord/voice chat
        // for the Host too instead of only excluding it from the stream.
        if !excluded_apps.is_empty() {
            tracing::info!(
                excluded = ?excluded_apps,
                "Skipping local Windows mute so voice chat stays audible to Host (use a virtual audio cable / separate output device for stream-only exclusion)"
            );
        }
        None
    }

    #[cfg(target_os = "linux")]
    {
        let _ = macos_audio_mode;
        if excluded_apps.is_empty() {
            return None;
        }
        match setup_linux_stream_isolation(excluded_apps) {
            Ok(sink) => Some(sink),
            Err(err) => {
                tracing::warn!(%err, "Could not set up PipeWire stream-only exclusion");
                None
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        let installed = crate::sidecar::deps::check_blackhole_2ch_installed();
        macos_audio::resolve_macos_audio_sink(macos_audio_mode, installed, excluded_apps)
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        let _ = (excluded_apps, macos_audio_mode);
        None
    }
}

/// Resolves the top-level PID of the first excluded app on Windows so patched Sunshine
/// can use WASAPI Process Loopback (`PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE`).
/// Always returns `None` on Linux and macOS.
pub fn resolve_windows_excluded_pid(excluded_apps: &[String]) -> Option<u32> {
    #[cfg(target_os = "windows")]
    {
        windows_audio::find_excluded_root_pid(excluded_apps)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = excluded_apps;
        None
    }
}

/// Restores any app audio that Photon muted/rerouted for the Host session (safe to call anytime).
pub fn restore_capture_exclusions() {
    #[cfg(target_os = "windows")]
    {
        windows_audio::restore_muted_sessions();
    }
    #[cfg(target_os = "linux")]
    {
        teardown_linux_stream_isolation();
    }
}

/// Updates mute/routing state immediately when a user toggles an app mid-session while hosting.
pub fn sync_app_exclusion_live(app_name: &str, excluded: bool) {
    #[cfg(target_os = "windows")]
    {
        // Keep local Windows audio unmuted; always ensure any legacy mute is cleared if unchecked.
        if !excluded {
            windows_audio::unmute_matching_app(app_name);
        }
    }
    #[cfg(target_os = "linux")]
    {
        route_single_app_linux(app_name, excluded);
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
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
    let name_norm = normalize_app_token(&name_lower);
    let bin_lower = binary.map(str::to_lowercase);
    let bin_norm = bin_lower.as_deref().map(normalize_app_token);
    excluded_apps.iter().any(|entry| {
        let needle = entry.trim().to_lowercase();
        let needle_norm = normalize_app_token(&needle);
        !needle.is_empty()
            && (name_lower.contains(&needle)
                || (!needle_norm.is_empty() && name_norm.contains(&needle_norm))
                || bin_lower.as_deref().is_some_and(|b| b.contains(&needle))
                || (!needle_norm.is_empty()
                    && bin_norm.as_deref().is_some_and(|b| b.contains(&needle_norm))))
    })
}

fn normalize_app_token(raw: &str) -> String {
    raw.chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

/// Parses `pactl list sink-inputs` output into `AudioAppStream` records whose `id`
/// matches the exact index expected by `pactl move-sink-input`.
pub fn parse_pactl_sink_inputs(text: &str, excluded_apps: &[String]) -> Vec<AudioAppStream> {
    let mut streams = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();

    let mut cur_id: Option<String> = None;
    let mut cur_app_name: Option<String> = None;
    let mut cur_binary: Option<String> = None;
    let mut cur_node_name: Option<String> = None;
    let mut cur_media_name: Option<String> = None;

    let flush = |id: &mut Option<String>,
                 app_name: &mut Option<String>,
                 binary: &mut Option<String>,
                 node_name: &mut Option<String>,
                 media_name: &mut Option<String>,
                 streams: &mut Vec<AudioAppStream>,
                 seen_ids: &mut std::collections::HashSet<String>| {
        let Some(sink_input_id) = id.take() else {
            return;
        };
        let app_n = app_name.take();
        let bin = binary.take();
        let node_n = node_name.take();
        let media_n = media_name.take();

        // Skip Photon's own loopback stream so we never route photon_capture back into itself.
        let is_photon_loopback = media_n
            .as_deref()
            .is_some_and(|m| m.to_lowercase().contains("photon_capture"))
            || node_n
                .as_deref()
                .is_some_and(|n| n.to_lowercase().contains("photon_capture"))
            || app_n
                .as_deref()
                .is_some_and(|n| n.to_lowercase().contains("loopback") && n.to_lowercase().contains("photon"));
        if is_photon_loopback {
            return;
        }

        let name = app_n
            .or_else(|| {
                bin.as_deref()
                    .and_then(|b| b.rsplit('/').next())
                    .map(str::to_owned)
            })
            .or(node_n)
            .or(media_n)
            .unwrap_or_else(|| format!("Stream #{sink_input_id}"))
            .trim()
            .to_owned();

        if name.is_empty() || !seen_ids.insert(sink_input_id.clone()) {
            return;
        }

        let binary_short = bin
            .as_deref()
            .and_then(|b| b.rsplit('/').next())
            .map(str::to_owned);
        // Match against full binary path too so names like `/usr/lib/discord-canary/DiscordCanary` hit.
        let excluded = is_excluded(&name, bin.as_deref(), excluded_apps);
        streams.push(AudioAppStream {
            id: sink_input_id,
            name,
            binary: binary_short,
            excluded,
        });
    };

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if let Some(rest) = line.strip_prefix("Sink Input #") {
            flush(
                &mut cur_id,
                &mut cur_app_name,
                &mut cur_binary,
                &mut cur_node_name,
                &mut cur_media_name,
                &mut streams,
                &mut seen_ids,
            );
            cur_id = Some(rest.trim().to_owned());
            continue;
        }
        if cur_id.is_none() {
            continue;
        }
        if let Some(val) = extract_pactl_prop(line, "application.name") {
            cur_app_name = Some(val);
        } else if let Some(val) = extract_pactl_prop(line, "application.process.binary") {
            cur_binary = Some(val);
        } else if let Some(val) = extract_pactl_prop(line, "node.name") {
            cur_node_name = Some(val);
        } else if let Some(val) = extract_pactl_prop(line, "media.name") {
            cur_media_name = Some(val);
        }
    }

    flush(
        &mut cur_id,
        &mut cur_app_name,
        &mut cur_binary,
        &mut cur_node_name,
        &mut cur_media_name,
        &mut streams,
        &mut seen_ids,
    );

    streams.sort_by_key(|a| a.name.to_lowercase());
    streams
}

fn extract_pactl_prop(line: &str, key: &str) -> Option<String> {
    let rest = line.strip_prefix(key)?.trim_start();
    let val = rest.strip_prefix('=')?.trim();
    let unquoted = val.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(val);
    let cleaned = unquoted.trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_owned())
    }
}

#[cfg(target_os = "linux")]
fn list_linux_streams(excluded_apps: &[String]) -> Vec<AudioAppStream> {
    if let Ok(out) = std::process::Command::new("pactl")
        .args(["list", "sink-inputs"])
        .output()
    {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            let parsed = parse_pactl_sink_inputs(&text, excluded_apps);
            // Deduplicate by app name for the UI selector while keeping the first sink-input ID.
            let mut seen_names = std::collections::HashSet::new();
            let mut deduped = Vec::new();
            for s in parsed {
                if seen_names.insert(s.name.to_lowercase()) {
                    deduped.push(s);
                }
            }
            return deduped;
        }
    }
    list_pipewire_streams(excluded_apps)
}

#[cfg(target_os = "linux")]
fn list_pactl_inputs_raw(excluded_apps: &[String]) -> Result<Vec<AudioAppStream>, String> {
    let out = std::process::Command::new("pactl")
        .args(["list", "sink-inputs"])
        .output()
        .map_err(|e| format!("pactl failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("pactl list sink-inputs exited {:?}", out.status.code()));
    }
    Ok(parse_pactl_sink_inputs(
        &String::from_utf8_lossy(&out.stdout),
        excluded_apps,
    ))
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
fn setup_linux_stream_isolation(excluded_apps: &[String]) -> Result<String, String> {
    let default_sink_out = std::process::Command::new("pactl")
        .args(["get-default-sink"])
        .output()
        .map_err(|e| format!("pactl get-default-sink failed: {e}"))?;
    let default_sink = String::from_utf8_lossy(&default_sink_out.stdout)
        .trim()
        .to_owned();
    if default_sink.is_empty() || default_sink == PHOTON_VIRTUAL_SINK {
        return Err("No physical default audio sink available for loopback".into());
    }

    let null_mod = load_pactl_module(&[
        "module-null-sink",
        &format!("sink_name={PHOTON_VIRTUAL_SINK}"),
        "sink_properties=device.description=Photon_Game_Audio",
    ])?;

    // Loop photon_capture.monitor -> real headphones/speakers so the Host still hears games.
    let loopback_mod = load_pactl_module(&[
        "module-loopback",
        &format!("source={PHOTON_VIRTUAL_SINK}.monitor"),
        &format!("sink={default_sink}"),
        "latency_msec=20",
        "source_dont_move=true",
        "sink_dont_move=true",
    ])?;

    if let Ok(mut guard) = linux_state().lock() {
        *guard = Some(LinuxAudioState {
            default_sink: default_sink.clone(),
            null_sink_module_id: null_mod,
            loopback_module_id: loopback_mod,
        });
    }

    // Move non-excluded apps (games) to photon_capture; keep excluded apps (e.g. discord-canary)
    // on the physical default sink so friends never hear themselves twice.
    let inputs = list_pactl_inputs_raw(excluded_apps)?;
    for input in inputs {
        let target = if input.excluded {
            default_sink.as_str()
        } else {
            PHOTON_VIRTUAL_SINK
        };
        let _ = std::process::Command::new("pactl")
            .args(["move-sink-input", &input.id, target])
            .status();
    }

    tracing::info!(
        virtual_sink = PHOTON_VIRTUAL_SINK,
        real_sink = %default_sink,
        excluded = ?excluded_apps,
        "PipeWire stream-only audio exclusion active"
    );
    Ok(PHOTON_VIRTUAL_SINK.to_owned())
}

#[cfg(target_os = "linux")]
fn route_single_app_linux(app_name: &str, excluded: bool) {
    let default_sink = match linux_state().lock().ok().and_then(|g| g.as_ref().map(|s| s.default_sink.clone())) {
        Some(s) if !s.is_empty() => s,
        _ => return,
    };
    let needle = [app_name.to_owned()];
    let Ok(inputs) = list_pactl_inputs_raw(&needle) else {
        return;
    };
    let target = if excluded {
        default_sink.as_str()
    } else {
        PHOTON_VIRTUAL_SINK
    };
    for input in inputs {
        if input.excluded {
            let _ = std::process::Command::new("pactl")
                .args(["move-sink-input", &input.id, target])
                .status();
        }
    }
}

#[cfg(target_os = "linux")]
fn teardown_linux_stream_isolation() {
    let state = match linux_state().lock() {
        Ok(mut g) => g.take(),
        Err(_) => None,
    };
    let Some(st) = state else {
        return;
    };

    if !st.default_sink.is_empty() {
        if let Ok(inputs) = list_pactl_inputs_raw(&[]) {
            for input in inputs {
                let _ = std::process::Command::new("pactl")
                    .args(["move-sink-input", &input.id, &st.default_sink])
                    .status();
            }
        }
    }

    if let Some(id) = st.loopback_module_id {
        let _ = std::process::Command::new("pactl")
            .args(["unload-module", &id])
            .status();
    }
    if let Some(id) = st.null_sink_module_id {
        let _ = std::process::Command::new("pactl")
            .args(["unload-module", &id])
            .status();
    }
    tracing::info!("Restored Linux PipeWire audio graph and unloaded photon_capture");
}

#[cfg(target_os = "linux")]
fn load_pactl_module(args: &[&str]) -> Result<Option<String>, String> {
    let out = std::process::Command::new("pactl")
        .arg("load-module")
        .args(args)
        .output()
        .map_err(|e| format!("pactl load-module failed: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "pactl load-module {:?} failed: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let id = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if id.is_empty() {
        Ok(None)
    } else {
        Ok(Some(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pactl_sink_inputs_and_skips_loopback() {
        let sample = r#"
Sink Input #42
	Driver: PipeWire
	Properties:
		media.name = "Playback"
		application.name = "Discord Canary"
		application.process.binary = "/usr/lib/discord-canary/DiscordCanary"

Sink Input #57
	Driver: PipeWire
	Properties:
		media.name = "Loopback of photon_capture.monitor"
		node.name = "loopback-123-photon_capture"

Sink Input #88
	Driver: PipeWire
	Properties:
		application.name = "Hollow Knight"
		application.process.binary = "/home/user/.local/share/Steam/steamapps/common/Hollow Knight/hollow_knight.x86_64"
"#;
        let parsed = parse_pactl_sink_inputs(sample, &["discord-canary".to_owned()]);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].id, "42");
        assert_eq!(parsed[0].name, "Discord Canary");
        assert!(parsed[0].excluded);
        assert_eq!(parsed[1].id, "88");
        assert_eq!(parsed[1].name, "Hollow Knight");
        assert!(!parsed[1].excluded);
    }
}

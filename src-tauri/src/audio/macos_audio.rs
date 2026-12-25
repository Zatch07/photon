//! macOS running-application discovery for the App Audio Muting selector.
//!
//! Note: True per-app audio muting on macOS requires either macOS 14.2+ Core Audio
//! Process Taps (a native Swift/ObjC helper) or a virtual audio driver such as
//! BlackHole 2ch (`brew install blackhole-2ch`). This module safely lists running
//! desktop apps and surfaces a clear log hint when exclusions are configured.

use std::collections::HashSet;

use crate::audio::is_excluded;
use crate::models::AudioAppStream;

/// Lists currently running macOS `.app` applications (excluding system daemons and Photon itself).
pub fn list_running_apps(excluded_apps: &[String]) -> Vec<AudioAppStream> {
    let output = match std::process::Command::new("ps")
        .args(["-axo", "pid=,comm="])
        .output()
    {
        Ok(out) if out.status.success() => out,
        _ => return Vec::new(),
    };

    let my_pid = std::process::id().to_string();
    let text = String::from_utf8_lossy(&output.stdout);
    let mut seen = HashSet::new();
    let mut apps = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim();
        let Some((pid_str, comm)) = trimmed.split_once(char::is_whitespace) else {
            continue;
        };
        let pid = pid_str.trim();
        let path = comm.trim();
        if pid.is_empty() || pid == my_pid || !path.contains(".app/Contents/MacOS/") {
            continue;
        }
        // Skip background helpers/renderers inside app bundles.
        if path.contains("Helper") || path.contains("Crashpad") {
            continue;
        }

        let app_name = path
            .split(".app/Contents/MacOS/")
            .next()
            .and_then(|before| before.rsplit('/').next())
            .map(str::trim)
            .unwrap_or_default();
        let binary = path.rsplit('/').next().map(str::to_owned);

        if app_name.is_empty()
            || app_name.eq_ignore_ascii_case("photon")
            || !seen.insert(app_name.to_lowercase())
        {
            continue;
        }

        let excluded = is_excluded(app_name, binary.as_deref(), excluded_apps);
        apps.push(AudioAppStream {
            id: pid.to_owned(),
            name: app_name.to_owned(),
            binary,
            excluded,
        });
    }

    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// Logs an honest status message on macOS when the user has configured app audio exclusions.
pub fn notify_macos_exclusions(excluded_apps: &[String]) {
    if excluded_apps.is_empty() {
        return;
    }
    tracing::info!(
        apps = ?excluded_apps,
        "macOS per-app audio muting is not yet active without BlackHole 2ch or a Core Audio Process Tap helper"
    );
}

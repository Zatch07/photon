//! Linux PipeWire per-application audio capture exclusion.
//!
//! Phase 4 will query running audio streams via `pw-dump` (or `pipewire-rs`)
//! and route excluded apps (e.g. Discord) outside Sunshine's virtual capture sink.

use crate::models::AudioAppStream;

/// Returns currently running PipeWire audio streams merged with persisted exclusions.
/// In Phase 1 this returns an empty list on platforms without PipeWire inspection wired yet.
pub fn list_running_streams(_excluded_apps: &[String]) -> Vec<AudioAppStream> {
    Vec::new()
}

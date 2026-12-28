//! Sunshine host configuration, local HTTPS API credentials, and automated pairing.
//!
//! Verified against `../Sunshine/src/config.cpp`, `../Sunshine/src/confighttp.cpp`,
//! and `../Sunshine/src/entry_handler.cpp`:
//! - Web UI / API defaults to `https://127.0.0.1:47990`.
//! - `GET /api/pin` returns `{ "pairings": [{ "id": "<32 hex>", "name": "...", "address": "..." }] }`.
//! - `POST /api/pin` expects `{ "pairing_id": "<32 hex>", "pin": "<4 digits>", "name": "<name>" }`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use data_encoding::HEXLOWER;
use iroh::SecretKey;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tauri_plugin_shell::ShellExt;

use crate::error::{AppError, AppResult};
use crate::models::{InputPermissions, StreamingSettings};

pub const SUNSHINE_API_URL: &str = "https://127.0.0.1:47990";
pub const SUNSHINE_API_USER: &str = "photon";
const SUNSHINE_CONF_FILE: &str = "sunshine.conf";
const SUNSHINE_CREDS_FILE: &str = "sunshine_creds.json";
const SUNSHINE_STATE_CREDS_FILE: &str = "sunshine_state_creds.json";
const SUNSHINE_STATE_FILE: &str = "sunshine_state.json";
const SUNSHINE_LOG_FILE: &str = "sunshine.log";
const SUNSHINE_APPS_FILE: &str = "apps.json";
const SUNSHINE_CREDS_DIR: &str = "credentials";
const SUNSHINE_PKEY_FILE: &str = "cakey.pem";
const SUNSHINE_CERT_FILE: &str = "cacert.pem";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SunshineCredentials {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
struct PendingPairingsResponse {
    pairings: Vec<PendingPairing>,
}

#[derive(Debug, Deserialize)]
struct PendingPairing {
    id: String,
    #[serde(default)]
    address: Option<String>,
}

/// Generates a localhost-bound Sunshine configuration applying the Host's
/// per-session input permissions, streaming presets, writable state/TLS/log paths,
/// and optional PipeWire sink.
#[allow(clippy::too_many_arguments)]
pub fn render_sunshine_config(
    permissions: InputPermissions,
    streaming: &StreamingSettings,
    virtual_sink: Option<&str>,
    excluded_audio_pid: Option<u32>,
    gamepad_mode: &str,
    linux_capture: Option<&str>,
    encoder: Option<&str>,
    credentials_file: &Path,
    state_file: &Path,
    log_path: &Path,
    pkey_file: &Path,
    cert_file: &Path,
    apps_file: &Path,
) -> String {
    let gp = match gamepad_mode.trim().to_ascii_lowercase().as_str() {
        "x360" => "x360",
        "ds4" => "ds4",
        _ => "auto",
    };
    let mut lines = vec![
        "sunshine_name = Photon".to_owned(),
        "bind_address = 127.0.0.1".to_owned(),
        "upnp = disabled".to_owned(),
        format!("controller = {}", bool_flag(permissions.gamepad)),
        format!("gamepad = {gp}"),
        format!("keyboard = {}", bool_flag(permissions.keyboard)),
        format!("mouse = {}", bool_flag(permissions.mouse)),
        format!("max_bitrate = {}", streaming.bitrate_kbps),
        "stream_audio = enabled".to_owned(),
        format!("file_state = {}", state_file.display()),
        format!("credentials_file = {}", credentials_file.display()),
        format!("log_path = {}", log_path.display()),
        format!("pkey = {}", pkey_file.display()),
        format!("cert = {}", cert_file.display()),
        format!("file_apps = {}", apps_file.display()),
    ];

    if let Some(cap) = linux_capture
        .map(str::trim)
        .map(str::to_ascii_lowercase)
        .filter(|c| matches!(c.as_str(), "kms" | "wlr" | "kwin" | "x11" | "portal" | "nvfbc"))
    {
        lines.push(format!("capture = {cap}"));
    }

    if let Some(enc) = encoder
        .map(str::trim)
        .map(str::to_ascii_lowercase)
        .filter(|e| matches!(e.as_str(), "vaapi" | "nvenc" | "vulkan" | "software"))
    {
        lines.push(format!("encoder = {enc}"));
    }

    if let Some(sink) = virtual_sink.filter(|s| !s.trim().is_empty()) {
        // On Linux and macOS, Sunshine ignores `virtual_sink` (Windows-only) and reads `audio_sink`.
        let key = audio_sink_config_key(cfg!(any(target_os = "linux", target_os = "macos")));
        lines.push(format!("{key} = {}", sink.trim()));
    }

    if let Some(pid) = excluded_audio_pid.filter(|&p| p > 0) {
        // Consumed by the Windows WASAPI Process Loopback Sunshine patch (`patches/sunshine/`).
        // Stock Sunshine safely ignores unknown config keys.
        lines.push(format!("excluded_audio_pid = {pid}"));
    }

    lines.join("\n")
}

/// Writes `sunshine.conf` and returns `(config_path, local_api_credentials)`.
#[allow(clippy::too_many_arguments)]
pub fn prepare_sunshine_files(
    runtime_dir: &Path,
    permissions: InputPermissions,
    streaming: &StreamingSettings,
    virtual_sink: Option<&str>,
    excluded_audio_pid: Option<u32>,
    gamepad_mode: &str,
    linux_capture: Option<&str>,
    encoder: Option<&str>,
) -> AppResult<(PathBuf, SunshineCredentials)> {
    let creds_dir = runtime_dir.join(SUNSHINE_CREDS_DIR);
    std::fs::create_dir_all(&creds_dir)?;

    let creds = load_or_create_creds(runtime_dir)?;
    let state_creds_path = runtime_dir.join(SUNSHINE_STATE_CREDS_FILE);
    let state_path = runtime_dir.join(SUNSHINE_STATE_FILE);
    let log_path = runtime_dir.join(SUNSHINE_LOG_FILE);
    let pkey_path = creds_dir.join(SUNSHINE_PKEY_FILE);
    let cert_path = creds_dir.join(SUNSHINE_CERT_FILE);
    let apps_path = runtime_dir.join(SUNSHINE_APPS_FILE);
    let conf_path = runtime_dir.join(SUNSHINE_CONF_FILE);

    let conf = render_sunshine_config(
        permissions,
        streaming,
        virtual_sink,
        excluded_audio_pid,
        gamepad_mode,
        linux_capture,
        encoder,
        &state_creds_path,
        &state_path,
        &log_path,
        &pkey_path,
        &cert_path,
        &apps_path,
    );
    std::fs::write(&conf_path, conf)?;

    // Sunshine 2026 rejects clients whose X.509 cert appears more than once in `sunshine_state.json`
    // ("Client certificate identity is not enabled" -> Error 401). Deduplicate automatically.
    deduplicate_sunshine_state(&state_path);

    Ok((conf_path, creds))
}

/// Removes duplicate client certificates from `sunshine_state.json` (keeping the newest entry
/// per unique certificate) so Sunshine's `is_client_enabled()` check never rejects a paired peer.
pub fn deduplicate_sunshine_state(state_path: &Path) {
    let Ok(raw) = std::fs::read_to_string(state_path) else {
        return;
    };
    let Some(updated) = deduplicate_state_json(&raw) else {
        return;
    };
    if let Err(err) = std::fs::write(state_path, updated) {
        tracing::warn!(%err, path = %state_path.display(), "Failed to write deduplicated sunshine_state.json");
    }
}

fn deduplicate_state_json(raw: &str) -> Option<String> {
    let mut doc: serde_json::Value = serde_json::from_str(raw).ok()?;
    let devices = doc.pointer_mut("/root/named_devices")?.as_array_mut()?;
    let orig_len = devices.len();
    if orig_len <= 1 {
        return None;
    }

    // Iterate from newest -> oldest, keeping the most recent entry per normalized cert PEM.
    let mut seen = std::collections::HashSet::new();
    let mut kept_rev = Vec::with_capacity(orig_len);
    for entry in devices.drain(..).rev() {
        let cert_key = entry
            .get("cert")
            .and_then(|v| v.as_str())
            .map(|s| s.chars().filter(|c| !c.is_whitespace()).collect::<String>())
            .unwrap_or_default();
        if cert_key.is_empty() || seen.insert(cert_key) {
            kept_rev.push(entry);
        }
    }
    kept_rev.reverse();
    let removed = orig_len.saturating_sub(kept_rev.len());
    *devices = kept_rev;

    if removed == 0 {
        return None;
    }
    tracing::info!(removed, remaining = devices.len(), "Removed duplicate client certificates from sunshine_state.json");
    serde_json::to_string_pretty(&doc).ok()
}

/// Ensures Sunshine has local API credentials set (`sunshine <conf> --creds` / `sunshine creds <user> <pass>`).
/// Verified against `../Sunshine/src/main.cpp` `cmd_to_func`: subcommand is `--creds` or `creds`;
/// Sunshine registers `"creds"` directly.
pub async fn ensure_sunshine_creds(
    app: &AppHandle,
    conf_path: &Path,
    creds: &SunshineCredentials,
) -> AppResult<()> {
    let output = app
        .shell()
        .sidecar("sunshine")
        .map_err(|e| AppError::Internal(format!("Sunshine sidecar not configured: {e}")))?
        .args([
            conf_path.to_string_lossy().as_ref(),
            "--creds",
            &creds.username,
            &creds.password,
        ])
        .output()
        .await;

    let output = match output {
        Ok(out) if out.status.success() => out,
        _ => app
            .shell()
            .sidecar("sunshine")
            .map_err(|e| AppError::Internal(format!("Sunshine sidecar not configured: {e}")))?
            .args(["creds", &creds.username, &creds.password])
            .output()
            .await
            .map_err(|e| AppError::Internal(format!("Failed to set Sunshine credentials: {e}")))?,
    };

    if !output.status.success() {
        tracing::warn!(
            code = ?output.status.code(),
            stderr = %String::from_utf8_lossy(&output.stderr),
            "Sunshine credential setup exited non-zero (may already be configured)"
        );
    }
    Ok(())
}

/// Generates a random 4-digit pairing PIN (`"0000"`..`"9999"`).
pub fn generate_pairing_pin() -> String {
    let bytes = SecretKey::generate().to_bytes();
    let num = u16::from_be_bytes([bytes[0], bytes[1]]) % 10_000;
    format!("{num:04}")
}

/// Polls Sunshine's local `127.0.0.1:47990/api/pin` endpoint and auto-approves
/// the incoming pairing request matching `pin` for the accepted friend.
/// `api_lock` serializes concurrent multi-friend pairing attempts so two peers
/// connecting simultaneously never steal each other's `pairing_id`.
pub async fn auto_approve_pairing(
    creds: SunshineCredentials,
    pin: String,
    client_name: String,
    timeout: Duration,
    api_lock: std::sync::Arc<tokio::sync::Mutex<()>>,
) -> AppResult<()> {
    // Separate clients: GET /api/pin returns immediately, whereas POST /api/pin blocks
    // in Sunshine (`nvhttp.cpp:1188`) until Moonlight finishes the full multi-step handshake.
    let get_http = reqwest::Client::builder()
        // Strictly targets Sunshine's self-signed loopback certificate on 127.0.0.1.
        .danger_accept_invalid_certs(true)
        .timeout(Duration::from_secs(4))
        .build()
        .map_err(|e| AppError::Internal(format!("Failed to build local HTTPS GET client: {e}")))?;

    let post_http = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(|e| AppError::Internal(format!("Failed to build local HTTPS POST client: {e}")))?;

    let pin_url = format!("{SUNSHINE_API_URL}/api/pin");
    let deadline = tokio::time::Instant::now() + timeout;
    let mut last_err: Option<String> = None;

    while tokio::time::Instant::now() < deadline {
        // Hold api_lock briefly across checking, unpairing stale duplicates, and submitting PIN.
        let _api_guard = api_lock.lock().await;
        match get_http
            .get(&pin_url)
            .basic_auth(&creds.username, Some(&creds.password))
            .send()
            .await
        {
            Ok(resp) => {
                let status = resp.status();
                if !status.is_success() {
                    let body = resp.text().await.unwrap_or_default();
                    log_dedup_err(
                        &mut last_err,
                        format!("GET /api/pin returned HTTP {status}: {}", body.trim()),
                    );
                    drop(_api_guard);
                    tokio::time::sleep(Duration::from_millis(750)).await;
                    continue;
                }
                match resp.json::<PendingPairingsResponse>().await {
                    Ok(parsed) => {
                        last_err = None;
                        // Only auto-approve pairings arriving over the local 127.0.0.1 iroh tunnel.
                        let pending = parsed.pairings.into_iter().find(|p| {
                            p.address
                                .as_deref()
                                .map(is_loopback_addr)
                                .unwrap_or(true)
                        });
                        if let Some(pending) = pending {
                            tracing::info!(
                                pairing_id = %pending.id,
                                address = ?pending.address,
                                peer = %client_name,
                                "Detected pending Moonlight pairing; clearing stale entries and submitting PIN"
                            );
                            // Sunshine 2026.914 appends a duplicate entry in memory when re-pairing
                            // an existing client and then rejects that cert 145ms later with Error 401
                            // ("Client certificate identity is not enabled"). Unpair matching entries
                            // via the live API BEFORE calling POST /api/pin.
                            unpair_existing_by_name(&get_http, &creds, &client_name).await;

                            let body = serde_json::json!({
                                "pairing_id": pending.id,
                                "pin": pin,
                                "name": client_name,
                            });
                            let post_res = post_http
                                .post(&pin_url)
                                .basic_auth(&creds.username, Some(&creds.password))
                                .json(&body)
                                .send()
                                .await;

                            match post_res {
                                Ok(r) if r.status().is_success() => {
                                    let reply_text = r.text().await.unwrap_or_default();
                                    let ok = serde_json::from_str::<serde_json::Value>(&reply_text)
                                        .ok()
                                        .and_then(|v| v.get("status").and_then(|s| s.as_bool()))
                                        .unwrap_or(false);
                                    if ok {
                                        tracing::info!(peer = %client_name, "Auto-approved Sunshine pairing");
                                        return Ok(());
                                    }
                                    tracing::warn!(
                                        peer = %client_name,
                                        reply = %reply_text.trim(),
                                        "Sunshine /api/pin returned status=false; continuing to watch"
                                    );
                                }
                                Ok(r) => {
                                    let st = r.status();
                                    let text = r.text().await.unwrap_or_default();
                                    tracing::warn!(status = %st, body = %text.trim(), "Sunshine /api/pin POST returned error");
                                }
                                Err(err) => {
                                    tracing::warn!(%err, "Sunshine /api/pin POST failed; retrying");
                                }
                            }
                        }
                    }
                    Err(err) => {
                        log_dedup_err(&mut last_err, format!("GET /api/pin JSON parse error: {err}"));
                    }
                }
            }
            Err(err) => {
                log_dedup_err(&mut last_err, format!("GET /api/pin request failed: {err}"));
            }
        }
        drop(_api_guard);
        tokio::time::sleep(Duration::from_millis(600)).await;
    }

    Err(AppError::Internal(
        "Timed out waiting for Moonlight pairing request on Sunshine API".into(),
    ))
}

fn log_dedup_err(last_err: &mut Option<String>, msg: String) {
    if last_err.as_deref() != Some(msg.as_str()) {
        tracing::warn!(detail = %msg, "Sunshine /api/pin watcher error");
        *last_err = Some(msg);
    }
}

/// Removes any already-paired Sunshine entries matching `client_name` via the live
/// `/api/clients/list` + `/api/clients/unpair` API before submitting a new pairing PIN.
async fn unpair_existing_by_name(
    http: &reqwest::Client,
    creds: &SunshineCredentials,
    client_name: &str,
) {
    let list_url = format!("{SUNSHINE_API_URL}/api/clients/list");
    let unpair_url = format!("{SUNSHINE_API_URL}/api/clients/unpair");

    let Ok(resp) = http
        .get(&list_url)
        .basic_auth(&creds.username, Some(&creds.password))
        .send()
        .await
    else {
        return;
    };
    if !resp.status().is_success() {
        return;
    }
    let Ok(json) = resp.json::<serde_json::Value>().await else {
        return;
    };
    let Some(clients) = json.get("named_certs").and_then(|v| v.as_array()) else {
        return;
    };

    let target = client_name.trim().to_ascii_lowercase();
    for entry in clients {
        let name = entry
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let Some(uuid) = entry.get("uuid").and_then(|v| v.as_str()) else {
            continue;
        };
        if name == target && !uuid.is_empty() {
            match http
                .post(&unpair_url)
                .basic_auth(&creds.username, Some(&creds.password))
                .json(&serde_json::json!({ "uuid": uuid }))
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => {
                    tracing::info!(peer = %client_name, uuid = %uuid, "Unpaired stale Sunshine entry before re-pairing");
                }
                Ok(r) => {
                    tracing::warn!(status = %r.status(), uuid = %uuid, "Sunshine /api/clients/unpair returned error");
                }
                Err(err) => {
                    tracing::warn!(%err, uuid = %uuid, "Sunshine /api/clients/unpair request failed");
                }
            }
        }
    }
}

fn load_or_create_creds(runtime_dir: &Path) -> AppResult<SunshineCredentials> {
    let path = runtime_dir.join(SUNSHINE_CREDS_FILE);
    if path.exists() {
        let raw = std::fs::read_to_string(&path)?;
        if let Ok(creds) = serde_json::from_str::<SunshineCredentials>(&raw) {
            return Ok(creds);
        }
    }

    let bytes = SecretKey::generate().to_bytes();
    let creds = SunshineCredentials {
        username: SUNSHINE_API_USER.to_owned(),
        password: HEXLOWER.encode(&bytes[..16]),
    };
    let json = serde_json::to_string_pretty(&creds)?;
    std::fs::write(&path, json)?;
    restrict_creds_permissions(&path);
    Ok(creds)
}

fn is_loopback_addr(raw: &str) -> bool {
    let trimmed = raw.trim().to_ascii_lowercase();
    trimmed == "127.0.0.1"
        || trimmed == "::1"
        || trimmed == "::ffff:127.0.0.1"
        || trimmed == "localhost"
        || trimmed.starts_with("127.")
}

#[cfg(unix)]
fn restrict_creds_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_mode(0o600);
        let _ = std::fs::set_permissions(path, perms);
    }
}

#[cfg(not(unix))]
fn restrict_creds_permissions(_path: &Path) {}

fn audio_sink_config_key(is_linux: bool) -> &'static str {
    if is_linux {
        "audio_sink"
    } else {
        "virtual_sink"
    }
}

fn bool_flag(enabled: bool) -> &'static str {
    if enabled {
        "enabled"
    } else {
        "disabled"
    }
}

#[cfg(test)]
mod tests {
    use super::deduplicate_state_json;

    #[test]
    fn deduplicates_repeated_client_certs_keeping_newest() {
        let raw = r#"{
            "root": {
                "uniqueid": "HOST-UUID",
                "named_devices": [
                    { "name": "Old", "cert": "CERT_A\nLINE2", "uuid": "1", "enabled": "true" },
                    { "name": "FriendB", "cert": "CERT_B", "uuid": "2", "enabled": "true" },
                    { "name": "New", "cert": "CERT_A\r\nLINE2", "uuid": "3", "enabled": "true" }
                ]
            }
        }"#;
        let out = deduplicate_state_json(raw).expect("should deduplicate");
        let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
        let list = parsed.pointer("/root/named_devices").unwrap().as_array().unwrap();
        assert_eq!(parsed.pointer("/root/uniqueid").unwrap(), "HOST-UUID");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["uuid"], "2");
        assert_eq!(list[1]["uuid"], "3");
    }

    #[test]
    fn writes_kms_capture_only_when_requested() {
        use std::path::Path;
        let p = Path::new("/tmp/x");
        let kms = super::render_sunshine_config(
            crate::models::InputPermissions::default(),
            &crate::models::StreamingSettings::default(),
            None,
            Some(12345),
            "auto",
            Some("kms"),
            Some("vaapi"),
            p,
            p,
            p,
            p,
            p,
            p,
        );
        assert!(kms.contains("capture = kms"));
        assert!(kms.contains("encoder = vaapi"));
        assert!(kms.contains("gamepad = auto"));
        assert!(kms.contains("excluded_audio_pid = 12345"));

        let auto = super::render_sunshine_config(
            crate::models::InputPermissions::default(),
            &crate::models::StreamingSettings::default(),
            None,
            None,
            "ds4",
            Some("auto"),
            Some("auto"),
            p,
            p,
            p,
            p,
            p,
            p,
        );
        assert!(!auto.contains("capture ="));
        assert!(!auto.contains("encoder ="));
        assert!(!auto.contains("excluded_audio_pid ="));
        assert!(auto.contains("gamepad = ds4"));
    }

    #[test]
    fn uses_audio_sink_on_linux_and_virtual_sink_elsewhere() {
        assert_eq!(super::audio_sink_config_key(true), "audio_sink");
        assert_eq!(super::audio_sink_config_key(false), "virtual_sink");
    }
}

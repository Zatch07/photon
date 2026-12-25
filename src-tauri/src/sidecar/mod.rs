pub mod deps;
pub mod moonlight;
pub mod sunshine;

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_shell::process::{CommandChild, CommandEvent};
use tauri_plugin_shell::ShellExt;
use tokio::task::AbortHandle;

use crate::audio;
use crate::error::{AppError, AppResult};
use crate::logging::record_process_line;
use crate::models::{InputPermissions, StreamingSettings};

pub const EVENT_SUNSHINE_STATE: &str = "photon://sunshine-state";

const MOONLIGHT_ORG_DIR: &str = "Moonlight Game Streaming Project";
const MOONLIGHT_INI_FILE: &str = "Moonlight.ini";

#[derive(Debug, Clone, PartialEq, Eq)]
struct WarmConfig {
    permissions: InputPermissions,
    bitrate_kbps: u32,
    width: u32,
    height: u32,
    fps: u32,
    excluded_audio_apps: Vec<String>,
}

impl WarmConfig {
    fn from_inputs(
        permissions: InputPermissions,
        streaming: &StreamingSettings,
        excluded_audio_apps: &[String],
    ) -> Self {
        Self {
            permissions,
            bitrate_kbps: streaming.bitrate_kbps,
            width: streaming.resolution.width,
            height: streaming.resolution.height,
            fps: streaming.fps,
            excluded_audio_apps: excluded_audio_apps.to_vec(),
        }
    }
}

enum RunningProcess {
    Sidecar(CommandChild),
    System(std::process::Child),
}

impl RunningProcess {
    fn id(&self) -> u32 {
        match self {
            RunningProcess::Sidecar(c) => c.pid(),
            RunningProcess::System(c) => c.id(),
        }
    }

    fn try_wait(&mut self) -> std::io::Result<Option<std::process::ExitStatus>> {
        match self {
            RunningProcess::Sidecar(_) => Ok(None),
            RunningProcess::System(c) => c.try_wait(),
        }
    }

    fn kill(self) -> std::io::Result<()> {
        match self {
            RunningProcess::Sidecar(c) => c.kill().map_err(std::io::Error::other),
            RunningProcess::System(mut c) => c.kill(),
        }
    }
}

/// Manages live `sunshine` and `moonlight` processes (either bundled sidecars or
/// system-installed binaries) and guarantees clean teardown on exit.
#[derive(Default)]
pub struct SidecarManager {
    sunshine_child: Mutex<Option<RunningProcess>>,
    moonlight_child: Mutex<Option<RunningProcess>>,
    pairing_tasks: Mutex<HashMap<String, AbortHandle>>,
    pairing_api_lock: Arc<tokio::sync::Mutex<()>>,
    warm_config: Mutex<Option<WarmConfig>>,
    sunshine_lock: tokio::sync::Mutex<()>,
}

impl std::fmt::Debug for SidecarManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SidecarManager")
            .field("sunshine_running", &self.is_sunshine_running())
            .field("moonlight_running", &self.is_moonlight_running())
            .finish_non_exhaustive()
    }
}

impl SidecarManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_sunshine_running(&self) -> bool {
        self.sunshine_child
            .lock()
            .map(|c| c.is_some())
            .unwrap_or(false)
    }

    pub fn is_moonlight_running(&self) -> bool {
        self.moonlight_child
            .lock()
            .map(|c| c.is_some())
            .unwrap_or(false)
    }

    /// Pre-warms Sunshine in the background when entering Host mode (default permissions all ON)
    /// so incoming friend sessions connect almost instantaneously. Does NOT mute Windows apps
    /// while idle — muting only applies once a session is actually accepted.
    pub async fn prewarm_sunshine_host(
        &self,
        app: &AppHandle,
        streaming: &StreamingSettings,
        excluded_audio_apps: &[String],
    ) {
        let default_perms = InputPermissions {
            gamepad: true,
            mouse: true,
            keyboard: true,
        };
        let target_cfg = WarmConfig::from_inputs(default_perms, streaming, excluded_audio_apps);

        let _guard = self.sunshine_lock.lock().await;
        if self.is_warm_sunshine_reusable(&target_cfg) {
            let _ = app.emit(EVENT_SUNSHINE_STATE, "warm");
            return;
        }
        if crate::net::tunnel::is_local_port_in_use(47989).await {
            tracing::debug!("Skipping Sunshine pre-warm because port 47989 is already in use");
            let _ = app.emit(EVENT_SUNSHINE_STATE, "idle");
            return;
        }

        let _ = app.emit(EVENT_SUNSHINE_STATE, "warming");
        #[cfg(target_os = "linux")]
        let virtual_sink = if !excluded_audio_apps.is_empty() {
            Some(crate::audio::PHOTON_VIRTUAL_SINK.to_owned())
        } else {
            None
        };
        #[cfg(not(target_os = "linux"))]
        let virtual_sink: Option<String> = None;
        match self
            .spawn_sunshine_locked(app, default_perms, streaming, virtual_sink.as_deref())
            .await
        {
            Ok(()) => {
                if let Ok(mut wc) = self.warm_config.lock() {
                    *wc = Some(target_cfg);
                }
                tracing::info!("Pre-warmed Sunshine host and ready on 127.0.0.1:47989");
                let _ = app.emit(EVENT_SUNSHINE_STATE, "warm");
            }
            Err(err) => {
                tracing::debug!(%err, "Sunshine pre-warm skipped/failed");
                let _ = app.emit(EVENT_SUNSHINE_STATE, "idle");
            }
        }
    }

    fn is_warm_sunshine_reusable(&self, target: &WarmConfig) -> bool {
        let matches = self
            .warm_config
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .is_some_and(|c| c == *target);
        if !matches {
            return false;
        }
        if let Ok(mut guard) = self.sunshine_child.lock() {
            if let Some(proc) = guard.as_mut() {
                return matches!(proc.try_wait(), Ok(None));
            }
        }
        false
    }

    async fn spawn_sunshine_locked(
        &self,
        app: &AppHandle,
        permissions: InputPermissions,
        streaming: &StreamingSettings,
        virtual_sink: Option<&str>,
    ) -> AppResult<()> {
        let runtime_dir = app
            .path()
            .app_data_dir()
            .map_err(|e| AppError::Internal(format!("Failed to resolve app data dir: {e}")))?
            .join("sunshine");

        let (conf_path, creds) =
            sunshine::prepare_sunshine_files(&runtime_dir, permissions, streaming, virtual_sink)?;

        let conf_arg = conf_path.to_string_lossy().to_string();
        let proc = if let Some(system_bin) = deps::find_sunshine() {
            let bin_dir = system_bin
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(PathBuf::from);
            tracing::info!(bin = %system_bin.display(), cwd = ?bin_dir, conf = %conf_arg, "Spawning system Sunshine");
            seed_system_sunshine_creds(&system_bin, &conf_arg, &creds);
            let mut cmd = std::process::Command::new(&system_bin);
            // Sunshine loads relative assets (e.g. DirectX shaders) from its install directory.
            if let Some(dir) = bin_dir {
                cmd.current_dir(dir);
            }
            let mut child = cmd
                .arg(&conf_arg)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| AppError::Internal(format!("Failed to start Sunshine: {e}")))?;
            pipe_std_child_logs(&mut child, "sunshine");
            RunningProcess::System(child)
        } else if has_real_bundled_sidecar("sunshine") {
            let _ = sunshine::ensure_sunshine_creds(app, &conf_path, &creds).await;
            let (rx, child) = app
                .shell()
                .sidecar("sunshine")
                .map_err(|e| AppError::Internal(format!("Sunshine sidecar unavailable: {e}")))?
                .arg(&conf_arg)
                .spawn()
                .map_err(|e| AppError::Internal(format!("Failed to spawn Sunshine sidecar: {e}")))?;
            pipe_sidecar_logs(rx, "sunshine");
            RunningProcess::Sidecar(child)
        } else {
            return Err(AppError::NotFound(
                "Sunshine is not installed. Use Settings → Streaming Engines to install it.".into(),
            ));
        };

        let pid = proc.id();
        if let Ok(mut guard) = self.sunshine_child.lock() {
            *guard = Some(proc);
        }
        let started_at = Instant::now();
        tracing::info!(pid, "Started Sunshine bound to 127.0.0.1; waiting for port 47989");

        if let Err(err) = self.wait_for_sunshine_ready(Duration::from_secs(60)).await {
            tracing::error!(%err, elapsed_s = started_at.elapsed().as_secs(), "Sunshine did not become ready");
            self.stop_sunshine();
            return Err(err);
        }
        tracing::info!(
            elapsed_s = started_at.elapsed().as_secs(),
            "Sunshine is ready and accepting connections on 127.0.0.1:47989"
        );
        Ok(())
    }

    /// Configures & spawns Sunshine (reusing pre-warmed instance immediately when config matches,
    /// or unconditionally when `keep_alive_if_running` is true so existing friends are never kicked),
    /// applies per-app audio muting/exclusion, and starts a serialized auto-pairing watcher.
    pub async fn start_sunshine_host(
        &self,
        app: &AppHandle,
        permissions: InputPermissions,
        streaming: &StreamingSettings,
        excluded_audio_apps: &[String],
        peer_username: String,
        keep_alive_if_running: bool,
    ) -> AppResult<String> {
        let requested_cfg =
            WarmConfig::from_inputs(permissions, streaming, excluded_audio_apps);

        // Serialize Sunshine restarts so concurrent requests never kill each other mid-boot.
        let _guard = self.sunshine_lock.lock().await;

        let runtime_dir = app
            .path()
            .app_data_dir()
            .map_err(|e| AppError::Internal(format!("Failed to resolve app data dir: {e}")))?
            .join("sunshine");

        let is_alive = {
            if let Ok(mut guard) = self.sunshine_child.lock() {
                guard
                    .as_mut()
                    .is_some_and(|p| matches!(p.try_wait(), Ok(None)))
            } else {
                false
            }
        };
        let port_ready = crate::net::tunnel::is_local_port_in_use(47989).await;
        let reused = (keep_alive_if_running && is_alive && port_ready)
            || (self.is_warm_sunshine_reusable(&requested_cfg) && port_ready);

        let creds = if reused {
            tracing::info!(
                keep_alive = keep_alive_if_running,
                "Reusing running Sunshine instance (no restart)"
            );
            // Apply per-app audio muting only when transitioning from idle warm -> active.
            if !keep_alive_if_running {
                let _ = audio::apply_capture_exclusions(excluded_audio_apps);
            }
            let (_, creds) = sunshine::prepare_sunshine_files(
                &runtime_dir,
                permissions,
                streaming,
                None,
            )?;
            creds
        } else {
            self.stop_sunshine();
            // Fail immediately if a standalone Sunshine instance already owns port 47989.
            if crate::net::tunnel::is_local_port_in_use(47989).await {
                let hint = if crate::net::tunnel::is_sunshine_service_running() {
                    "Stop standalone SunshineService first (Admin PowerShell: Stop-Service SunshineService -Force; Set-Service SunshineService -StartupType Manual)."
                } else if cfg!(windows) {
                    "Close the other running Sunshine instance before hosting with Photon."
                } else {
                    "Stop the other running Sunshine instance (e.g. systemctl --user stop sunshine) before hosting with Photon."
                };
                return Err(AppError::Conflict(format!(
                    "Port 47989 is already in use on this PC. {hint}"
                )));
            }
            let virtual_sink = audio::apply_capture_exclusions(excluded_audio_apps);
            let _ = app.emit(EVENT_SUNSHINE_STATE, "warming");
            self.spawn_sunshine_locked(app, permissions, streaming, virtual_sink.as_deref())
                .await?;
            if let Ok(mut wc) = self.warm_config.lock() {
                *wc = Some(requested_cfg);
            }
            let _ = app.emit(EVENT_SUNSHINE_STATE, "warm");
            let (_, creds) = sunshine::prepare_sunshine_files(
                &runtime_dir,
                permissions,
                streaming,
                virtual_sink.as_deref(),
            )?;
            creds
        };

        let watcher_key = peer_username.trim().to_ascii_lowercase();
        if let Ok(mut tasks) = self.pairing_tasks.lock() {
            if let Some(prev) = tasks.remove(&watcher_key) {
                prev.abort();
            }
        }

        let pin = sunshine::generate_pairing_pin();
        let pin_for_task = pin.clone();
        let api_lock = Arc::clone(&self.pairing_api_lock);
        let join = tokio::spawn(async move {
            if let Err(err) = sunshine::auto_approve_pairing(
                creds,
                pin_for_task,
                peer_username,
                Duration::from_secs(90),
                api_lock,
            )
            .await
            {
                tracing::warn!(%err, "Sunshine auto-pairing did not complete");
            }
        });

        if let Ok(mut tasks) = self.pairing_tasks.lock() {
            tasks.insert(watcher_key, join.abort_handle());
        }

        Ok(pin)
    }

    /// Streams directly when the friend's isolated `portable.dat` profile is already paired
    /// (with automatic self-healing re-pair fallback if the Host cert changed), or pairs first.
    pub async fn start_moonlight_client(
        &self,
        app: &AppHandle,
        peer_endpoint_id: &str,
        streaming: &StreamingSettings,
        pairing_pin: Option<&str>,
    ) -> AppResult<()> {
        self.stop_moonlight();

        let profile_dir = prepare_moonlight_profile(app, peer_endpoint_id)?;
        let stream_args = moonlight::stream_args(moonlight::DEFAULT_APP_NAME, streaming);

        let proc = if let Some(system_bin) = deps::find_moonlight() {
            tracing::info!(
                bin = %system_bin.display(),
                profile = %profile_dir.display(),
                "Spawning system Moonlight in isolated profile"
            );

            let already_paired = profile_has_paired_cert(&profile_dir);
            if already_paired {
                tracing::info!("Friend profile is already paired; skipping moonlight pair for fast connect");
                let child = launch_stream_with_repair_fallback(
                    &system_bin,
                    &profile_dir,
                    &stream_args,
                    pairing_pin,
                )
                .await?;
                RunningProcess::System(child)
            } else {
                if let Some(pin) = pairing_pin.filter(|p| !p.trim().is_empty()) {
                    clear_moonlight_hosts(&profile_dir);
                    run_moonlight_pair_with_retries(&system_bin, &profile_dir, pin.trim()).await?;
                }
                tracing::info!(args = ?stream_args, "Running moonlight stream");
                let mut child = std::process::Command::new(&system_bin)
                    .current_dir(&profile_dir)
                    .args(&stream_args)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .map_err(|e| AppError::Internal(format!("Failed to start Moonlight: {e}")))?;
                pipe_std_child_logs(&mut child, "moonlight");
                RunningProcess::System(child)
            }
        } else if has_real_bundled_sidecar("moonlight") {
            if !profile_has_paired_cert(&profile_dir) {
                if let Some(pin) = pairing_pin.filter(|p| !p.trim().is_empty()) {
                    clear_moonlight_hosts(&profile_dir);
                    let pair_args = moonlight::pair_args(pin.trim());
                    let _ = app
                        .shell()
                        .sidecar("moonlight")
                        .map_err(|e| AppError::Internal(format!("Moonlight sidecar unavailable: {e}")))?
                        .current_dir(&profile_dir)
                        .args(pair_args)
                        .output()
                        .await;
                }
            }
            let (rx, child) = app
                .shell()
                .sidecar("moonlight")
                .map_err(|e| AppError::Internal(format!("Moonlight sidecar unavailable: {e}")))?
                .current_dir(&profile_dir)
                .args(stream_args)
                .spawn()
                .map_err(|e| AppError::Internal(format!("Failed to spawn Moonlight sidecar: {e}")))?;
            pipe_sidecar_logs(rx, "moonlight");
            RunningProcess::Sidecar(child)
        } else {
            return Err(AppError::NotFound(
                "Moonlight is not installed. Use Settings → Streaming Engines to install it.".into(),
            ));
        };

        let pid = proc.id();
        if let Ok(mut guard) = self.moonlight_child.lock() {
            *guard = Some(proc);
        }
        tracing::info!(pid, "Started Moonlight targeting 127.0.0.1");
        Ok(())
    }

    pub fn stop_sunshine(&self) {
        if let Ok(mut tasks) = self.pairing_tasks.lock() {
            for (_, handle) in tasks.drain() {
                handle.abort();
            }
        }
        if let Ok(mut guard) = self.sunshine_child.lock() {
            if let Some(child) = guard.take() {
                let pid = child.id();
                if let Err(err) = child.kill() {
                    tracing::warn!(pid, %err, "Failed to kill Sunshine");
                } else {
                    tracing::info!(pid, "Stopped Sunshine");
                }
            }
        }
        if let Ok(mut wc) = self.warm_config.lock() {
            *wc = None;
        }
        // Always restore any Windows app audio sessions / PipeWire graph Photon modified for this Host session.
        audio::restore_capture_exclusions();
    }

    pub fn stop_moonlight(&self) {
        if let Ok(mut guard) = self.moonlight_child.lock() {
            if let Some(child) = guard.take() {
                let pid = child.id();
                if let Err(err) = child.kill() {
                    tracing::warn!(pid, %err, "Failed to kill Moonlight");
                } else {
                    tracing::info!(pid, "Stopped Moonlight");
                }
            }
        }
    }

    /// Terminates both managed streaming child processes cleanly.
    pub fn stop_all(&self) {
        self.stop_sunshine();
        self.stop_moonlight();
    }
    async fn wait_for_sunshine_ready(&self, timeout: Duration) -> AppResult<()> {
        let deadline = tokio::time::Instant::now() + timeout;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], 47989));
        while tokio::time::Instant::now() < deadline {
            if tokio::net::TcpStream::connect(addr).await.is_ok() {
                return Ok(());
            }
            // Fail immediately if Sunshine exited/crashed instead of waiting the full timeout.
            if let Ok(mut guard) = self.sunshine_child.lock() {
                if let Some(proc) = guard.as_mut() {
                    if let Ok(Some(status)) = proc.try_wait() {
                        *guard = None;
                        return Err(AppError::Internal(format!(
                            "Sunshine exited early before opening port 47989 (status: {status}). Check the Logs tab."
                        )));
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        Err(AppError::Internal(
            "Sunshine did not open 127.0.0.1:47989 within 60s. Check the Logs tab.".into(),
        ))
    }
}

/// Creates `<app_data_dir>/moonlight/<sanitized_peer_id>/portable.dat` so Moonlight-qt
/// runs in isolated portable mode (`moonlight-qt/app/main.cpp:479`) without colliding with
/// the user's personal Moonlight hosts or other friends tunneled over `127.0.0.1`.
fn prepare_moonlight_profile(app: &AppHandle, peer_endpoint_id: &str) -> AppResult<PathBuf> {
    let safe_id: String = peer_endpoint_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect();
    let dir_name = if safe_id.is_empty() { "default" } else { &safe_id };
    let profile_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| AppError::Internal(format!("Failed to resolve app data dir: {e}")))?
        .join("moonlight")
        .join(dir_name);

    std::fs::create_dir_all(&profile_dir)?;
    let portable_marker = profile_dir.join("portable.dat");
    if !portable_marker.exists() {
        std::fs::write(&portable_marker, b"")?;
    }
    Ok(profile_dir)
}

fn moonlight_ini_path(profile_dir: &Path) -> PathBuf {
    profile_dir.join(MOONLIGHT_ORG_DIR).join(MOONLIGHT_INI_FILE)
}

/// Strips only `[hosts]` and `[hostsbackup]` sections from the isolated `Moonlight.ini`,
/// preserving `[General]` (`uniqueid`, `certificate`, `key`, preferences).
fn clear_moonlight_hosts(profile_dir: &Path) {
    let ini_path = moonlight_ini_path(profile_dir);
    let Ok(raw) = std::fs::read_to_string(&ini_path) else {
        return;
    };
    let cleaned = strip_ini_hosts_sections(&raw);
    if cleaned != raw {
        let _ = std::fs::write(&ini_path, cleaned);
    }
}

fn strip_ini_hosts_sections(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut skip = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            let section = trimmed[1..trimmed.len() - 1].trim().to_ascii_lowercase();
            skip = section == "hosts" || section == "hostsbackup";
        }
        if !skip {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Returns `true` once `Moonlight.ini` in the portable profile contains a real paired
/// server certificate (ignoring empty `BEGIN/END CERTIFICATE` placeholders).
fn profile_has_paired_cert(profile_dir: &Path) -> bool {
    let Ok(content) = std::fs::read_to_string(moonlight_ini_path(profile_dir)) else {
        return false;
    };
    for line in content.lines() {
        let lower = line.to_ascii_lowercase();
        if !lower.contains("srvcert") {
            continue;
        }
        if let (Some(start), Some(end)) = (
            line.find("-----BEGIN CERTIFICATE-----"),
            line.find("-----END CERTIFICATE-----"),
        ) {
            if end > start && (end - start) > 120 {
                return true;
            }
        }
    }
    false
}

fn is_pair_error_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    // Ignore benign mDNS/LAN background serverinfo probes (e.g. unreachable 192.168.x.x / IPv6).
    // Treating those as pairing failures killed successful pairings mid-handshake (causing 401/409).
    if lower.contains("serverinfo") || lower.contains("aborting timed out request") {
        return false;
    }
    lower.contains("\"pair\" request failed")
        || lower.contains("request failed: 409")
        || lower.contains("a pairing session with this uniqueid already exists")
        || lower.contains("certificate verification failed")
        || lower.contains("failed to connect")
        || lower.contains("pairing failed")
        || lower.contains("incorrect pin")
        || lower.contains("found unexpected pc")
        || lower.contains("not been paired")
        || (lower.contains("pair state:") && lower.contains("failed"))
}

fn is_stream_needs_repair_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    if lower.contains("serverinfo") {
        return false;
    }
    lower.contains("not been paired")
        || lower.contains("found unexpected pc")
        || lower.contains("certificate verification failed")
        || lower.contains("not authorized")
}

/// Launches `moonlight stream` directly for an already-paired friend profile and monitors
/// the first few seconds for stale-cert/unpaired messages; automatically re-pairs if needed.
async fn launch_stream_with_repair_fallback(
    moonlight_bin: &Path,
    profile_dir: &Path,
    stream_args: &[String],
    pairing_pin: Option<&str>,
) -> AppResult<std::process::Child> {
    let needs_repair = Arc::new(AtomicBool::new(false));
    tracing::info!(args = ?stream_args, "Running moonlight stream (fast path)");
    let mut child = std::process::Command::new(moonlight_bin)
        .current_dir(profile_dir)
        .args(stream_args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| AppError::Internal(format!("Failed to start Moonlight: {e}")))?;

    pipe_stream_watch_logs(&mut child, Arc::clone(&needs_repair));

    // Watch the opening handshake briefly so stale certs self-heal automatically.
    let watch_deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < watch_deadline {
        if needs_repair.load(Ordering::Relaxed) {
            break;
        }
        if matches!(child.try_wait(), Ok(Some(_))) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    if needs_repair.load(Ordering::Relaxed) {
        let Some(pin) = pairing_pin.filter(|p| !p.trim().is_empty()) else {
            return Ok(child);
        };
        tracing::warn!("Cached Moonlight pairing rejected by Host; auto re-pairing now");
        let _ = child.kill();
        let _ = child.wait();
        clear_moonlight_hosts(profile_dir);
        run_moonlight_pair_with_retries(moonlight_bin, profile_dir, pin.trim()).await?;

        let mut retry_child = std::process::Command::new(moonlight_bin)
            .current_dir(profile_dir)
            .args(stream_args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| AppError::Internal(format!("Failed to start Moonlight: {e}")))?;
        pipe_std_child_logs(&mut retry_child, "moonlight");
        return Ok(retry_child);
    }

    Ok(child)
}

fn pipe_stream_watch_logs(child: &mut std::process::Child, needs_repair: Arc<AtomicBool>) {
    if let Some(stdout) = child.stdout.take() {
        let flag = Arc::clone(&needs_repair);
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                record_process_line("moonlight", "INFO", &line);
                if is_stream_needs_repair_line(&line) {
                    flag.store(true, Ordering::Relaxed);
                }
            }
        });
    }
    if let Some(stderr) = child.stderr.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                record_process_line("moonlight", "WARN", &line);
                if is_stream_needs_repair_line(&line) {
                    needs_repair.store(true, Ordering::Relaxed);
                }
            }
        });
    }
}

/// Runs `moonlight pair 127.0.0.1 --pin <pin>` in the isolated profile, watches
/// `Moonlight.ini` for the paired server cert (closing the blocking OK dialog
/// automatically), and parses stdout/stderr instead of trusting exit code `0`.
async fn run_moonlight_pair_with_retries(
    moonlight_bin: &Path,
    profile_dir: &Path,
    pin: &str,
) -> AppResult<()> {
    let pair_args = moonlight::pair_args(pin);

    for attempt in 1..=3u8 {
        tracing::info!(attempt, args = ?pair_args, "Running moonlight pair");
        let saw_error = Arc::new(AtomicBool::new(false));
        let last_error = Arc::new(Mutex::new(Option::<String>::None));

        let mut child = std::process::Command::new(moonlight_bin)
            .current_dir(profile_dir)
            .args(&pair_args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| AppError::Internal(format!("Failed to execute moonlight pair: {e}")))?;

        pipe_pair_logs(&mut child, Arc::clone(&saw_error), Arc::clone(&last_error));

        let deadline = Instant::now() + Duration::from_secs(50);
        let mut paired = false;
        let mut exited = false;

        while Instant::now() < deadline {
            if profile_has_paired_cert(profile_dir) {
                // Let Qt finish flushing Moonlight.ini and Sunshine finish saving sunshine_state.json,
                // then close the blocking "Pairing completed successfully" OK dialog.
                tokio::time::sleep(Duration::from_millis(1200)).await;
                let _ = child.kill();
                let _ = child.wait();
                paired = true;
                break;
            }
            if saw_error.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(300)).await;
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
            match child.try_wait() {
                Ok(Some(status)) => {
                    tracing::info!(attempt, ?status, "moonlight pair exited");
                    exited = true;
                    break;
                }
                Ok(None) => {}
                Err(_) => break,
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }

        if !paired && !exited {
            let _ = child.kill();
            let _ = child.wait();
        }

        if paired || profile_has_paired_cert(profile_dir) {
            tracing::info!(attempt, "Moonlight paired cleanly with Host (isolated profile)");
            return Ok(());
        }

        let err_detail = last_error
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or_else(|| "Timed out waiting for Host pairing approval".into());
        tracing::warn!(attempt, detail = %err_detail, "moonlight pair attempt did not succeed");

        if attempt < 3 {
            tokio::time::sleep(Duration::from_millis(1800)).await;
        } else {
            return Err(AppError::Internal(format!(
                "Pairing with host failed: {err_detail}"
            )));
        }
    }

    Err(AppError::Internal("Pairing with host failed.".into()))
}

fn pipe_pair_logs(
    child: &mut std::process::Child,
    saw_error: Arc<AtomicBool>,
    last_error: Arc<Mutex<Option<String>>>,
) {
    if let Some(stdout) = child.stdout.take() {
        let err_flag = Arc::clone(&saw_error);
        let err_msg = Arc::clone(&last_error);
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                record_process_line("moonlight", "INFO", &line);
                if is_pair_error_line(&line) {
                    err_flag.store(true, Ordering::Relaxed);
                    if let Ok(mut g) = err_msg.lock() {
                        *g = Some(line.trim().to_owned());
                    }
                }
            }
        });
    }
    if let Some(stderr) = child.stderr.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                record_process_line("moonlight", "WARN", &line);
                if is_pair_error_line(&line) {
                    saw_error.store(true, Ordering::Relaxed);
                    if let Ok(mut g) = last_error.lock() {
                        *g = Some(line.trim().to_owned());
                    }
                }
            }
        });
    }
}

fn has_real_bundled_sidecar(base_name: &str) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(dir) = exe.parent() else {
        return false;
    };
    let filename = if cfg!(windows) {
        format!("{base_name}.exe")
    } else {
        base_name.to_owned()
    };
    let candidate: PathBuf = dir.join(filename);
    std::fs::metadata(candidate)
        .map(|m| m.is_file() && m.len() >= deps::MIN_REAL_BINARY_BYTES)
        .unwrap_or(false)
}

fn seed_system_sunshine_creds(
    bin: &PathBuf,
    conf_arg: &str,
    creds: &sunshine::SunshineCredentials,
) {
    let mut cmd = std::process::Command::new(bin);
    if let Some(dir) = bin.parent().filter(|p| !p.as_os_str().is_empty()) {
        cmd.current_dir(dir);
    }
    match cmd
        .args([conf_arg, "--creds", &creds.username, &creds.password])
        .output()
    {
        Ok(out) if out.status.success() => {
            tracing::info!("Seeded Sunshine credentials with config path");
            return;
        }
        Ok(out) => {
            tracing::debug!(
                code = ?out.status.code(),
                stderr = %String::from_utf8_lossy(&out.stderr).trim(),
                "sunshine <conf> --creds failed; trying fallback subcommand"
            );
        }
        Err(err) => {
            tracing::warn!(%err, "Failed invoking sunshine --creds");
        }
    }

    let mut fallback_cmd = std::process::Command::new(bin);
    if let Some(dir) = bin.parent().filter(|p| !p.as_os_str().is_empty()) {
        fallback_cmd.current_dir(dir);
    }
    match fallback_cmd
        .args(["creds", &creds.username, &creds.password])
        .output()
    {
        Ok(out) => {
            tracing::info!(code = ?out.status.code(), "Fallback sunshine creds finished");
            let stderr = String::from_utf8_lossy(&out.stderr);
            if !stderr.trim().is_empty() {
                record_process_line("sunshine", "WARN", stderr.trim());
            }
        }
        Err(err) => tracing::warn!(%err, "Failed invoking sunshine creds fallback"),
    }
}

fn pipe_std_child_logs(child: &mut std::process::Child, source: &'static str) {
    if let Some(stdout) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                record_process_line(source, "INFO", &line);
            }
        });
    }
    if let Some(stderr) = child.stderr.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                record_process_line(source, "WARN", &line);
            }
        });
    }
}

fn pipe_sidecar_logs(
    mut rx: tokio::sync::mpsc::Receiver<CommandEvent>,
    source: &'static str,
) {
    tokio::spawn(async move {
        while let Some(event) = rx.recv().await {
            match event {
                CommandEvent::Stdout(bytes) => {
                    record_process_line(source, "INFO", &String::from_utf8_lossy(&bytes));
                }
                CommandEvent::Stderr(bytes) => {
                    record_process_line(source, "WARN", &String::from_utf8_lossy(&bytes));
                }
                CommandEvent::Error(err) => {
                    record_process_line(source, "ERROR", &err);
                }
                CommandEvent::Terminated(payload) => {
                    record_process_line(
                        source,
                        "INFO",
                        &format!("Process exited (code: {:?})", payload.code),
                    );
                }
                _ => {}
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::is_pair_error_line;

    #[test]
    fn ignores_benign_serverinfo_timeouts_during_pairing() {
        assert!(!is_pair_error_line(
            r#"00:00:07 - Qt Warning: "serverinfo" request failed with error: QNetworkReply::OperationCanceledError"#
        ));
        assert!(!is_pair_error_line(
            r#"00:00:07 - Qt Warning: Aborting timed out request for "http://192.168.29.59:47989/serverinfo?uniqueid=0123456789ABCDEF""#
        ));
        assert!(is_pair_error_line(
            r#"00:00:00 - Qt Warning: Request failed: 409 "A pairing session with this uniqueid already exists""#
        ));
        assert!(is_pair_error_line(
            r#"00:00:45 - Qt Warning: "pair" request failed with error: QNetworkReply::OperationCanceledError"#
        ));
        assert!(is_pair_error_line(
            "GeForce Experience returned error: The client is not authorized. Certificate verification failed. (Error 401)"
        ));
    }
}

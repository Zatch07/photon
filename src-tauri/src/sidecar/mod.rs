pub mod deps;
pub mod moonlight;
pub mod sunshine;

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_plugin_shell::process::{CommandChild, CommandEvent};
use tauri_plugin_shell::ShellExt;
use tokio::task::AbortHandle;

use crate::audio;
use crate::error::{AppError, AppResult};
use crate::logging::record_process_line;
use crate::models::{InputPermissions, StreamingSettings};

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
    pairing_task: Mutex<Option<AbortHandle>>,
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

    /// Configures & spawns Sunshine (prefers system install if bundled sidecar is a stub),
    /// applies PipeWire audio exclusions, and starts the auto-pairing watcher.
    pub async fn start_sunshine_host(
        &self,
        app: &AppHandle,
        permissions: InputPermissions,
        streaming: &StreamingSettings,
        excluded_audio_apps: &[String],
        peer_username: String,
    ) -> AppResult<String> {
        self.stop_sunshine();

        let runtime_dir = app
            .path()
            .app_data_dir()
            .map_err(|e| AppError::Internal(format!("Failed to resolve app data dir: {e}")))?
            .join("sunshine");

        let virtual_sink = audio::apply_capture_exclusions(excluded_audio_apps);
        let (conf_path, creds) = sunshine::prepare_sunshine_files(
            &runtime_dir,
            permissions,
            streaming,
            virtual_sink.as_deref(),
        )?;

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
        tracing::info!(pid, "Started Sunshine bound to 127.0.0.1; waiting for port 47989");

        // Block reply until Sunshine actually accepts connections on 127.0.0.1:47989
        // so the Client's moonlight pair never races a 25-30s NVENC cold boot.
        if let Err(err) = wait_for_sunshine_ready(Duration::from_secs(45)).await {
            tracing::warn!(%err, "Sunshine readiness check timed out");
        } else {
            tracing::info!("Sunshine is ready and accepting connections on 127.0.0.1:47989");
        }

        let pin = sunshine::generate_pairing_pin();
        let pin_for_task = pin.clone();
        let join = tokio::spawn(async move {
            if let Err(err) = sunshine::auto_approve_pairing(
                creds,
                pin_for_task,
                peer_username,
                Duration::from_secs(45),
            )
            .await
            {
                tracing::warn!(%err, "Sunshine auto-pairing did not complete");
            }
        });

        if let Ok(mut task_guard) = self.pairing_task.lock() {
            *task_guard = Some(join.abort_handle());
        }

        Ok(pin)
    }

    /// Pairs (when a one-time PIN is provided) and launches Moonlight targeting `127.0.0.1`.
    pub async fn start_moonlight_client(
        &self,
        app: &AppHandle,
        streaming: &StreamingSettings,
        pairing_pin: Option<&str>,
    ) -> AppResult<()> {
        self.stop_moonlight();

        let stream_args = moonlight::stream_args(moonlight::DEFAULT_APP_NAME, streaming);

        let proc = if let Some(system_bin) = deps::find_moonlight() {
            tracing::info!(bin = %system_bin.display(), "Spawning system Moonlight");
            if let Some(pin) = pairing_pin.filter(|p| !p.trim().is_empty()) {
                let pair_args = moonlight::pair_args(pin.trim());
                // Retry pairing up to 3 times so cold-starting Sunshine has time to bind :47984/:47990.
                for attempt in 1..=3u8 {
                    tracing::info!(attempt, args = ?pair_args, "Running moonlight pair");
                    match tokio::process::Command::new(&system_bin)
                        .args(&pair_args)
                        .output()
                        .await
                    {
                        Ok(out) => {
                            let stdout = String::from_utf8_lossy(&out.stdout);
                            let stderr = String::from_utf8_lossy(&out.stderr);
                            if !stdout.trim().is_empty() {
                                record_process_line("moonlight", "INFO", stdout.trim());
                            }
                            if !stderr.trim().is_empty() {
                                record_process_line(
                                    "moonlight",
                                    if out.status.success() { "INFO" } else { "WARN" },
                                    stderr.trim(),
                                );
                            }
                            tracing::info!(attempt, code = ?out.status.code(), "moonlight pair exited");
                            if out.status.success() {
                                break;
                            }
                        }
                        Err(err) => {
                            tracing::warn!(attempt, %err, "moonlight pair failed to execute");
                        }
                    }
                    if attempt < 3 {
                        tokio::time::sleep(Duration::from_millis(1800)).await;
                    }
                }
            }
            tracing::info!(args = ?stream_args, "Running moonlight stream");
            let mut child = std::process::Command::new(&system_bin)
                .args(&stream_args)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| AppError::Internal(format!("Failed to start Moonlight: {e}")))?;
            pipe_std_child_logs(&mut child, "moonlight");
            RunningProcess::System(child)
        } else if has_real_bundled_sidecar("moonlight") {
            if let Some(pin) = pairing_pin.filter(|p| !p.trim().is_empty()) {
                let pair_args = moonlight::pair_args(pin.trim());
                let _ = app
                    .shell()
                    .sidecar("moonlight")
                    .map_err(|e| AppError::Internal(format!("Moonlight sidecar unavailable: {e}")))?
                    .args(pair_args)
                    .output()
                    .await;
            }
            let (rx, child) = app
                .shell()
                .sidecar("moonlight")
                .map_err(|e| AppError::Internal(format!("Moonlight sidecar unavailable: {e}")))?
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
        if let Ok(mut task) = self.pairing_task.lock() {
            if let Some(handle) = task.take() {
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
}

async fn wait_for_sunshine_ready(timeout: Duration) -> AppResult<()> {
    let deadline = tokio::time::Instant::now() + timeout;
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], 47989));
    while tokio::time::Instant::now() < deadline {
        if tokio::net::TcpStream::connect(addr).await.is_ok() {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    Err(AppError::Internal(
        "Sunshine did not open 127.0.0.1:47989 within timeout".into(),
    ))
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

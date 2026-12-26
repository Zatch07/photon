//! Low-latency `/stream-app/tunnel/1` forwarder between Sunshine (`127.0.0.1`)
//! and Moonlight (`127.0.0.1`) over iroh QUIC.
//!
//! - **TCP ports (`47984`, `47989`, `48010`)** are forwarded over bidirectional QUIC streams
//!   prefixed with a 2-byte big-endian destination port header.
//! - **UDP ports (`47998`–`48000`, `48002`, `48010`)** are forwarded over unreliable QUIC
//!   datagrams (`[port_be_u16][payload...]`) to eliminate TCP head-of-line blocking lag.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use chrono::Utc;
use iroh::{
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
    Endpoint, EndpointId,
};
use tauri::{AppHandle, Emitter};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::RwLock;
use tokio::task::AbortHandle;

use crate::error::{AppError, AppResult};
use crate::models::{ChatMessagePayload, ConnectionTelemetry, InputActivityPayload};
use crate::net::TUNNEL_ALPN;
use crate::state::{emit_sessions_state, sessions_snapshot, ActiveSession};
use crate::storage::Storage;

pub const EVENT_SESSION_STATE: &str = "photon://session-state";
pub const EVENT_SESSIONS_STATE: &str = "photon://sessions-state";
pub const EVENT_REMOTE_INPUT: &str = "photon://remote-input";
pub const EVENT_TELEMETRY: &str = "photon://telemetry";
pub const EVENT_CHAT_MESSAGE: &str = "photon://chat-message";

/// Reserved QUIC datagram port tag used for boolean-only Client -> Host input activity.
/// Disjoint from all Sunshine UDP ports; never forwarded to localhost sockets.
pub const INPUT_ACTIVITY_PORT: u16 = 0xFFFF;

/// Reserved QUIC datagram port tag used for encrypted quick chat / clipboard share.
/// Disjoint from all Sunshine UDP ports; never forwarded to localhost sockets.
pub const CHAT_MESSAGE_PORT: u16 = 0xFFFE;

/// Keeps quick chat frames safely below QUIC path MTU datagram limits.
pub const MAX_CHAT_TEXT_BYTES: usize = 512;

const INPUT_FLAG_MOUSE: u8 = 1 << 0;
const INPUT_FLAG_KEYBOARD: u8 = 1 << 1;
const INPUT_FLAG_GAMEPAD: u8 = 1 << 2;
const INPUT_FLAG_GAMEPAD_CONNECTED: u8 = 1 << 3;

/// Sunshine TCP ports forwarded over bidirectional QUIC streams.
pub const SUNSHINE_TCP_PORTS: &[u16] = &[
    47984, // HTTPS API / pairing
    47989, // HTTP server info / app list
    48010, // RTSP session negotiation
];

/// Sunshine UDP ports forwarded over QUIC datagrams.
pub const SUNSHINE_UDP_PORTS: &[u16] = &[
    47998, // Video stream
    47999, // Control stream
    48000, // Audio stream
    48002, // Mic / auxiliary
    48010, // RTSP / timing
];

/// Wire tag prefix for UDP QUIC datagrams carrying `[port_be_u16][payload...]`.
pub const DATAGRAM_HEADER_LEN: usize = 2;
const MAX_UDP_PACKET_BYTES: usize = 2048;
const CLOSE_CODE_UNAUTHORIZED: u32 = 403;

/// Encodes a local UDP port and packet payload into a QUIC datagram frame.
pub fn encode_udp_datagram(port: u16, payload: &[u8]) -> Bytes {
    let mut buf = Vec::with_capacity(DATAGRAM_HEADER_LEN + payload.len());
    buf.extend_from_slice(&port.to_be_bytes());
    buf.extend_from_slice(payload);
    Bytes::from(buf)
}

/// Decodes a QUIC datagram frame back into `(port, payload)`.
pub fn decode_udp_datagram(frame: &[u8]) -> Option<(u16, &[u8])> {
    if frame.len() < DATAGRAM_HEADER_LEN {
        return None;
    }
    let port = u16::from_be_bytes([frame[0], frame[1]]);
    Some((port, &frame[DATAGRAM_HEADER_LEN..]))
}

/// Encodes boolean-only input activity into a 3-byte QUIC datagram (`[0xFF, 0xFF, bits]`).
pub fn encode_input_activity(activity: &InputActivityPayload) -> Bytes {
    let mut bits = 0u8;
    if activity.mouse {
        bits |= INPUT_FLAG_MOUSE;
    }
    if activity.keyboard {
        bits |= INPUT_FLAG_KEYBOARD;
    }
    if activity.gamepad {
        bits |= INPUT_FLAG_GAMEPAD;
    }
    if activity.gamepad_connected {
        bits |= INPUT_FLAG_GAMEPAD_CONNECTED;
    }
    encode_udp_datagram(INPUT_ACTIVITY_PORT, &[bits])
}

/// Decodes the 1-byte bitmask payload from an `INPUT_ACTIVITY_PORT` datagram.
pub fn decode_input_activity(payload: &[u8]) -> Option<InputActivityPayload> {
    let &bits = payload.first()?;
    Some(InputActivityPayload {
        peer_endpoint_id: None,
        mouse: (bits & INPUT_FLAG_MOUSE) != 0,
        keyboard: (bits & INPUT_FLAG_KEYBOARD) != 0,
        gamepad: (bits & INPUT_FLAG_GAMEPAD) != 0,
        gamepad_connected: (bits & INPUT_FLAG_GAMEPAD_CONNECTED) != 0,
    })
}

/// Encodes a bounded UTF-8 quick chat message into a `CHAT_MESSAGE_PORT` datagram.
pub fn encode_chat_datagram(text: &str) -> AppResult<Bytes> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput("Message cannot be empty".into()));
    }
    if trimmed.len() > MAX_CHAT_TEXT_BYTES {
        return Err(AppError::InvalidInput(format!(
            "Message exceeds {MAX_CHAT_TEXT_BYTES} byte limit for instant QUIC delivery"
        )));
    }
    Ok(encode_udp_datagram(CHAT_MESSAGE_PORT, trimmed.as_bytes()))
}

/// Decodes a `CHAT_MESSAGE_PORT` datagram back into validated UTF-8 text.
pub fn decode_chat_datagram(payload: &[u8]) -> Option<String> {
    if payload.is_empty() || payload.len() > MAX_CHAT_TEXT_BYTES {
        return None;
    }
    let text = std::str::from_utf8(payload).ok()?.trim();
    if text.is_empty() {
        None
    } else {
        Some(text.to_owned())
    }
}

/// Sends a chat datagram directly over an active Host or Client QUIC connection.
pub fn send_chat_on_connection(connection: &Connection, text: &str) -> AppResult<()> {
    let frame = encode_chat_datagram(text)?;
    if let Some(max_sz) = connection.max_datagram_size() {
        if frame.len() > max_sz {
            return Err(AppError::InvalidInput(
                "Message is too large for the current QUIC path MTU".into(),
            ));
        }
    }
    connection
        .send_datagram(frame)
        .map_err(|e| AppError::Internal(format!("Failed to send chat message: {e}")))
}

/// Builds a `ChatMessagePayload` for emitting to the frontend.
pub fn make_chat_payload(sender: String, text: String, from_self: bool) -> ChatMessagePayload {
    let ts = Utc::now().timestamp_millis();
    let id = format!("{ts}-{}-{}", if from_self { "tx" } else { "rx" }, text.len());
    ChatMessagePayload {
        id,
        sender,
        text,
        timestamp_ms: ts,
        from_self,
    }
}

/// Samples live `iroh` path type (`direct` / `relay`), RTT, and throughput every second.
fn spawn_telemetry_reporter(
    app: AppHandle,
    connection: Connection,
    peer_endpoint_id: String,
) -> AbortHandle {
    tokio::spawn(async move {
        let mut prev_tx = connection.stats().udp_tx.bytes;
        let mut prev_rx = connection.stats().udp_rx.bytes;
        let mut prev_lost = connection.stats().lost_packets;
        let mut prev_at = Instant::now();
        let mut last_path: Option<(String, Option<String>)> = None;
        let mut tick: u64 = 0;

        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            tick = tick.wrapping_add(1);
            let now = Instant::now();
            let elapsed = now.duration_since(prev_at).as_secs_f32().max(0.1);
            let stats = connection.stats();
            let tx_bytes = stats.udp_tx.bytes;
            let rx_bytes = stats.udp_rx.bytes;
            let lost_packets = stats.lost_packets;
            let lost_delta = lost_packets.saturating_sub(prev_lost);
            let tx_mbps = ((tx_bytes.saturating_sub(prev_tx)) as f32 * 8.0) / elapsed / 1_000_000.0;
            let rx_mbps = ((rx_bytes.saturating_sub(prev_rx)) as f32 * 8.0) / elapsed / 1_000_000.0;
            prev_tx = tx_bytes;
            prev_rx = rx_bytes;
            prev_lost = lost_packets;
            prev_at = now;

            let paths = connection.paths();
            let selected = paths
                .iter()
                .find(|p| p.is_selected())
                .or_else(|| paths.iter().next());

            let (path_kind, rtt_ms, relay_url) = match selected {
                Some(p) => {
                    let kind = if p.is_ip() {
                        "direct"
                    } else if p.is_relay() {
                        "relay"
                    } else {
                        "unknown"
                    };
                    let rtt = Some(p.rtt().as_millis().min(u32::MAX as u128) as u32);
                    let relay = match p.remote_addr() {
                        iroh::TransportAddr::Relay(url) => Some(url.to_string()),
                        _ => None,
                    };
                    (kind.to_owned(), rtt, relay)
                }
                None => ("unknown".to_owned(), None, None),
            };

            let max_dgram = connection.max_datagram_size();
            let path_key = (path_kind.clone(), relay_url.clone());
            if last_path.as_ref() != Some(&path_key) {
                tracing::info!(
                    peer = %peer_endpoint_id,
                    path = %path_kind,
                    rtt_ms = ?rtt_ms,
                    relay = ?relay_url,
                    max_datagram_size = ?max_dgram,
                    "Tunnel path selected"
                );
                last_path = Some(path_key);
            } else if tick % 5 == 0 || lost_delta > 25 {
                tracing::info!(
                    peer = %peer_endpoint_id,
                    path = %path_kind,
                    rtt_ms = ?rtt_ms,
                    tx_mbps = ((tx_mbps * 10.0).round() / 10.0),
                    rx_mbps = ((rx_mbps * 10.0).round() / 10.0),
                    lost_packets_delta = lost_delta,
                    max_datagram_size = ?max_dgram,
                    "Tunnel stats"
                );
            }

            let _ = app.emit(
                EVENT_TELEMETRY,
                ConnectionTelemetry {
                    peer_endpoint_id: Some(peer_endpoint_id.clone()),
                    connected: true,
                    path_kind,
                    rtt_ms,
                    tx_mbps: (tx_mbps * 10.0).round() / 10.0,
                    rx_mbps: (rx_mbps * 10.0).round() / 10.0,
                    relay_url,
                },
            );
        }
    })
    .abort_handle()
}

fn emit_disconnected_telemetry(app: &AppHandle, peer_endpoint_id: Option<String>) {
    let _ = app.emit(
        EVENT_TELEMETRY,
        ConnectionTelemetry {
            peer_endpoint_id,
            connected: false,
            path_kind: "unknown".to_owned(),
            rtt_ms: None,
            tx_mbps: 0.0,
            rx_mbps: 0.0,
            relay_url: None,
        },
    );
}

/// Handle to the active Client-side `127.0.0.1` -> Host QUIC tunnel.
/// Dropping or calling `stop()` aborts all local listeners and closes the QUIC connection.
pub struct TunnelHandle {
    connection: Connection,
    peer_endpoint_id: String,
    tasks: Vec<AbortHandle>,
    input_stop: Arc<AtomicBool>,
    app: AppHandle,
}

impl std::fmt::Debug for TunnelHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TunnelHandle")
            .field("task_count", &self.tasks.len())
            .finish_non_exhaustive()
    }
}

impl TunnelHandle {
    /// Sends a single boolean-only input activity update over the active QUIC tunnel.
    pub fn send_input_activity(&self, activity: &InputActivityPayload) {
        let frame = encode_input_activity(activity);
        if let Err(err) = self.connection.send_datagram(frame) {
            tracing::trace!(%err, "Input activity datagram skipped");
        }
    }

    /// Sends an encrypted quick chat message over the active QUIC tunnel.
    pub fn send_chat(&self, text: &str) -> AppResult<()> {
        send_chat_on_connection(&self.connection, text)
    }

    pub fn stop(self) {
        self.input_stop.store(true, Ordering::Relaxed);
        for task in &self.tasks {
            task.abort();
        }
        emit_disconnected_telemetry(&self.app, Some(self.peer_endpoint_id.clone()));
        self.connection.close(0u32.into(), b"session-ended");
    }
}

impl Drop for TunnelHandle {
    fn drop(&mut self) {
        self.input_stop.store(true, Ordering::Relaxed);
    }
}

/// Host-side `/stream-app/tunnel/1` protocol handler registered on `iroh::protocol::Router`.
/// Accepts concurrent connections from saved friends authorized in `active_sessions`.
#[derive(Clone)]
pub struct TunnelHandler {
    app: AppHandle,
    storage: Arc<Storage>,
    active_sessions: Arc<RwLock<HashMap<String, ActiveSession>>>,
    host_tunnel_conns: Arc<RwLock<HashMap<String, Connection>>>,
}

impl std::fmt::Debug for TunnelHandler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TunnelHandler").finish_non_exhaustive()
    }
}

impl TunnelHandler {
    pub fn new(
        app: AppHandle,
        storage: Arc<Storage>,
        active_sessions: Arc<RwLock<HashMap<String, ActiveSession>>>,
        host_tunnel_conns: Arc<RwLock<HashMap<String, Connection>>>,
    ) -> Self {
        Self {
            app,
            storage,
            active_sessions,
            host_tunnel_conns,
        }
    }
}

impl ProtocolHandler for TunnelHandler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let remote_id = connection.remote_id().to_string();

        // Strict whitelist + active accepted session check (supports up to 4 friends concurrently).
        let is_friend = self.storage.is_friend(&remote_id).unwrap_or(false);
        let peer_username = {
            let mut guard = self.active_sessions.write().await;
            if !is_friend {
                None
            } else if let Some(session) = guard.get_mut(&remote_id) {
                session.tunnel_active = true;
                let name = session.peer_username.clone();
                let snap = sessions_snapshot(&guard);
                emit_sessions_state(&self.app, &snap);
                Some(name)
            } else {
                None
            }
        };

        let Some(peer_username) = peer_username else {
            tracing::warn!(remote = %remote_id, "Dropping unauthorized tunnel connection");
            connection.close(CLOSE_CODE_UNAUTHORIZED.into(), b"no-active-session");
            return Ok(());
        };

        self.host_tunnel_conns
            .write()
            .await
            .insert(remote_id.clone(), connection.clone());
        tracing::info!(peer = %remote_id, user = %peer_username, "Accepted P2P tunnel connection");

        // Bind ephemeral localhost UDP sockets for returning Sunshine packets per port.
        let mut udp_sockets: HashMap<u16, Arc<UdpSocket>> = HashMap::new();
        let mut tasks: Vec<AbortHandle> = Vec::new();
        tasks.push(spawn_telemetry_reporter(
            self.app.clone(),
            connection.clone(),
            remote_id.clone(),
        ));

        for &port in SUNSHINE_UDP_PORTS {
            let sock = match UdpSocket::bind("127.0.0.1:0").await {
                Ok(s) => Arc::new(s),
                Err(err) => {
                    tracing::warn!(port, %err, "Failed to bind host UDP relay socket");
                    continue;
                }
            };
            udp_sockets.insert(port, Arc::clone(&sock));

            let conn_clone = connection.clone();
            let join = tokio::spawn(async move {
                let mut buf = vec![0u8; MAX_UDP_PACKET_BYTES];
                let mut oversized_drops: u64 = 0;
                let mut last_drop_log = Instant::now();
                loop {
                    match sock.recv_from(&mut buf).await {
                        Ok((len, _src)) => {
                            let frame = encode_udp_datagram(port, &buf[..len]);
                            if let Some(max_sz) = conn_clone.max_datagram_size() {
                                if frame.len() > max_sz {
                                    oversized_drops += 1;
                                    if last_drop_log.elapsed() >= Duration::from_secs(2) {
                                        tracing::warn!(
                                            port,
                                            len = frame.len(),
                                            max_sz,
                                            dropped = oversized_drops,
                                            "Host dropped oversized UDP datagrams (exceeds QUIC max_datagram_size)"
                                        );
                                        oversized_drops = 0;
                                        last_drop_log = Instant::now();
                                    }
                                    continue;
                                }
                            }
                            if let Err(err) = conn_clone.send_datagram(frame) {
                                tracing::debug!(port, %err, "Host send_datagram stopped");
                                break;
                            }
                        }
                        Err(err)
                            if matches!(
                                err.kind(),
                                std::io::ErrorKind::ConnectionReset
                                    | std::io::ErrorKind::ConnectionRefused
                                    | std::io::ErrorKind::Interrupted
                                    | std::io::ErrorKind::WouldBlock
                            ) =>
                        {
                            // Windows Winsock returns WSAECONNRESET (10054) on ICMP Port Unreachable
                            // before Sunshine opens the UDP port; never tear down the relay loop for it.
                            continue;
                        }
                        Err(err) => {
                            tracing::debug!(port, %err, "Host UDP recv_from error");
                            break;
                        }
                    }
                }
            });
            tasks.push(join.abort_handle());
        }

        let udp_map = Arc::new(udp_sockets);

        // Task: forward incoming QUIC datagrams from Client -> Sunshine 127.0.0.1:<port>.
        let conn_dgram = connection.clone();
        let udp_map_rx = Arc::clone(&udp_map);
        let app_input = self.app.clone();
        let chat_sender = peer_username.clone();
        let chat_storage = Arc::clone(&self.storage);
        let input_peer_id = remote_id.clone();
        let dgram_join = tokio::spawn(async move {
            loop {
                match conn_dgram.read_datagram().await {
                    Ok(frame) => {
                        if let Some((port, payload)) = decode_udp_datagram(&frame) {
                            if port == INPUT_ACTIVITY_PORT {
                                if let Some(mut activity) = decode_input_activity(payload) {
                                    activity.peer_endpoint_id = Some(input_peer_id.clone());
                                    let _ = app_input.emit(EVENT_REMOTE_INPUT, activity);
                                }
                                continue;
                            }
                            if port == CHAT_MESSAGE_PORT {
                                if let Some(text) = decode_chat_datagram(payload) {
                                    crate::state::notify_user(
                                        &app_input,
                                        &chat_storage,
                                        &format!("Photon — {chat_sender}"),
                                        &text,
                                        true,
                                    );
                                    let _ = app_input.emit(
                                        EVENT_CHAT_MESSAGE,
                                        make_chat_payload(chat_sender.clone(), text, false),
                                    );
                                }
                                continue;
                            }
                            if !SUNSHINE_UDP_PORTS.contains(&port) {
                                continue;
                            }
                            if let Some(sock) = udp_map_rx.get(&port) {
                                let dest = SocketAddr::from(([127, 0, 0, 1], port));
                                let _ = sock.send_to(payload, dest).await;
                            }
                        }
                    }
                    Err(err) => {
                        tracing::debug!(%err, "Host read_datagram loop closed");
                        break;
                    }
                }
            }
        });
        tasks.push(dgram_join.abort_handle());

        // Loop: accept bidirectional QUIC streams for TCP ports -> Sunshine 127.0.0.1:<port>.
        loop {
            let (send, mut recv) = match connection.accept_bi().await {
                Ok(pair) => pair,
                Err(err) => {
                    tracing::debug!(peer = %remote_id, %err, "Host tunnel accept_bi ended");
                    break;
                }
            };

            tokio::spawn(async move {
                let mut port_buf = [0u8; 2];
                if let Err(err) = tokio::io::AsyncReadExt::read_exact(&mut recv, &mut port_buf).await {
                    tracing::debug!(%err, "Failed to read TCP tunnel port header");
                    return;
                }
                let port = u16::from_be_bytes(port_buf);
                if !SUNSHINE_TCP_PORTS.contains(&port) {
                    tracing::warn!(port, "Rejected tunnel stream for non-Sunshine TCP port");
                    return;
                }

                let target = SocketAddr::from(([127, 0, 0, 1], port));
                let local_tcp = match TcpStream::connect(target).await {
                    Ok(s) => s,
                    Err(err) => {
                        tracing::debug!(port, %err, "Local Sunshine TCP port unavailable");
                        return;
                    }
                };
                let _ = local_tcp.set_nodelay(true);
                bridge_tcp_and_quic(local_tcp, send, recv).await;
            });
        }

        for task in tasks {
            task.abort();
        }

        // Clear ONLY this peer's stored connection, remote input tiles, and telemetry.
        self.host_tunnel_conns.write().await.remove(&remote_id);
        let _ = self.app.emit(
            EVENT_REMOTE_INPUT,
            InputActivityPayload {
                peer_endpoint_id: Some(remote_id.clone()),
                ..InputActivityPayload::default()
            },
        );
        emit_disconnected_telemetry(&self.app, Some(remote_id.clone()));

        // Update session tunnel_active flag for this peer only.
        let mut guard = self.active_sessions.write().await;
        if let Some(session) = guard.get_mut(&remote_id) {
            session.tunnel_active = false;
            let snap = sessions_snapshot(&guard);
            emit_sessions_state(&self.app, &snap);
        }

        Ok(())
    }
}

/// Checks upfront that all local `127.0.0.1` ports required for Client tunneling
/// are free, returning an actionable message (naming standalone Sunshine if detected).
pub async fn preflight_client_ports() -> AppResult<()> {
    let mut tcp_listeners = Vec::with_capacity(SUNSHINE_TCP_PORTS.len());
    for &port in SUNSHINE_TCP_PORTS {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let listener = TcpListener::bind(addr)
            .await
            .map_err(|e| format_port_conflict("TCP", port, &e))?;
        tcp_listeners.push(listener);
    }
    let mut udp_sockets = Vec::with_capacity(SUNSHINE_UDP_PORTS.len());
    for &port in SUNSHINE_UDP_PORTS {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let sock = UdpSocket::bind(addr)
            .await
            .map_err(|e| format_port_conflict("UDP", port, &e))?;
        udp_sockets.push(sock);
    }
    drop(tcp_listeners);
    drop(udp_sockets);
    Ok(())
}

/// Checks whether a standalone Sunshine instance is already bound to a loopback port.
pub async fn is_local_port_in_use(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect(addr).await.is_ok()
}

fn format_port_conflict(proto: &str, port: u16, err: &std::io::Error) -> AppError {
    let hint = if matches!(
        err.kind(),
        std::io::ErrorKind::AddrInUse | std::io::ErrorKind::PermissionDenied
    ) {
        if is_sunshine_service_running() {
            " — standalone SunshineService is running. Stop it first (Admin PowerShell: Stop-Service SunshineService -Force; Set-Service SunshineService -StartupType Manual)."
        } else if cfg!(windows) {
            " — another Sunshine process is already using this port. Close it (or run Stop-Service SunshineService -Force as Admin) before connecting as Client."
        } else {
            " — another Sunshine process is already using this port. Stop it (e.g. systemctl --user stop sunshine) before connecting as Client."
        }
    } else {
        ""
    };
    AppError::Internal(format!("Local {proto} port {port} is unavailable: {err}{hint}"))
}

#[cfg(target_os = "windows")]
pub fn is_sunshine_service_running() -> bool {
    let mut cmd = std::process::Command::new("sc");
    crate::sidecar::hide_console_window(&mut cmd);
    cmd.args(["query", "SunshineService"])
        .output()
        .map(|out| {
            let text = String::from_utf8_lossy(&out.stdout).to_ascii_uppercase();
            text.contains("RUNNING")
        })
        .unwrap_or(false)
}

#[cfg(not(target_os = "windows"))]
pub fn is_sunshine_service_running() -> bool {
    false
}

/// Checks whether a standalone Sunshine service or external process is currently
/// occupying Photon's loopback ports (`47984` / `47989`). Returns a human-readable
/// description if conflicted, or `None` when ports are ready.
pub async fn detect_external_sunshine_conflict() -> Option<String> {
    if is_sunshine_service_running() {
        return Some(
            "Background SunshineService is running and holding streaming ports. Stop it (sets startup to Manual) so Photon can manage streaming cleanly."
                .to_owned(),
        );
    }
    if is_local_port_in_use(47989).await || is_local_port_in_use(47984).await {
        return Some(
            "Another Sunshine process is already using ports 47984/47989. Close it before starting a Photon session."
                .to_owned(),
        );
    }
    None
}

/// Stops an external standalone Sunshine service/process so Photon starts from a clean base state.
/// On Windows, triggers a single standard UAC prompt to stop `SunshineService` and set it to Manual.
pub fn stop_external_sunshine() -> AppResult<()> {
    #[cfg(target_os = "windows")]
    {
        let elevated_cmd = "Start-Process powershell -Verb RunAs -Wait -ArgumentList '-NoProfile','-Command','Stop-Service SunshineService -Force -ErrorAction SilentlyContinue; Set-Service SunshineService -StartupType Manual -ErrorAction SilentlyContinue; Stop-Process -Name sunshine -Force -ErrorAction SilentlyContinue'";
        let mut cmd = std::process::Command::new("powershell");
        crate::sidecar::hide_console_window(&mut cmd);
        let status = cmd
            .args(["-NoProfile", "-Command", elevated_cmd])
            .status()
            .map_err(|e| AppError::Internal(format!("Failed to launch Windows elevation prompt: {e}")))?;
        if !status.success() {
            return Err(AppError::Internal(
                "Could not stop SunshineService (UAC prompt cancelled or failed).".into(),
            ));
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "stop", "sunshine"])
            .status();
        let _ = std::process::Command::new("pkill")
            .args(["-x", "sunshine"])
            .status();
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("brew")
            .args(["services", "stop", "sunshine"])
            .status();
        let _ = std::process::Command::new("pkill")
            .args(["-x", "sunshine"])
            .status();
        Ok(())
    }
}

/// Starts the Client-side `127.0.0.1` port forwarder connected to `host_endpoint_id`
/// over `/stream-app/tunnel/1` so Moonlight can connect directly to `127.0.0.1`.
pub async fn start_client_tunnel(
    app: AppHandle,
    endpoint: &Endpoint,
    host_endpoint_id: &str,
    host_username: String,
) -> AppResult<TunnelHandle> {
    let host_id: EndpointId = host_endpoint_id
        .trim()
        .parse()
        .map_err(|e| AppError::InvalidInput(format!("Invalid host EndpointId: {e}")))?;

    // 1. Bind local TCP & UDP sockets BEFORE opening the QUIC tunnel so any local
    // port conflict fails cleanly without opening a doomed tunnel to the Host.
    let mut tcp_listeners: Vec<(u16, TcpListener)> = Vec::with_capacity(SUNSHINE_TCP_PORTS.len());
    for &port in SUNSHINE_TCP_PORTS {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let listener = TcpListener::bind(addr)
            .await
            .map_err(|e| format_port_conflict("TCP", port, &e))?;
        tcp_listeners.push((port, listener));
    }

    let udp_sockets: Arc<HashMap<u16, Arc<UdpSocket>>> = {
        let mut map = HashMap::new();
        for &port in SUNSHINE_UDP_PORTS {
            let addr = SocketAddr::from(([127, 0, 0, 1], port));
            let sock = UdpSocket::bind(addr)
                .await
                .map_err(|e| format_port_conflict("UDP", port, &e))?;
            map.insert(port, Arc::new(sock));
        }
        Arc::new(map)
    };

    let connection = endpoint
        .connect(host_id, TUNNEL_ALPN)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to open P2P tunnel: {e}")))?;

    let mut tasks: Vec<AbortHandle> = Vec::new();

    for (port, listener) in tcp_listeners {
        let conn_clone = connection.clone();
        let join = tokio::spawn(async move {
            loop {
                let (tcp_stream, _peer_addr) = match listener.accept().await {
                    Ok(pair) => pair,
                    Err(err) => {
                        tracing::debug!(port, %err, "Client TCP listener accept ended");
                        break;
                    }
                };
                let _ = tcp_stream.set_nodelay(true);
                let conn_inner = conn_clone.clone();
                tokio::spawn(async move {
                    let (mut send, recv) = match conn_inner.open_bi().await {
                        Ok(pair) => pair,
                        Err(err) => {
                            tracing::debug!(port, %err, "Failed to open QUIC TCP stream");
                            return;
                        }
                    };
                    if let Err(err) = send.write_all(&port.to_be_bytes()).await {
                        tracing::debug!(port, %err, "Failed to send TCP port header");
                        return;
                    }
                    bridge_tcp_and_quic(tcp_stream, send, recv).await;
                });
            }
        });
        tasks.push(join.abort_handle());
    }

    let last_client_addrs: Arc<RwLock<HashMap<u16, SocketAddr>>> =
        Arc::new(RwLock::new(HashMap::new()));

    for &port in SUNSHINE_UDP_PORTS {
        let Some(sock) = udp_sockets.get(&port).cloned() else {
            continue;
        };
        let addrs_clone = Arc::clone(&last_client_addrs);
        let conn_clone = connection.clone();
        let join = tokio::spawn(async move {
            let mut buf = vec![0u8; MAX_UDP_PACKET_BYTES];
            let mut oversized_drops: u64 = 0;
            let mut last_drop_log = Instant::now();
            loop {
                match sock.recv_from(&mut buf).await {
                    Ok((len, src)) => {
                        addrs_clone.write().await.insert(port, src);
                        let frame = encode_udp_datagram(port, &buf[..len]);
                        if let Some(max_sz) = conn_clone.max_datagram_size() {
                            if frame.len() > max_sz {
                                oversized_drops += 1;
                                if last_drop_log.elapsed() >= Duration::from_secs(2) {
                                    tracing::warn!(
                                        port,
                                        len = frame.len(),
                                        max_sz,
                                        dropped = oversized_drops,
                                        "Client dropped oversized UDP datagrams (exceeds QUIC max_datagram_size)"
                                    );
                                    oversized_drops = 0;
                                    last_drop_log = Instant::now();
                                }
                                continue;
                            }
                        }
                        if let Err(err) = conn_clone.send_datagram(frame) {
                            tracing::debug!(port, %err, "Client send_datagram stopped");
                            break;
                        }
                    }
                    Err(err)
                        if matches!(
                            err.kind(),
                            std::io::ErrorKind::ConnectionReset
                                | std::io::ErrorKind::ConnectionRefused
                                | std::io::ErrorKind::Interrupted
                                | std::io::ErrorKind::WouldBlock
                        ) =>
                    {
                        continue;
                    }
                    Err(err) => {
                        tracing::debug!(port, %err, "Client UDP recv_from error");
                        break;
                    }
                }
            }
        });
        tasks.push(join.abort_handle());
    }

    // 3. Receive QUIC datagrams from Host -> forward back to Moonlight's local UDP socket.
    let conn_rx = connection.clone();
    let sockets_rx = Arc::clone(&udp_sockets);
    let addrs_rx = Arc::clone(&last_client_addrs);
    let app_chat = app.clone();
    let rx_join = tokio::spawn(async move {
        loop {
            match conn_rx.read_datagram().await {
                Ok(frame) => {
                    if let Some((port, payload)) = decode_udp_datagram(&frame) {
                        if port == CHAT_MESSAGE_PORT {
                            if let Some(text) = decode_chat_datagram(payload) {
                                if let Some(st) = tauri::Manager::try_state::<crate::state::AppState>(&app_chat) {
                                    crate::state::notify_user(
                                        &app_chat,
                                        &st.storage,
                                        &format!("Photon — {host_username}"),
                                        &text,
                                        true,
                                    );
                                }
                                let _ = app_chat.emit(
                                    EVENT_CHAT_MESSAGE,
                                    make_chat_payload(host_username.clone(), text, false),
                                );
                            }
                            continue;
                        }
                        if !SUNSHINE_UDP_PORTS.contains(&port) {
                            continue;
                        }
                        if let (Some(sock), Some(dest)) = (
                            sockets_rx.get(&port),
                            addrs_rx.read().await.get(&port).copied(),
                        ) {
                            let _ = sock.send_to(payload, dest).await;
                        }
                    }
                }
                Err(err) => {
                    tracing::debug!(%err, "Client read_datagram loop closed");
                    break;
                }
            }
        }
    });
    tasks.push(rx_join.abort_handle());
    tasks.push(spawn_telemetry_reporter(
        app.clone(),
        connection.clone(),
        host_endpoint_id.to_owned(),
    ));

    let input_stop = spawn_input_activity_reporter(connection.clone());

    tracing::info!(host = %host_endpoint_id, "Client 127.0.0.1 QUIC tunnel ready");

    Ok(TunnelHandle {
        connection,
        peer_endpoint_id: host_endpoint_id.to_owned(),
        tasks,
        input_stop,
        app,
    })
}

/// Spawns a lightweight background reporter that sends boolean-only input activity
/// from the Client to the Host over the existing QUIC tunnel (works even when
/// Moonlight has OS focus on Windows).
fn spawn_input_activity_reporter(connection: Connection) -> Arc<AtomicBool> {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = Arc::clone(&stop);

    #[cfg(target_os = "windows")]
    {
        tokio::task::spawn_blocking(move || {
            run_windows_input_poller(connection, stop_flag);
        });
    }

    #[cfg(target_os = "linux")]
    {
        tokio::spawn(async move {
            let mut last_connected: Option<bool> = None;
            while !stop_flag.load(Ordering::Relaxed) {
                let connected = has_linux_gamepad_device();
                if last_connected != Some(connected) {
                    last_connected = Some(connected);
                    let frame = encode_input_activity(&InputActivityPayload {
                        peer_endpoint_id: None,
                        mouse: false,
                        keyboard: false,
                        gamepad: false,
                        gamepad_connected: connected,
                    });
                    if connection.send_datagram(frame).is_err() {
                        break;
                    }
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = (connection, stop_flag);
    }

    stop
}

#[cfg(target_os = "linux")]
fn has_linux_gamepad_device() -> bool {
    std::fs::read_dir("/dev/input")
        .ok()
        .map(|entries| {
            entries.flatten().any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .map(|name| name.starts_with("js"))
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn run_windows_input_poller(connection: Connection, stop: Arc<AtomicBool>) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    const POLL_INTERVAL: Duration = Duration::from_millis(80);
    const HEARTBEAT_INTERVAL: Duration = Duration::from_millis(400);
    const STICK_DEADZONE: u16 = 7_849;
    const TRIGGER_THRESHOLD: u8 = 30;
    const MOUSE_VKS: &[i32] = &[0x01, 0x02, 0x04, 0x05, 0x06];

    let mut last_cursor = POINT::default();
    let mut has_cursor = false;
    let mut last_pad_packets = [0u32; 4];
    let mut pad_seen = [false; 4];
    let mut last_sent = InputActivityPayload::default();
    let mut last_sent_at = Instant::now();

    while !stop.load(Ordering::Relaxed) {
        let mut cursor_moved = false;
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_ok() {
            if has_cursor {
                cursor_moved = pt.x != last_cursor.x || pt.y != last_cursor.y;
            }
            last_cursor = pt;
            has_cursor = true;
        }

        let mouse_btn = MOUSE_VKS
            .iter()
            .any(|&vk| unsafe { GetAsyncKeyState(vk) } < 0);

        // Boolean check only: break on the first held key and never store/send which key.
        let mut keyboard_active = false;
        for vk in 0x08..=0xDF {
            if unsafe { GetAsyncKeyState(vk) } < 0 {
                keyboard_active = true;
                break;
            }
        }

        let mut gamepad_connected = false;
        let mut gamepad_active = false;
        for slot in 0u32..4 {
            let mut state = XINPUT_STATE::default();
            let code = unsafe { XInputGetState(slot, &mut state) };
            if code == 0 {
                gamepad_connected = true;
                let gp = &state.Gamepad;
                let input_now = gp.wButtons.0 != 0
                    || gp.bLeftTrigger > TRIGGER_THRESHOLD
                    || gp.bRightTrigger > TRIGGER_THRESHOLD
                    || gp.sThumbLX.unsigned_abs() > STICK_DEADZONE
                    || gp.sThumbLY.unsigned_abs() > STICK_DEADZONE
                    || gp.sThumbRX.unsigned_abs() > STICK_DEADZONE
                    || gp.sThumbRY.unsigned_abs() > STICK_DEADZONE;
                let pkt_changed = pad_seen[slot as usize]
                    && state.dwPacketNumber != last_pad_packets[slot as usize];
                last_pad_packets[slot as usize] = state.dwPacketNumber;
                pad_seen[slot as usize] = true;
                if input_now || pkt_changed {
                    gamepad_active = true;
                }
            } else {
                pad_seen[slot as usize] = false;
            }
        }

        let current = InputActivityPayload {
            peer_endpoint_id: None,
            mouse: cursor_moved || mouse_btn,
            keyboard: keyboard_active,
            gamepad: gamepad_active,
            gamepad_connected,
        };
        let any_active = current.mouse || current.keyboard || current.gamepad;
        let changed = current != last_sent;
        let heartbeat_due = any_active && last_sent_at.elapsed() >= HEARTBEAT_INTERVAL;

        if changed || heartbeat_due {
            let frame = encode_input_activity(&current);
            if connection.send_datagram(frame).is_err() {
                break;
            }
            last_sent = current;
            last_sent_at = Instant::now();
        }

        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Pumps bytes bidirectionally between a local TCP stream and a QUIC bi-stream.
async fn bridge_tcp_and_quic(
    local_tcp: TcpStream,
    mut quic_send: iroh::endpoint::SendStream,
    mut quic_recv: iroh::endpoint::RecvStream,
) {
    let (mut tcp_read, mut tcp_write) = local_tcp.into_split();

    let to_quic = async {
        let res = tokio::io::copy(&mut tcp_read, &mut quic_send).await;
        let _ = quic_send.finish();
        res
    };
    let to_tcp = async {
        let res = tokio::io::copy(&mut quic_recv, &mut tcp_write).await;
        let _ = tokio::io::AsyncWriteExt::shutdown(&mut tcp_write).await;
        res
    };

    let _ = tokio::join!(to_quic, to_tcp);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_input_activity_datagram() {
        assert!(!SUNSHINE_UDP_PORTS.contains(&INPUT_ACTIVITY_PORT));
        assert!(!SUNSHINE_UDP_PORTS.contains(&CHAT_MESSAGE_PORT));
        assert_ne!(INPUT_ACTIVITY_PORT, CHAT_MESSAGE_PORT);

        let cases = [
            InputActivityPayload::default(),
            InputActivityPayload {
                peer_endpoint_id: None,
                mouse: true,
                keyboard: false,
                gamepad: true,
                gamepad_connected: true,
            },
            InputActivityPayload {
                peer_endpoint_id: None,
                mouse: true,
                keyboard: true,
                gamepad: true,
                gamepad_connected: true,
            },
        ];

        for expected in cases {
            let frame = encode_input_activity(&expected);
            assert_eq!(frame.len(), 3);
            let (port, payload) = decode_udp_datagram(&frame).expect("valid datagram header");
            assert_eq!(port, INPUT_ACTIVITY_PORT);
            assert_eq!(decode_input_activity(payload), Some(expected));
        }

        assert_eq!(decode_input_activity(&[]), None);
    }

    #[test]
    fn roundtrips_chat_datagram_and_enforces_bounds() {
        let frame = encode_chat_datagram("  room code: ABCD-1234  ").expect("valid chat");
        let (port, payload) = decode_udp_datagram(&frame).expect("header");
        assert_eq!(port, CHAT_MESSAGE_PORT);
        assert_eq!(decode_chat_datagram(payload).as_deref(), Some("room code: ABCD-1234"));

        assert!(encode_chat_datagram("   ").is_err());
        let oversized = "x".repeat(MAX_CHAT_TEXT_BYTES + 1);
        assert!(encode_chat_datagram(&oversized).is_err());
        assert_eq!(decode_chat_datagram(&[0xFF, 0xFE]), None);
    }
}

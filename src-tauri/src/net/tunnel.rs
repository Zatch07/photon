//! Low-latency `/stream-app/tunnel/1` forwarder between Sunshine (`127.0.0.1`)
//! and Moonlight (`127.0.0.1`) over iroh QUIC.
//!
//! - **TCP ports (`47984`, `47989`, `48010`)** are forwarded over bidirectional QUIC streams
//!   prefixed with a 2-byte big-endian destination port header.
//! - **UDP ports (`47998`–`48000`, `48002`, `48010`)** are forwarded over unreliable QUIC
//!   datagrams (`[port_be_u16][payload...]`) to eliminate TCP head-of-line blocking lag.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use bytes::Bytes;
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
use crate::net::TUNNEL_ALPN;
use crate::state::{sessions_snapshot, ActiveSession};
use crate::storage::Storage;

pub const EVENT_SESSION_STATE: &str = "photon://session-state";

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

/// Handle to the active Client-side `127.0.0.1` -> Host QUIC tunnel.
/// Dropping or calling `stop()` aborts all local listeners and closes the QUIC connection.
pub struct TunnelHandle {
    connection: Connection,
    tasks: Vec<AbortHandle>,
}

impl std::fmt::Debug for TunnelHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TunnelHandle")
            .field("task_count", &self.tasks.len())
            .finish_non_exhaustive()
    }
}

impl TunnelHandle {
    pub fn stop(self) {
        for task in self.tasks {
            task.abort();
        }
        self.connection.close(0u32.into(), b"session-ended");
    }
}

/// Host-side `/stream-app/tunnel/1` protocol handler registered on `iroh::protocol::Router`.
/// Only accepts connections from the saved friend authorized by the current `ActiveSession`.
#[derive(Clone)]
pub struct TunnelHandler {
    app: AppHandle,
    storage: Arc<Storage>,
    active_sessions: Arc<RwLock<HashMap<String, ActiveSession>>>,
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
    ) -> Self {
        Self {
            app,
            storage,
            active_sessions,
        }
    }
}

impl ProtocolHandler for TunnelHandler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let remote_id = connection.remote_id().to_string();

        // Strict whitelist + active accepted session check (supports multiple friends per Host).
        let is_friend = self.storage.is_friend(&remote_id).unwrap_or(false);
        let authorized = {
            let mut guard = self.active_sessions.write().await;
            if is_friend {
                if let Some(session) = guard.get_mut(&remote_id) {
                    session.tunnel_active = true;
                    let _ = self.app.emit(EVENT_SESSION_STATE, sessions_snapshot(&guard));
                    true
                } else {
                    false
                }
            } else {
                false
            }
        };

        if !authorized {
            tracing::warn!(remote = %remote_id, "Dropping unauthorized tunnel connection");
            connection.close(CLOSE_CODE_UNAUTHORIZED.into(), b"no-active-session");
            return Ok(());
        }

        tracing::info!(peer = %remote_id, "Accepted P2P tunnel connection");

        // Bind ephemeral localhost UDP sockets for returning Sunshine packets per port.
        let mut udp_sockets: HashMap<u16, Arc<UdpSocket>> = HashMap::new();
        let mut tasks: Vec<AbortHandle> = Vec::new();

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
                loop {
                    match sock.recv_from(&mut buf).await {
                        Ok((len, _src)) => {
                            let frame = encode_udp_datagram(port, &buf[..len]);
                            if let Some(max_sz) = conn_clone.max_datagram_size() {
                                if frame.len() > max_sz {
                                    tracing::debug!(port, len = frame.len(), max_sz, "Dropping oversized UDP datagram");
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
        let dgram_join = tokio::spawn(async move {
            loop {
                match conn_dgram.read_datagram().await {
                    Ok(frame) => {
                        if let Some((port, payload)) = decode_udp_datagram(&frame) {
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

        // Update session tunnel_active flag for this peer only.
        let mut guard = self.active_sessions.write().await;
        if let Some(session) = guard.get_mut(&remote_id) {
            session.tunnel_active = false;
            let _ = self.app.emit(EVENT_SESSION_STATE, sessions_snapshot(&guard));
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
    std::process::Command::new("sc")
        .args(["query", "SunshineService"])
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
        let status = std::process::Command::new("powershell")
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
    endpoint: &Endpoint,
    host_endpoint_id: &str,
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
            loop {
                match sock.recv_from(&mut buf).await {
                    Ok((len, src)) => {
                        addrs_clone.write().await.insert(port, src);
                        let frame = encode_udp_datagram(port, &buf[..len]);
                        if let Some(max_sz) = conn_clone.max_datagram_size() {
                            if frame.len() > max_sz {
                                tracing::debug!(port, len = frame.len(), max_sz, "Dropping oversized client UDP datagram");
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
    let rx_join = tokio::spawn(async move {
        loop {
            match conn_rx.read_datagram().await {
                Ok(frame) => {
                    if let Some((port, payload)) = decode_udp_datagram(&frame) {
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

    tracing::info!(host = %host_endpoint_id, "Client 127.0.0.1 QUIC tunnel ready");

    Ok(TunnelHandle { connection, tasks })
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

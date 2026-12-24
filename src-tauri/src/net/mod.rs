pub mod protocol;
pub mod tunnel;

/// ALPN for lightweight JSON control signaling (friends, presence, sessions).
pub const CONTROL_ALPN: &[u8] = b"/stream-app/control/1";

/// ALPN for low-latency Sunshine/Moonlight traffic (QUIC streams + datagrams).
pub const TUNNEL_ALPN: &[u8] = b"/stream-app/tunnel/1";

/// Handle to the running `iroh::Endpoint` and `iroh::protocol::Router`.
/// Populated in Phase 2 when the persistent P2P router is started.
#[derive(Debug)]
pub struct NetworkHandle {
    pub endpoint_id: String,
    pub custom_relay_url: Option<String>,
    // Phase 2 adds:
    // pub endpoint: iroh::Endpoint,
    // pub router: iroh::protocol::Router,
}

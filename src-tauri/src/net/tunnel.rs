//! Sunshine / Moonlight local port definitions for `/stream-app/tunnel/1`.
//!
//! Phase 3 implements:
//! - TCP forwarding over bidirectional QUIC streams.
//! - UDP forwarding over unreliable QUIC datagrams (avoiding head-of-line blocking).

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

/// Encodes a local UDP port and packet payload into a QUIC datagram frame.
pub fn encode_udp_datagram(port: u16, payload: &[u8]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(DATAGRAM_HEADER_LEN + payload.len());
    buf.extend_from_slice(&port.to_be_bytes());
    buf.extend_from_slice(payload);
    buf
}

/// Decodes a QUIC datagram frame back into `(port, payload)`.
pub fn decode_udp_datagram(frame: &[u8]) -> Option<(u16, &[u8])> {
    if frame.len() < DATAGRAM_HEADER_LEN {
        return None;
    }
    let port = u16::from_be_bytes([frame[0], frame[1]]);
    Some((port, &frame[DATAGRAM_HEADER_LEN..]))
}

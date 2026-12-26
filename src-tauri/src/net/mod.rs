pub mod control;
pub mod presence;
pub mod protocol;
pub mod tunnel;

use std::collections::HashMap;
use std::sync::Arc;

use iroh::{endpoint::presets, endpoint::Connection, protocol::Router, Endpoint, RelayMode, RelayUrl};
use tauri::{AppHandle, Emitter};
use tokio::sync::RwLock;

use crate::error::{AppError, AppResult};
use crate::models::{AppMode, NetworkStatusPayload};
use crate::net::control::ControlHandler;
use crate::net::presence::{spawn_presence_loop, PresenceTracker};
use crate::net::tunnel::{TunnelHandle, TunnelHandler};
use crate::sidecar::SidecarManager;
use crate::state::{ActiveSession, PendingSessions};
use crate::storage::Storage;

/// ALPN for lightweight JSON control signaling (friends, presence, sessions).
pub const CONTROL_ALPN: &[u8] = b"/stream-app/control/1";

/// ALPN for low-latency Sunshine/Moonlight traffic (QUIC streams + datagrams).
pub const TUNNEL_ALPN: &[u8] = b"/stream-app/tunnel/1";

pub const EVENT_NETWORK_STATUS: &str = "photon://network-status";

/// Handle to the running `iroh::Endpoint`, protocol `Router`, and presence task.
pub struct NetworkHandle {
    pub endpoint_id: String,
    pub custom_relay_url: Option<String>,
    pub endpoint: Endpoint,
    router: Router,
    presence_abort: tokio::task::AbortHandle,
}

impl std::fmt::Debug for NetworkHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetworkHandle")
            .field("endpoint_id", &self.endpoint_id)
            .field("custom_relay_url", &self.custom_relay_url)
            .finish_non_exhaustive()
    }
}

impl NetworkHandle {
    /// Gracefully stops the presence loop and shuts down the iroh router/endpoint.
    pub async fn shutdown(self) {
        self.presence_abort.abort();
        if let Err(err) = self.router.shutdown().await {
            tracing::warn!(%err, "iroh router shutdown returned error");
        }
    }
}

/// Binds the persistent `iroh::Endpoint` (`presets::N0` + optional custom relay override),
/// registers BOTH `/stream-app/control/1` and `/stream-app/tunnel/1` on `iroh::protocol::Router`,
/// and starts presence pinging.
pub async fn start_network(
    app: AppHandle,
    storage: Arc<Storage>,
    presence: Arc<PresenceTracker>,
    mode: Arc<RwLock<AppMode>>,
    pending_sessions: Arc<PendingSessions>,
    active_sessions: Arc<RwLock<HashMap<String, ActiveSession>>>,
    client_tunnel: Arc<RwLock<Option<TunnelHandle>>>,
    host_tunnel_conns: Arc<RwLock<HashMap<String, Connection>>>,
    sidecars: Arc<SidecarManager>,
    custom_relay_url: Option<String>,
) -> AppResult<NetworkHandle> {
    let secret_key = storage.load_secret_key()?;
    let endpoint_id = secret_key.public().to_string();

    let transport = iroh::endpoint::QuicTransportConfig::builder()
        .congestion_controller_factory(Arc::new(noq_proto::congestion::Bbr3Config::default()))
        .build();
    let mut builder = Endpoint::builder(presets::N0)
        .secret_key(secret_key)
        .transport_config(transport);
    tracing::info!("Configured iroh QUIC transport with BBR3 congestion control");

    let normalized_relay = custom_relay_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    if let Some(ref url_str) = normalized_relay {
        let relay_url: RelayUrl = url_str
            .parse()
            .map_err(|e| AppError::InvalidInput(format!("Invalid custom relay URL: {e}")))?;
        builder = builder.relay_mode(RelayMode::custom([relay_url]));
        tracing::info!(relay = %url_str, "Using custom iroh-relay override");
    } else {
        tracing::info!("Using default N0 public relays and UDP hole-punching");
    }

    let endpoint = builder
        .bind()
        .await
        .map_err(|e| AppError::Internal(format!("Failed to bind iroh endpoint: {e}")))?;

    let control_handler = ControlHandler::new(
        app.clone(),
        Arc::clone(&storage),
        Arc::clone(&presence),
        Arc::clone(&mode),
        pending_sessions,
        Arc::clone(&active_sessions),
        client_tunnel,
        Arc::clone(&host_tunnel_conns),
        sidecars,
    );
    let tunnel_handler = TunnelHandler::new(
        app.clone(),
        Arc::clone(&storage),
        active_sessions,
        host_tunnel_conns,
    );

    let router = Router::builder(endpoint.clone())
        .accept(CONTROL_ALPN, control_handler)
        .accept(TUNNEL_ALPN, tunnel_handler)
        .spawn();

    let presence_abort = spawn_presence_loop(app.clone(), endpoint.clone(), storage, presence);

    tracing::info!(endpoint_id = %endpoint_id, "Photon iroh router started (control + tunnel)");

    let _ = app.emit(
        EVENT_NETWORK_STATUS,
        NetworkStatusPayload {
            ready: true,
            endpoint_id: endpoint_id.clone(),
            custom_relay_url: normalized_relay.clone(),
            error: None,
        },
    );

    Ok(NetworkHandle {
        endpoint_id,
        custom_relay_url: normalized_relay,
        endpoint,
        router,
        presence_abort,
    })
}

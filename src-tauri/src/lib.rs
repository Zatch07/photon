pub mod audio;
pub mod commands;
pub mod error;
pub mod models;
pub mod net;
pub mod sidecar;
pub mod state;
pub mod storage;

use std::sync::Arc;

use tauri::{Emitter, Manager, RunEvent};
use tracing_subscriber::EnvFilter;

use crate::models::NetworkStatusPayload;
use crate::net::{start_network, EVENT_NETWORK_STATUS};
use crate::state::AppState;
use crate::storage::Storage;

const DB_FILENAME: &str = "photon.db";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("photon=info")),
        )
        .init();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let db_path = data_dir.join(DB_FILENAME);
            let storage = Storage::open(&db_path)?;

            let identity = storage.get_identity()?;
            let relay_override = storage.get_settings()?.custom_relay_url;
            tracing::info!(
                username = %identity.username,
                endpoint_id = %identity.endpoint_id,
                db = %db_path.display(),
                "Photon initialized"
            );

            // Apply native OS acrylic / glass backdrop to the main window.
            if let Some(window) = app.get_webview_window("main") {
                #[cfg(target_os = "windows")]
                {
                    if let Err(err) =
                        window_vibrancy::apply_acrylic(&window, Some((16, 15, 22, 128)))
                    {
                        tracing::debug!(%err, "Acrylic unsupported; falling back to Mica");
                        let _ = window_vibrancy::apply_mica(&window, Some(true));
                    }
                }
                #[cfg(target_os = "macos")]
                {
                    let _ = window_vibrancy::apply_vibrancy(
                        &window,
                        window_vibrancy::NSVisualEffectMaterial::HudWindow,
                        None,
                        None,
                    );
                }
            }

            let state = AppState::new(storage);
            let storage_arc = Arc::clone(&state.storage);
            let presence_arc = Arc::clone(&state.presence);
            let mode_arc = Arc::clone(&state.mode);
            let pending_arc = Arc::clone(&state.pending_sessions);
            let active_arc = Arc::clone(&state.active_session);
            let tunnel_arc = Arc::clone(&state.client_tunnel);
            let sidecars_arc = Arc::clone(&state.sidecars);
            app.manage(state);

            // Spawn the iroh Endpoint & Router asynchronously so the window opens immediately.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                match start_network(
                    handle.clone(),
                    storage_arc,
                    presence_arc,
                    mode_arc,
                    pending_arc,
                    active_arc,
                    tunnel_arc,
                    sidecars_arc,
                    relay_override.clone(),
                )
                .await
                {
                    Ok(net_handle) => {
                        if let Some(app_state) = handle.try_state::<AppState>() {
                            *app_state.network.write().await = Some(net_handle);
                        }
                    }
                    Err(err) => {
                        tracing::error!(%err, "Failed to start iroh P2P network");
                        let _ = handle.emit(
                            EVENT_NETWORK_STATUS,
                            NetworkStatusPayload {
                                ready: false,
                                endpoint_id: identity.endpoint_id,
                                custom_relay_url: relay_override,
                                error: Some(err.to_string()),
                            },
                        );
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap,
            commands::get_identity,
            commands::get_network_status,
            commands::set_mode,
            commands::list_friends,
            commands::refresh_presence,
            commands::remove_friend,
            commands::list_friend_requests,
            commands::send_friend_request,
            commands::retry_friend_request,
            commands::accept_friend_request,
            commands::reject_friend_request,
            commands::get_settings,
            commands::update_settings,
            commands::list_audio_apps,
            commands::set_audio_app_excluded,
            commands::send_session_request,
            commands::respond_session_request,
            commands::stop_session,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build Photon Tauri application");

    app.run(|app_handle, event| {
        if matches!(event, RunEvent::ExitRequested { .. } | RunEvent::Exit) {
            if let Some(state) = app_handle.try_state::<AppState>() {
                // Guarantee clean teardown of Sunshine / Moonlight sidecars on exit.
                state.sidecars.stop_all();
            }
            if matches!(event, RunEvent::Exit) {
                if let Some(state) = app_handle.try_state::<AppState>() {
                    let (tunnel_opt, net_opt) = tauri::async_runtime::block_on(async {
                        let t = state.client_tunnel.write().await.take();
                        let n = state.network.write().await.take();
                        (t, n)
                    });
                    if let Some(tunnel) = tunnel_opt {
                        tunnel.stop();
                    }
                    if let Some(net) = net_opt {
                        tauri::async_runtime::block_on(net.shutdown());
                    }
                }
            }
        }
    });
}

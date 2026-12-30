pub mod audio;
pub mod autostart;
pub mod commands;
pub mod error;
pub mod logging;
pub mod models;
pub mod net;
pub mod sidecar;
pub mod state;
pub mod storage;
pub mod tray;
pub mod updater;

use std::sync::Arc;

use tauri::{Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_notification::NotificationExt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

use crate::logging::{BufferLayer, LogStore};
use crate::models::NetworkStatusPayload;
use crate::net::{start_network, EVENT_NETWORK_STATUS};
use crate::state::AppState;
use crate::storage::Storage;

const DB_FILENAME: &str = "photon.db";
const LOG_FILENAME: &str = "photon.log";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::registry()
        .with(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("photon=debug,photon_lib=debug")),
        )
        .with(tracing_subscriber::fmt::layer())
        .with(BufferLayer)
        .init();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let log_path = data_dir.join(LOG_FILENAME);
            LogStore::global().attach_runtime(app.handle().clone(), &log_path);

            let db_path = data_dir.join(DB_FILENAME);
            let storage = Storage::open(&db_path)?;

            let identity = storage.get_identity()?;
            let startup_settings = storage.get_settings()?;
            let relay_override = startup_settings.custom_relay_url.clone();
            tracing::info!(
                username = %identity.username,
                endpoint_id = %identity.endpoint_id,
                db = %db_path.display(),
                "Photon initialized"
            );

            let state = AppState::new(storage);
            let storage_arc = Arc::clone(&state.storage);
            let presence_arc = Arc::clone(&state.presence);
            let mode_arc = Arc::clone(&state.mode);
            let pending_arc = Arc::clone(&state.pending_sessions);
            let active_arc = Arc::clone(&state.active_sessions);
            let tunnel_arc = Arc::clone(&state.client_tunnel);
            let host_conns_arc = Arc::clone(&state.host_tunnel_conns);
            let sidecars_arc = Arc::clone(&state.sidecars);
            app.manage(state);

            if let Err(err) = tray::setup_tray(app.handle()) {
                tracing::warn!(%err, "System tray could not be initialized");
            }

            let notif_handle = app.handle().clone();
            if let Err(err) = app.notification().on_action(move |_action| {
                tray::show_main_window(&notif_handle);
                let _ = notif_handle.emit("photon://focus-pending-session", ());
            }) {
                tracing::debug!(%err, "Notification click handler could not be registered");
            }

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
                    host_conns_arc,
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
            commands::ping_friend,
            commands::remove_friend,
            commands::update_friend_permissions,
            commands::update_friend_nickname,
            commands::update_friend_streaming_profile,
            commands::update_live_permissions,
            commands::get_autostart,
            commands::set_autostart,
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
            commands::report_client_input,
            commands::send_chat_message,
            commands::stop_session,
            commands::get_dependency_status,
            commands::install_dependencies,
            commands::grant_sunshine_kms,
            commands::install_blackhole_2ch,
            commands::request_macos_input_permission,
            commands::install_patched_sunshine,
            commands::check_port_conflict,
            commands::stop_conflicting_sunshine,
            commands::check_for_updates,
            commands::install_update,
            commands::get_logs,
            commands::clear_logs,
        ])
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app_handle = window.app_handle();
                let (is_quitting, close_to_tray) = app_handle
                    .try_state::<AppState>()
                    .map(|s| {
                        let keep_in_tray = s
                            .storage
                            .get_settings()
                            .map(|cfg| cfg.close_to_tray)
                            .unwrap_or(true);
                        (s.is_quitting(), keep_in_tray)
                    })
                    .unwrap_or((false, true));
                if !is_quitting {
                    if close_to_tray {
                        api.prevent_close();
                        let _ = window.hide();
                        let _ = app_handle.emit("photon://hidden-to-tray", ());
                    } else if let Some(state) = app_handle.try_state::<AppState>() {
                        state.request_quit();
                    }
                }
            }
        })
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

pub mod audio;
pub mod commands;
pub mod error;
pub mod models;
pub mod net;
pub mod sidecar;
pub mod state;
pub mod storage;

use tauri::{Manager, RunEvent};
use tracing_subscriber::EnvFilter;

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
            tracing::info!(
                username = %identity.username,
                endpoint_id = %identity.endpoint_id,
                db = %db_path.display(),
                "Photon Phase 1 initialized"
            );

            app.manage(AppState::new(storage));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap,
            commands::get_identity,
            commands::set_mode,
            commands::list_friends,
            commands::remove_friend,
            commands::list_friend_requests,
            commands::send_friend_request,
            commands::accept_friend_request,
            commands::reject_friend_request,
            commands::get_settings,
            commands::update_settings,
            commands::list_audio_apps,
            commands::set_audio_app_excluded,
            commands::send_session_request,
            commands::respond_session_request,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build Photon Tauri application");

    app.run(|app_handle, event| {
        if matches!(event, RunEvent::ExitRequested { .. } | RunEvent::Exit) {
            if let Some(state) = app_handle.try_state::<AppState>() {
                // Guarantee clean teardown of Sunshine / Moonlight sidecars on exit.
                state.sidecars.stop_all();
            }
        }
    });
}

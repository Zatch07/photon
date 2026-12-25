//! System tray icon and background keep-alive menu.
//! Closing the main window hides Photon to the tray so the P2P router and Host
//! listeners stay active; choosing "Quit Photon" performs full sidecar teardown.

use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

use crate::net::control;
use crate::state::{emit_sessions_state, ActiveSession, AppState};

const MENU_SHOW: &str = "tray_show";
const MENU_DISCONNECT: &str = "tray_disconnect";
const MENU_QUIT: &str = "tray_quit";

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, MENU_SHOW, "Show Photon", true, None::<&str>)?;
    let disconnect_item =
        MenuItem::with_id(app, MENU_DISCONNECT, "Disconnect Sessions", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, MENU_QUIT, "Quit Photon", true, None::<&str>)?;

    let menu = Menu::with_items(app, &[&show_item, &disconnect_item, &sep, &quit_item])?;

    let mut builder = TrayIconBuilder::with_id("photon-tray")
        .tooltip("Photon — P2P Game Streaming")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_SHOW => show_main_window(app),
            MENU_DISCONNECT => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(state) = handle.try_state::<AppState>() {
                        let drained: Vec<ActiveSession> = {
                            let mut guard = state.active_sessions.write().await;
                            guard.drain().map(|(_, s)| s).collect()
                        };
                        if let Some(tunnel) = state.client_tunnel.write().await.take() {
                            tunnel.stop();
                        }
                        for (_, conn) in state.host_tunnel_conns.write().await.drain() {
                            conn.close(0u32.into(), b"session-ended");
                        }
                        state.sidecars.stop_all();
                        if let Some(ep) =
                            state.network.read().await.as_ref().map(|h| h.endpoint.clone())
                        {
                            for session in drained {
                                let _ = control::send_session_end(
                                    &ep,
                                    &session.peer_endpoint_id,
                                    &session.session_id,
                                )
                                .await;
                            }
                        }
                        emit_sessions_state(&handle, &[]);
                    }
                });
            }
            MENU_QUIT => {
                if let Some(state) = app.try_state::<AppState>() {
                    state.request_quit();
                }
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

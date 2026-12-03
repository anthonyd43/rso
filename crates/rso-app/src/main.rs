#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod stage;

use serde::Serialize;
use tauri::{Manager, WindowEvent};

#[derive(Serialize)]
struct AppInfo {
    name: &'static str,
    version: &'static str,
}

#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo {
        name: "RSO",
        version: env!("CARGO_PKG_VERSION"),
    }
}

fn main() {
    tauri::Builder::default()
        .manage(stage::Stage::default())
        // The stage has no taskbar entry, no focus and no clicks, so it cannot
        // be closed by hand. Closing the app window must end the whole app.
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, WindowEvent::Destroyed) {
                window.app_handle().exit(0);
            }
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            stage::stage_state,
            stage::set_stage_visible
        ])
        .run(tauri::generate_context!())
        .expect("failed to start RSO");
}

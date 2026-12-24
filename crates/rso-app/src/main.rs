#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config_store;
mod controls;
mod input_thread;
mod stage;

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use tauri::{Emitter, Manager, WindowEvent};

use config_store::ConfigStore;

/// Set this to keep the config somewhere else, for example a scratch folder in a check.
const CONFIG_DIR_VAR: &str = "RSO_CONFIG_DIR";
const CONFIG_EVENT: &str = "config";

fn config_dir(app: &tauri::App) -> Result<PathBuf, Box<dyn std::error::Error>> {
    match std::env::var_os(CONFIG_DIR_VAR) {
        Some(dir) if !dir.is_empty() => Ok(PathBuf::from(dir)),
        _ => Ok(app.path().app_config_dir()?),
    }
}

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
        .setup(|app| {
            let dir = config_dir(app)?;
            let announce = app.handle().clone();
            let store = Arc::new(ConfigStore::open(&dir, move |config| {
                let _ = announce.emit(CONFIG_EVENT, config);
            }));
            let input = input_thread::spawn(app.handle().clone(), Arc::clone(&store))?;
            app.manage(store);
            app.manage(input);
            Ok(())
        })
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
            stage::set_stage_visible,
            input_thread::start_axis_capture,
            input_thread::cancel_axis_capture,
            input_thread::clear_binding,
            input_thread::set_steering_range,
            input_thread::controls_state
        ])
        .run(tauri::generate_context!())
        .expect("failed to start RSO");
}

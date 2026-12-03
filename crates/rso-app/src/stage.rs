//! The stage: one transparent, click-through window that covers the primary
//! monitor and hosts every overlay. The core owns its state. The UI asks for
//! it to be shown or hidden and renders whatever state comes back.

use std::sync::{Mutex, MutexGuard};

use serde::Serialize;
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

const STAGE_LABEL: &str = "stage";

/// The stage is either absent or shown locked. Edit mode arrives in unit 4.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StageState {
    Hidden,
    Locked { monitor: StageMonitor },
}

/// The monitor the stage covers, in physical pixels.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StageMonitor {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
}

/// Managed state. Both commands lock it for their whole run, so two calls
/// cannot both decide to create (or destroy) the window.
pub struct Stage(Mutex<StageState>);

impl Default for Stage {
    fn default() -> Self {
        Stage(Mutex::new(StageState::Hidden))
    }
}

fn lock(stage: &Stage) -> MutexGuard<'_, StageState> {
    // The state is a plain value that is replaced whole, so a poisoned lock
    // still holds a coherent state.
    stage.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn primary_monitor(app: &AppHandle) -> Result<StageMonitor, String> {
    let monitor = app
        .primary_monitor()
        .map_err(|error| format!("could not read the primary monitor: {error}"))?
        .ok_or("Windows reports no primary monitor")?;
    Ok(StageMonitor {
        name: monitor
            .name()
            .cloned()
            .unwrap_or_else(|| "Primary monitor".to_string()),
        x: monitor.position().x,
        y: monitor.position().y,
        width: monitor.size().width,
        height: monitor.size().height,
        scale_factor: monitor.scale_factor(),
    })
}

/// Creates the stage window over `monitor`.
///
/// It is built visible on purpose. The window library shows a window without
/// activating it only during creation; a later `show()` activates it, and that
/// would take keyboard focus away from the game. So the builder gets the
/// monitor's position and size up front, and the window is never hidden.
fn open_window(app: &AppHandle, monitor: &StageMonitor) -> tauri::Result<()> {
    // The builder takes logical pixels. `place` then sets the exact physical ones.
    let scale = monitor.scale_factor;
    let window = WebviewWindowBuilder::new(app, STAGE_LABEL, WebviewUrl::App("stage.html".into()))
        .title("RSO Stage")
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focusable(false)
        .focused(false)
        .visible(true)
        .position(f64::from(monitor.x) / scale, f64::from(monitor.y) / scale)
        .inner_size(
            f64::from(monitor.width) / scale,
            f64::from(monitor.height) / scale,
        )
        .build()?;
    if let Err(error) = place(&window, monitor) {
        let _ = window.destroy();
        return Err(error);
    }
    Ok(())
}

fn place(window: &WebviewWindow, monitor: &StageMonitor) -> tauri::Result<()> {
    window.set_ignore_cursor_events(true)?;
    window.set_position(PhysicalPosition::new(monitor.x, monitor.y))?;
    window.set_size(PhysicalSize::new(monitor.width, monitor.height))
}

/// The stage window is the source of truth for "shown". If it vanished without
/// us asking, the state falls back to `Hidden`.
fn reconcile(app: &AppHandle, state: &mut StageState) {
    if matches!(state, StageState::Locked { .. }) && app.get_webview_window(STAGE_LABEL).is_none() {
        *state = StageState::Hidden;
    }
}

// Both commands are async so they run off the main thread. Creating a window
// from a synchronous command on Windows blocks the event loop it needs.

#[tauri::command]
pub async fn stage_state(app: AppHandle) -> StageState {
    let stage = app.state::<Stage>();
    let mut state = lock(&stage);
    reconcile(&app, &mut state);
    state.clone()
}

#[tauri::command]
pub async fn set_stage_visible(visible: bool, app: AppHandle) -> Result<StageState, String> {
    let stage = app.state::<Stage>();
    let mut state = lock(&stage);
    reconcile(&app, &mut state);
    match (visible, &*state) {
        (true, StageState::Hidden) => {
            let monitor = primary_monitor(&app)?;
            open_window(&app, &monitor)
                .map_err(|error| format!("could not open the stage window: {error}"))?;
            *state = StageState::Locked { monitor };
        }
        (false, StageState::Locked { .. }) => {
            if let Some(window) = app.get_webview_window(STAGE_LABEL) {
                window
                    .destroy()
                    .map_err(|error| format!("could not close the stage window: {error}"))?;
            }
            *state = StageState::Hidden;
        }
        (true, StageState::Locked { .. }) | (false, StageState::Hidden) => {}
    }
    Ok(state.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_serializes_with_a_kind_tag() {
        let json = serde_json::to_string(&StageState::Hidden).unwrap();
        assert_eq!(json, r#"{"kind":"hidden"}"#);
    }

    #[test]
    fn locked_serializes_the_monitor_in_camel_case() {
        let state = StageState::Locked {
            monitor: StageMonitor {
                name: "DISPLAY1".to_string(),
                x: -1920,
                y: 0,
                width: 2560,
                height: 1440,
                scale_factor: 1.5,
            },
        };
        let json = serde_json::to_string(&state).unwrap();
        assert_eq!(
            json,
            r#"{"kind":"locked","monitor":{"name":"DISPLAY1","x":-1920,"y":0,"width":2560,"height":1440,"scaleFactor":1.5}}"#
        );
    }
}

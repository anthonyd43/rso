/// Every command the UI may call. Listing them makes Tauri generate an
/// `allow-<command>` permission for each, so a window can call a command only
/// if its capability file names it. The stage window may call only the read-only
/// `controls_state`; it gets no intent.
const COMMANDS: &[&str] = &[
    "app_info",
    "stage_state",
    "set_stage_visible",
    "start_axis_capture",
    "cancel_axis_capture",
    "clear_binding",
    "set_steering_range",
    "controls_state",
];

fn main() {
    let app_manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(app_manifest))
        .expect("failed to run tauri-build");
}

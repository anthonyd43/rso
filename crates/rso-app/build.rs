/// Every command the UI may call. Listing them makes Tauri generate an
/// `allow-<command>` permission for each, so a window can call a command only
/// if its capability file names it. The stage window's capability names none.
const COMMANDS: &[&str] = &["app_info", "stage_state", "set_stage_visible"];

fn main() {
    let app_manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(app_manifest))
        .expect("failed to run tauri-build");
}

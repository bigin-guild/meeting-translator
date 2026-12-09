fn main() {
    // Declaring the commands makes Tauri refuse any the capability does not allow.
    let manifest = tauri_build::AppManifest::new().commands(&[
        "session_status",
        "session_config",
        "session_devices",
        "session_start",
        "session_stop",
        "session_pause",
        "session_dismiss",
        "session_set",
        "overlay_view",
        "overlay_edit",
        "overlay_cancel",
        "overlay_layout",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("tauri-build");
}

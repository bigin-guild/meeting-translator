fn main() {
    // Declaring the commands makes Tauri refuse any the capability does not allow.
    let manifest =
        tauri_build::AppManifest::new().commands(&["engine_status", "replay_start", "replay_stop"]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("tauri-build");
}

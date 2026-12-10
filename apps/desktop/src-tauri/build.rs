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
        "compact_enter",
        "compact_leave",
        "compact_fit",
        "compact_run",
        "captions_toggle",
        "settings_open",
        "settings_view",
        "settings_set",
        "settings_hotkey",
        "profile_use",
        "profile_save",
        "profile_delete",
        "transcript_open",
        "transcript_view",
        "transcript_replay",
        "transcript_prefetch",
        "transcript_again",
        "transcript_pin",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("tauri-build");
}

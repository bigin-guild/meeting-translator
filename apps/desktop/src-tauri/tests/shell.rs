//! AC-001: the app is a workspace member whose webview gets only what this change needs.

use std::path::{Component, Path, PathBuf};

use serde_json::Value;

fn here(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(here(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn json(rel: &str) -> Value {
    serde_json::from_str(&read(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

#[test]
fn shell_is_a_workspace_member_with_a_minimal_capability() {
    let workspace = read("../../../Cargo.toml");
    assert!(
        workspace.contains("\"apps/desktop/src-tauri\""),
        "not a workspace member"
    );
    let manifest = read("Cargo.toml");
    assert!(manifest.contains("license.workspace = true"), "{manifest}");

    let conf = json("tauri.conf.json");
    let dist = conf["build"]["frontendDist"]
        .as_str()
        .expect("frontendDist");
    assert_eq!(
        normal(&here(dist)),
        normal(&here("../../../ui/dist")),
        "frontendDist must be ui/dist"
    );
    let dev = conf["build"]["devUrl"].as_str().expect("devUrl");
    assert_eq!(dev, "http://localhost:5173", "Vite's dev server");
    assert_eq!(
        conf["bundle"]["active"],
        Value::Bool(false),
        "no bundle (E4)"
    );
    let csp = conf["app"]["security"]["csp"].as_str().expect("a CSP");
    assert!(csp.starts_with("default-src 'self'"), "{csp}");

    let files: Vec<String> = std::fs::read_dir(here("capabilities"))
        .expect("capabilities/")
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    let mut files = files;
    files.sort_unstable();
    assert_eq!(
        files,
        [
            "compact.json",
            "default.json",
            "notes.json",
            "overlay.json",
            "settings.json",
            "transcript.json"
        ],
        "the main window's, the compact bar's, the overlays', the settings window's, the transcript's and the notes'"
    );
    let cap = json("capabilities/default.json");
    assert_eq!(cap["windows"], serde_json::json!(["main"]));
    let mut perms: Vec<&str> = cap["permissions"]
        .as_array()
        .expect("permissions")
        .iter()
        .map(|p| p.as_str().expect("a permission name, no scopes"))
        .collect();
    perms.sort_unstable();
    assert_eq!(
        perms,
        [
            "allow-cable-status",
            "allow-compact-enter",
            "allow-key-check",
            "allow-key-status",
            "allow-notes-open",
            "allow-session-config",
            "allow-session-devices",
            "allow-session-dismiss",
            "allow-session-pause",
            "allow-session-set",
            "allow-session-start",
            "allow-session-status",
            "allow-session-stop",
            "allow-settings-open",
            "allow-transcript-open",
            "core:event:allow-listen",
            "core:event:allow-unlisten",
        ]
    );
    for banned in ["fs", "shell", "http"] {
        assert!(
            !perms.iter().any(|p| p.starts_with(&format!("{banned}:"))),
            "{banned}"
        );
    }

    // the caption overlays: their own commands, the events, and dragging their box
    let cap = json("capabilities/overlay.json");
    assert_eq!(
        cap["windows"],
        serde_json::json!(["overlay-listen", "overlay-speak"])
    );
    let mut perms: Vec<&str> = cap["permissions"]
        .as_array()
        .expect("permissions")
        .iter()
        .map(|p| p.as_str().expect("a permission name, no scopes"))
        .collect();
    perms.sort_unstable();
    assert_eq!(
        perms,
        [
            "allow-overlay-cancel",
            "allow-overlay-edit",
            "allow-overlay-layout",
            "allow-overlay-view",
            "core:event:allow-listen",
            "core:event:allow-unlisten",
            "core:window:allow-start-dragging",
            "core:window:allow-start-resize-dragging",
        ]
    );

    // over every window, see-through, no frame, never in the taskbar, never taking the focus when shown
    let windows = conf["app"]["windows"].as_array().expect("windows");
    for (label, dir) in [("overlay-listen", "listen"), ("overlay-speak", "speak")] {
        let w = windows
            .iter()
            .find(|w| w["label"] == label)
            .unwrap_or_else(|| panic!("no window {label}"));
        assert_eq!(
            w["url"],
            Value::String(format!("index.html?window=overlay&dir={dir}"))
        );
        for (key, want) in [
            ("transparent", true),
            ("decorations", false),
            ("alwaysOnTop", true),
            ("skipTaskbar", true),
            ("visible", false),
            ("focus", false),
            ("focusable", false),
            ("shadow", false),
        ] {
            assert_eq!(w[key], Value::Bool(want), "{label} {key}");
        }
    }

    // the settings window: its own commands, the caption edit mode, the session's status and devices, the events
    let cap = json("capabilities/settings.json");
    assert_eq!(cap["windows"], serde_json::json!(["settings"]));
    let mut perms: Vec<&str> = cap["permissions"]
        .as_array()
        .expect("permissions")
        .iter()
        .map(|p| p.as_str().expect("a permission name, no scopes"))
        .collect();
    perms.sort_unstable();
    assert_eq!(
        perms,
        [
            "allow-key-check",
            "allow-key-status",
            "allow-overlay-edit",
            "allow-profile-delete",
            "allow-profile-save",
            "allow-profile-use",
            "allow-session-devices",
            "allow-session-status",
            "allow-settings-hotkey",
            "allow-settings-set",
            "allow-settings-view",
            "core:event:allow-listen",
            "core:event:allow-unlisten",
        ]
    );
    let w = windows
        .iter()
        .find(|w| w["label"] == "settings")
        .expect("no window settings");
    assert_eq!(w["url"], "index.html?window=settings");
    assert_eq!(w["create"], Value::Bool(false), "made when it is opened");

    // the compact bar: the session commands it shows, its own, the events, dragging it
    let cap = json("capabilities/compact.json");
    assert_eq!(cap["windows"], serde_json::json!(["compact"]));
    let mut perms: Vec<&str> = cap["permissions"]
        .as_array()
        .expect("permissions")
        .iter()
        .map(|p| p.as_str().expect("a permission name, no scopes"))
        .collect();
    perms.sort_unstable();
    assert_eq!(
        perms,
        [
            "allow-captions-toggle",
            "allow-compact-fit",
            "allow-compact-leave",
            "allow-compact-run",
            "allow-session-config",
            "allow-session-set",
            "allow-session-status",
            "allow-session-stop",
            "allow-transcript-open",
            "core:event:allow-emit-to",
            "core:event:allow-listen",
            "core:event:allow-unlisten",
            "core:window:allow-start-dragging",
        ]
    );
    let w = windows
        .iter()
        .find(|w| w["label"] == "compact")
        .expect("no window compact");
    assert_eq!(w["url"], "index.html?window=compact");
    for (key, want) in [
        ("create", false),
        ("transparent", true),
        ("decorations", false),
        ("alwaysOnTop", true),
        ("skipTaskbar", true),
        ("visible", false),
        ("shadow", false),
        ("resizable", false),
    ] {
        assert_eq!(w[key], Value::Bool(want), "compact {key}");
    }

    // the dependencies this change may add (E5): the single-instance plugin and Tauri's own tray
    assert!(
        manifest.contains("tauri-plugin-single-instance = \"2."),
        "{manifest}"
    );
    assert!(manifest.contains("\"tray-icon\""), "{manifest}");

    // every command is declared, so the capabilities decide who may call it
    let build = read("build.rs");
    for cmd in [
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
    ] {
        assert!(
            build.contains(&format!("\"{cmd}\"")),
            "{cmd} not in build.rs"
        );
    }
}

//! The registry is read through the `windows` crate already in the build: no `windows-registry` crate, and reqwest's
//! `system-proxy` (which reads proxies by hyper-util's rules, not urllib's) is never turned on.

fn lock_names() -> Vec<String> {
    include_str!("../../../Cargo.lock")
        .split("[[package]]")
        .skip(1)
        .filter_map(|p| {
            p.lines()
                .find_map(|l| l.strip_prefix("name = \""))
                .map(|n| n.trim_end_matches('"').to_string())
        })
        .collect()
}

#[test]
fn no_windows_registry_or_system_proxy() {
    let names = lock_names();
    assert!(
        !names.iter().any(|n| n == "windows-registry"),
        "windows-registry is in Cargo.lock"
    );
    assert!(
        !names.iter().any(|n| n == "system-configuration"),
        "reqwest's system proxy is in Cargo.lock"
    );
    let manifests = [
        include_str!("../../../Cargo.toml"),
        include_str!("../Cargo.toml"),
        include_str!("../../mt-core/Cargo.toml"),
        include_str!("../../mt-platform/Cargo.toml"),
        include_str!("../../../apps/cli/Cargo.toml"),
        include_str!("../../../apps/desktop/src-tauri/Cargo.toml"),
    ];
    for manifest in manifests {
        assert!(
            !manifest.contains("system-proxy"),
            "a manifest turns system-proxy on"
        );
        assert!(
            !manifest.contains("windows-registry"),
            "a manifest adds windows-registry"
        );
        for line in manifest.lines().filter(|l| l.starts_with("reqwest")) {
            assert!(line.contains("default-features = false"), "{line}");
        }
    }
    let platform = include_str!("../../mt-platform/Cargo.toml");
    assert!(
        platform.contains("\"Win32_System_Registry\""),
        "mt-platform reads the registry through `windows`"
    );
}

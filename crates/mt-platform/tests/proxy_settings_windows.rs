//! `WinProxySettings` reads the three Internet Settings values of this machine with the type and content `reg.exe
//! query` shows (read only on both sides); a missing value is `None`. Values are compared, never printed.

#[cfg(windows)]
#[test]
fn reads_internet_settings_like_reg_query() {
    use mt_core::proxy::RegValue;
    use mt_platform::{ProxySettings, WinProxySettings};

    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
    let settings = WinProxySettings
        .internet_settings()
        .expect("the Internet Settings key exists for every Windows user");
    for (name, got) in [
        ("ProxyEnable", &settings.proxy_enable),
        ("ProxyServer", &settings.proxy_server),
        ("ProxyOverride", &settings.proxy_override),
    ] {
        let out = std::process::Command::new("reg")
            .args(["query", KEY, "/v", name])
            .output()
            .expect("reg.exe runs");
        if !out.status.success() {
            assert!(
                got.is_none(),
                "{name}: reg.exe has no such value, the reader found one"
            );
            continue;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text
            .lines()
            .map(str::trim_start)
            .find(|l| l.starts_with(&format!("{name}    ")))
            .expect("reg.exe prints the value");
        let mut parts = line.splitn(3, "    ");
        let (_, kind, data) = (
            parts.next(),
            parts.next().unwrap(),
            parts.next().unwrap_or(""),
        );
        let same = match (kind, got) {
            ("REG_DWORD", Some(RegValue::Dword(n))) => data == format!("0x{n:x}"),
            ("REG_QWORD", Some(RegValue::Qword(n))) => data == format!("0x{n:x}"),
            ("REG_SZ" | "REG_EXPAND_SZ", Some(RegValue::Sz(s))) => data == s,
            ("REG_MULTI_SZ", Some(RegValue::MultiSz(v))) => data == v.join("\\0"),
            (_, Some(RegValue::Binary(b))) => {
                data == b.iter().map(|x| format!("{x:02X}")).collect::<String>()
            }
            _ => false,
        };
        assert!(
            same,
            "{name}: the reader's value differs from reg.exe's ({kind})"
        );
    }
}

#[cfg(not(windows))]
#[test]
fn reads_internet_settings_like_reg_query() {
    println!("SKIP: the Windows registry exists only on Windows");
}

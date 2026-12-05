//! What the tests on this machine's real devices share.

use std::process::Command;

use mt_platform::PlatformError;

/// The open failed with `E_ACCESSDENIED` on a machine whose Windows privacy settings keep desktop apps from the
/// microphone.
pub fn mic_refused(error: &PlatformError) -> bool {
    format!("{error:?}").contains("0x80070005") && mic_blocked()
}

fn mic_blocked() -> bool {
    const STORE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
    [
        format!(r"HKLM\{STORE}"),
        format!(r"HKCU\{STORE}"),
        format!(r"HKCU\{STORE}\NonPackaged"),
    ]
    .iter()
    .any(|key| {
        Command::new("reg")
            .args(["query", key, "/v", "Value"])
            .output()
            .is_ok_and(|found| String::from_utf8_lossy(&found.stdout).contains("Deny"))
    })
}

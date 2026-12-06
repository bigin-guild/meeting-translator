//! SEC-001: the type that holds an API key never prints it.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE};
use mt_engine::ApiKey;

const KEY: &str = "mt-fake-key-A2-3-canary-5b7e";

#[test]
fn api_key_debug_shows_no_part_of_the_key() {
    let shown = format!(
        "{:?} {:#?}",
        ApiKey::from(KEY),
        ApiKey::from(KEY.to_string())
    );
    let hex: String = KEY.bytes().map(|b| format!("{b:02x}")).collect();
    for form in [
        KEY.to_string(),
        STANDARD.encode(KEY),
        URL_SAFE.encode(KEY),
        hex.clone(),
        hex.to_uppercase(),
        "canary".to_string(),
        "5b7e".to_string(),
        "mt-fake".to_string(),
    ] {
        assert!(!shown.contains(&form), "{shown} holds {form}");
    }
    assert_eq!(ApiKey::from(KEY).expose(), KEY);
}

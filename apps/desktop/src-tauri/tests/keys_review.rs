//! Review round 1 of the key commands (`mt_desktop::keys`): a key that could not travel in a header is refused by
//! the app itself, before any check, with the app's own words.

use std::sync::{Arc, Mutex};

use mt_desktop::keys::{BAD_KEY, Checker, KeyRing, Keys};
use mt_engine::ApiKey;
use mt_engine::key_check::Verdict;
use mt_platform::KeyStore;
use mt_platform::fake::FakeKeyStore;

#[derive(Default)]
struct Counting(Mutex<u32>);

impl Checker for Counting {
    fn check(&self, _: &str, _: &ApiKey) -> Verdict {
        *self.0.lock().unwrap() += 1;
        Verdict::Valid
    }
}

#[test]
fn a_key_with_a_character_no_header_can_carry_is_refused_before_any_check() {
    let store = FakeKeyStore::new();
    store.put("SONIOX_API_KEY", "old").unwrap();
    let checker = Arc::new(Counting::default());
    let keys = Keys::new(
        Arc::new(store.clone()),
        checker.clone(),
        KeyRing::from_env(|n| store.get(n).unwrap()),
        false,
        Arc::new(|_: &str| {}),
    );
    // a no-break space, a zero-width space, a tab, a new line and a letter with a mark, inside the key
    for bad in [
        "abc\u{a0}def",
        "abc\u{200b}def",
        "abc\tdef",
        "abc\ndef",
        "abcđef",
        "abc def",
    ] {
        assert_eq!(
            keys.check("SONIOX_API_KEY", bad).unwrap_err(),
            BAD_KEY,
            "{bad:?}"
        );
    }
    assert_eq!(*checker.0.lock().unwrap(), 0);
    assert_eq!(store.get("SONIOX_API_KEY").unwrap().as_deref(), Some("old"));
    // every visible ASCII character still goes
    let all: String = (0x21u8..=0x7e).map(char::from).collect();
    assert!(keys.check("SONIOX_API_KEY", &all).is_ok());
}

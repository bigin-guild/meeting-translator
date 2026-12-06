//! A stored value the environment cannot hold, and `WinKeyStore` used from several threads.
//! Only fake values, and on Windows only fake `MeetingTranslator/MT_RUST_TEST_DELETE_ME*` entries, deleted after.

use std::cell::RefCell;
use std::collections::BTreeMap;

use mt_platform::fake::FakeKeyStore;
use mt_platform::{KeyStore, PlatformError, load_into_env};

#[test]
fn load_into_env_refuses_a_value_with_nul() {
    let store = FakeKeyStore::new();
    store.put("SONIOX_API_KEY", "sk-test-soniox").unwrap();
    // what Credential Manager's own dialog stores: UTF-16LE, which is valid UTF-8 full of NULs
    store
        .put("ANTHROPIC_API_KEY", "s\0k\0-\0t\0e\0s\0t\0")
        .unwrap();
    store.put("OPENAI_API_KEY", "sk-test-openai").unwrap();
    let env = RefCell::new(BTreeMap::<String, String>::new());

    let err = load_into_env(
        &store,
        |name| env.borrow().contains_key(name),
        |name, value| {
            assert!(!value.contains('\0'), "set was given a value with NUL");
            env.borrow_mut().insert(name.to_string(), value.to_string());
        },
    )
    .unwrap_err();

    let PlatformError::Failed(text) = err else {
        panic!("expected Failed")
    };
    assert!(text.contains("ANTHROPIC_API_KEY"), "{text}");
    assert!(!text.contains('\0') && !text.contains("t\0e"), "{text:?}");
    assert_eq!(
        env.into_inner().keys().cloned().collect::<Vec<_>>(),
        ["SONIOX_API_KEY"],
        "the keys before it are filled, none after"
    );
}

#[test]
fn win_key_store_keeps_every_entry_written_from_several_threads() {
    #[cfg(windows)]
    win::threads();
    #[cfg(not(windows))]
    eprintln!("skipped: Credential Manager is Windows only");
}

#[cfg(windows)]
mod win {
    use std::thread;

    use mt_platform::{KeyStore, PREFIX, WinKeyStore};
    use windows::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CredDeleteW};
    use windows::core::PCWSTR;

    const THREADS: usize = 8;
    const ROUNDS: usize = 40;

    fn name(t: usize) -> String {
        format!("MT_RUST_TEST_DELETE_ME_THREAD_{t}")
    }

    struct Cleanup;

    impl Drop for Cleanup {
        fn drop(&mut self) {
            for t in 0..THREADS {
                let target: Vec<u16> = format!("{PREFIX}{}", name(t))
                    .encode_utf16()
                    .chain([0])
                    .collect();
                // SAFETY: `target` is a NUL-terminated UTF-16 string that outlives the call.
                let _ = unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None) };
            }
        }
    }

    pub fn threads() {
        let _c = Cleanup;
        let lost: usize = thread::scope(|s| {
            let workers: Vec<_> = (0..THREADS)
                .map(|t| {
                    s.spawn(move || {
                        let (n, mut lost) = (name(t), 0);
                        for r in 0..ROUNDS {
                            let value = format!("sk-test-{t}-{r}");
                            WinKeyStore.put(&n, &value).unwrap();
                            if WinKeyStore.get(&n).unwrap().as_deref() != Some(value.as_str()) {
                                lost += 1;
                            }
                            WinKeyStore.put(&n, "").unwrap();
                        }
                        lost
                    })
                })
                .collect();
            workers.into_iter().map(|w| w.join().unwrap()).sum()
        });
        assert_eq!(lost, 0, "writes lost while other threads wrote or deleted");
    }
}

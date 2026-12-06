//! `WinKeyStore` on the real Windows Credential Manager, against the entry `mt/keystore.py` writes.
//!
//! Only fake entries named `MeetingTranslator/MT_RUST_TEST_DELETE_ME*` with fake values are touched: each test
//! names its own entries and a guard deletes them on drop, even when an assertion fails. The tests take turns:
//! Credential Manager can lose an entry written while another thread of the process writes or deletes one.
//! No test reads, writes or deletes an entry of a real key name. Off Windows every test is skipped.

#[test]
fn put_get_delete_round_trip_like_python_test_keystore() {
    #[cfg(windows)]
    win::round_trip();
    #[cfg(not(windows))]
    eprintln!("skipped: Credential Manager is Windows only");
}

#[test]
fn put_writes_the_python_entry_shape() {
    #[cfg(windows)]
    win::entry_shape();
    #[cfg(not(windows))]
    eprintln!("skipped: Credential Manager is Windows only");
}

#[test]
fn get_reads_an_entry_written_like_python() {
    #[cfg(windows)]
    win::reads_python_entry();
    #[cfg(not(windows))]
    eprintln!("skipped: Credential Manager is Windows only");
}

#[test]
fn failures_never_show_the_value() {
    #[cfg(windows)]
    win::failures();
    #[cfg(not(windows))]
    eprintln!("skipped: Credential Manager is Windows only");
}

#[cfg(windows)]
mod win {
    use std::ptr::null_mut;
    use std::sync::{Mutex, MutexGuard};

    use mt_platform::{KeyStore, PREFIX, PlatformError, WinKeyStore};
    use windows::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree,
        CredReadW, CredWriteW,
    };
    use windows::core::{PCWSTR, PWSTR};

    const TEST_PREFIX: &str = "MT_RUST_TEST_DELETE_ME";

    static TURN: Mutex<()> = Mutex::new(());

    fn turn() -> MutexGuard<'static, ()> {
        TURN.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn target(name: &str) -> String {
        format!("{PREFIX}{name}")
    }

    /// Deletes its test entries when dropped, so a failing assertion leaves none behind.
    struct Cleanup(Vec<String>);

    impl Cleanup {
        fn new(names: &[&str]) -> Self {
            for n in names {
                assert!(n.starts_with(TEST_PREFIX), "{n} is not a test name");
            }
            let c = Cleanup(names.iter().map(|n| n.to_string()).collect());
            c.delete();
            c
        }

        fn delete(&self) {
            for n in &self.0 {
                let t = wide(&target(n));
                // SAFETY: `t` is a NUL-terminated UTF-16 string that outlives the call.
                let _ = unsafe { CredDeleteW(PCWSTR(t.as_ptr()), CRED_TYPE_GENERIC, None) };
            }
        }
    }

    impl Drop for Cleanup {
        fn drop(&mut self) {
            self.delete();
        }
    }

    /// The fields of an entry as `CredReadW` returns them.
    #[derive(Debug, PartialEq)]
    struct Raw {
        flags: u32,
        kind: u32,
        target: String,
        comment: Option<String>,
        blob: Vec<u8>,
        persist: u32,
        attributes: u32,
        alias: Option<String>,
        user: Option<String>,
    }

    fn text(p: PWSTR) -> Option<String> {
        // SAFETY: a non-null string from CredReadW is NUL-terminated and lives until CredFree.
        (!p.is_null()).then(|| unsafe { p.to_string() }.unwrap())
    }

    fn raw_read(name: &str) -> Option<Raw> {
        let t = wide(&target(name));
        let mut p: *mut CREDENTIALW = null_mut();
        // SAFETY: `t` outlives the call; `p` is freed below with CredFree once copied.
        unsafe {
            CredReadW(PCWSTR(t.as_ptr()), CRED_TYPE_GENERIC, None, &mut p).ok()?;
            let c = &*p;
            let blob = if c.CredentialBlob.is_null() {
                Vec::new()
            } else {
                std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()
            };
            let raw = Raw {
                flags: c.Flags.0,
                kind: c.Type.0,
                target: text(c.TargetName).unwrap_or_default(),
                comment: text(c.Comment),
                blob,
                persist: c.Persist.0,
                attributes: c.AttributeCount,
                alias: text(c.TargetAlias),
                user: text(c.UserName),
            };
            CredFree(p as *const _);
            Some(raw)
        }
    }

    /// Writes an entry with exactly the fields `mt/keystore.py`'s `put` sets.
    fn raw_write_like_python(name: &str, blob: &[u8]) {
        let mut t = wide(&target(name));
        let mut user = wide(name);
        let mut blob = blob.to_vec();
        let c = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(t.as_mut_ptr()),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: if blob.is_empty() {
                null_mut()
            } else {
                blob.as_mut_ptr()
            },
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: PWSTR(user.as_mut_ptr()),
            ..Default::default()
        };
        // SAFETY: every pointer in `c` points into a buffer that outlives the call.
        unsafe { CredWriteW(&c, 0) }.expect("raw CredWriteW");
    }

    fn failed<T: std::fmt::Debug>(r: mt_platform::Result<T>) -> String {
        match r {
            Err(PlatformError::Failed(m)) => m,
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    pub fn round_trip() {
        let _turn = turn();
        let name = "MT_RUST_TEST_DELETE_ME";
        let _c = Cleanup::new(&[name]);
        let s = WinKeyStore;
        s.put(name, "sk-test-123").unwrap();
        assert_eq!(s.get(name).unwrap().as_deref(), Some("sk-test-123"));
        s.put(name, "").unwrap();
        assert_eq!(s.get(name).unwrap(), None);
        assert_eq!(raw_read(name), None);
        // deleting a key that is not there is not an error
        s.put(name, "").unwrap();
    }

    pub fn entry_shape() {
        let _turn = turn();
        let name = "MT_RUST_TEST_DELETE_ME_SHAPE";
        let value = "sk-test-khoá-giả-Tiếng-Việt-đặc-biệt";
        let _c = Cleanup::new(&[name]);
        WinKeyStore.put(name, value).unwrap();
        let raw = raw_read(name).expect("the entry exists");
        assert_eq!(
            raw,
            Raw {
                flags: 0,
                kind: 1,
                target: format!("MeetingTranslator/{name}"),
                comment: None,
                blob: value.as_bytes().to_vec(),
                persist: 2,
                attributes: 0,
                alias: None,
                user: Some(name.to_string()),
            }
        );
        // writing again replaces the value, as Python's put does
        WinKeyStore.put(name, "sk-test-456").unwrap();
        assert_eq!(raw_read(name).unwrap().blob, b"sk-test-456");
    }

    pub fn reads_python_entry() {
        let _turn = turn();
        let (name, empty, missing) = (
            "MT_RUST_TEST_DELETE_ME_PY",
            "MT_RUST_TEST_DELETE_ME_EMPTY",
            "MT_RUST_TEST_DELETE_ME_MISSING",
        );
        let _c = Cleanup::new(&[name, empty, missing]);
        let value = "sk-test-giá-trị-giả-🔑";
        raw_write_like_python(name, value.as_bytes());
        raw_write_like_python(empty, b"");
        assert_eq!(WinKeyStore.get(name).unwrap().as_deref(), Some(value));
        assert_eq!(WinKeyStore.get(empty).unwrap(), None);
        assert_eq!(WinKeyStore.get(missing).unwrap(), None);
    }

    pub fn failures() {
        let _turn = turn();
        let (long, bad, nul_base) = (
            "MT_RUST_TEST_DELETE_ME_LONG",
            "MT_RUST_TEST_DELETE_ME_BADUTF8",
            "MT_RUST_TEST_DELETE_ME_NUL",
        );
        let _c = Cleanup::new(&[long, bad, nul_base]);

        // over the store's 2560-byte limit: CredWrite fails, in Python's words, without the value
        let value = format!("sk-test-{}", "q".repeat(3000));
        let msg = failed(WinKeyStore.put(long, &value));
        assert!(msg.starts_with("CredWrite failed ("), "{msg}");
        assert!(msg.ends_with(')'), "{msg}");
        assert!(!msg.contains("qqqq") && !msg.contains("sk-test"), "{msg}");
        assert_eq!(raw_read(long), None);

        // a blob that is not UTF-8: an error naming the key, never the bytes
        raw_write_like_python(bad, &[0x73, 0x6b, 0xff, 0xfe, 0x41, 0x42]);
        let msg = failed(WinKeyStore.get(bad));
        assert!(msg.contains(bad), "{msg}");
        for leak in ["sk", "AB", "255", "ff", "\u{FFFD}"] {
            assert!(!msg.contains(leak), "{leak:?} in {msg}");
        }

        // a name with NUL is refused before anything is read, written or deleted
        let with_nul = format!("{nul_base}\0X");
        raw_write_like_python(nul_base, b"sk-test-kept");
        assert!(!failed(WinKeyStore.put(&with_nul, "sk-test-nul")).is_empty());
        assert!(!failed(WinKeyStore.put(&with_nul, "")).is_empty());
        assert!(!failed(WinKeyStore.get(&with_nul)).is_empty());
        assert_eq!(raw_read(nul_base).unwrap().blob, b"sk-test-kept");

        assert_eq!(format!("{:?}", WinKeyStore), "WinKeyStore");
    }
}

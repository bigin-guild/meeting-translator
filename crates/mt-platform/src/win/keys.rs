use std::ptr::null_mut;
use std::sync::{Mutex, MutexGuard};

use windows::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW,
    CredWriteW,
};
use windows::core::{PCWSTR, PWSTR};

use super::failed;
use crate::{KeyStore, PREFIX, Result};

/// Keys in Windows Credential Manager, in the entries `mt/keystore.py` reads and writes.
#[derive(Clone, Copy, Debug, Default)]
pub struct WinKeyStore;

// NUL-terminated UTF-16; a NUL inside would end the name early and touch another entry, as ctypes refuses it.
fn wide(s: &str) -> Result<Vec<u16>> {
    if s.contains('\0') {
        return Err(failed("key name contains NUL"));
    }
    Ok(s.encode_utf16().chain([0]).collect())
}

fn target(name: &str) -> Result<Vec<u16>> {
    wide(&format!("{PREFIX}{name}"))
}

// The code `GetLastError` gave, as Python's message shows it.
fn last_error(e: &windows::core::Error) -> u32 {
    let h = e.code().0 as u32;
    if h & 0xFFFF_0000 == 0x8007_0000 {
        h & 0xFFFF
    } else {
        h
    }
}

// Frees what CredReadW returned on every path out of `get`.
struct Read(*mut CREDENTIALW);

impl Drop for Read {
    fn drop(&mut self) {
        // SAFETY: the pointer came from a successful CredReadW and is freed once.
        unsafe { CredFree(self.0 as *const _) };
    }
}

// Credential Manager can lose an entry written while another thread of the process writes or deletes one, so
// every call takes turns. Another process (the Python app) is not covered.
static TURN: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

impl KeyStore for WinKeyStore {
    // As Python: a missing entry, and any other read failure, is no key.
    fn get(&self, name: &str) -> Result<Option<String>> {
        let target = target(name)?;
        let _turn = turn();
        let mut p: *mut CREDENTIALW = null_mut();
        // SAFETY: `target` is NUL-terminated and outlives the call; `p` is owned by `Read` once set.
        let read = unsafe { CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut p) };
        if read.is_err() || p.is_null() {
            return Ok(None);
        }
        let cred = Read(p);
        // SAFETY: CredReadW succeeded, so `cred.0` points to a valid CREDENTIALW until CredFree.
        let c = unsafe { &*cred.0 };
        if c.CredentialBlobSize == 0 || c.CredentialBlob.is_null() {
            return Ok(None);
        }
        // SAFETY: the blob holds `CredentialBlobSize` bytes until CredFree.
        let blob =
            unsafe { std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize) };
        match std::str::from_utf8(blob) {
            Ok(value) => Ok(Some(value.to_owned())),
            Err(_) => Err(failed(format!(
                "{PREFIX}{name}: the stored value is not UTF-8"
            ))),
        }
    }

    fn put(&self, name: &str, value: &str) -> Result<()> {
        let mut target = target(name)?;
        let _turn = turn();
        if value.is_empty() {
            // SAFETY: `target` is NUL-terminated and outlives the call. A missing entry is not an error.
            let _ = unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None) };
            return Ok(());
        }
        let mut user = wide(name)?;
        let size =
            u32::try_from(value.len()).map_err(|_| failed("CredWrite failed (value too long)"))?;
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_mut_ptr()),
            CredentialBlobSize: size,
            // CredWriteW only reads the blob.
            CredentialBlob: value.as_ptr().cast_mut(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: PWSTR(user.as_mut_ptr()),
            ..Default::default()
        };
        // SAFETY: every pointer in `cred` points into a buffer that outlives the call.
        unsafe { CredWriteW(&cred, 0) }
            .map_err(|e| failed(format!("CredWrite failed ({})", last_error(&e))))
    }
}

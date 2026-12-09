use mt_core::proxy::{InternetSettings, RegValue};
use windows::Win32::Foundation::ERROR_MORE_DATA;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_DWORD, REG_EXPAND_SZ, REG_MULTI_SZ, REG_QWORD,
    REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
};
use windows::core::{HSTRING, w};

use crate::ProxySettings;

/// The current user's Internet Settings, opened with query rights only: nothing here writes to the registry.
#[derive(Clone, Copy, Debug, Default)]
pub struct WinProxySettings;

impl ProxySettings for WinProxySettings {
    fn internet_settings(&self) -> Option<InternetSettings> {
        let mut key = HKEY::default();
        // SAFETY: a constant subkey and a valid out pointer; the key is closed below.
        let opened = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings"),
                Some(0),
                KEY_QUERY_VALUE,
                &mut key,
            )
        };
        if opened.is_err() {
            return None;
        }
        let settings = InternetSettings {
            proxy_enable: value(key, "ProxyEnable"),
            proxy_server: value(key, "ProxyServer"),
            proxy_override: value(key, "ProxyOverride"),
        };
        // SAFETY: `key` was opened above and is not used after this.
        let _ = unsafe { RegCloseKey(key) };
        Some(settings)
    }
}

// One value as `winreg.QueryValueEx` types it; `None` when it is missing or cannot be read.
fn value(key: HKEY, name: &str) -> Option<RegValue> {
    let name = HSTRING::from(name);
    let mut kind = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    // SAFETY: a size query: no data buffer, valid out pointers.
    unsafe { RegQueryValueExW(key, &name, None, Some(&mut kind), None, Some(&mut size)) }
        .ok()
        .ok()?;
    // The value can grow between the two calls: asked again with the size the failed call gave, as winreg does.
    let mut read_data = None;
    for _ in 0..8 {
        let mut data = vec![0u8; size as usize];
        // SAFETY: `data` holds `size` bytes, as `size` tells the call.
        let read = unsafe {
            RegQueryValueExW(
                key,
                &name,
                None,
                Some(&mut kind),
                Some(data.as_mut_ptr()),
                Some(&mut size),
            )
        };
        if read == ERROR_MORE_DATA {
            continue;
        }
        read.ok().ok()?;
        data.truncate(size as usize);
        read_data = Some(data);
        break;
    }
    let data = read_data?;
    Some(match kind {
        REG_DWORD => {
            let mut b = [0u8; 4];
            let n = data.len().min(4);
            b[..n].copy_from_slice(&data[..n]);
            RegValue::Dword(u32::from_le_bytes(b))
        }
        REG_QWORD => {
            let mut b = [0u8; 8];
            let n = data.len().min(8);
            b[..n].copy_from_slice(&data[..n]);
            RegValue::Qword(u64::from_le_bytes(b))
        }
        REG_SZ | REG_EXPAND_SZ => {
            let wide = utf16(&data);
            let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
            RegValue::Sz(String::from_utf16_lossy(&wide[..end]))
        }
        REG_MULTI_SZ => RegValue::MultiSz(
            utf16(&data)
                .split(|&c| c == 0)
                .take_while(|s| !s.is_empty())
                .map(String::from_utf16_lossy)
                .collect(),
        ),
        _ => RegValue::Binary(data),
    })
}

fn utf16(data: &[u8]) -> Vec<u16> {
    data.as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect()
}

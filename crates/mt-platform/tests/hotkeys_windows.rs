//! `PTT_KEYS`, and `WinHotkeys` on the real Win32 hotkey and key-state calls. Only combinations no keyboard has are
//! registered, every registration is stopped or dropped before its test ends, and no input is injected.

use mt_platform::{PTT_KEYS, VK_LCONTROL, VK_RCONTROL};

#[test]
fn ptt_keys_match_python() {
    assert_eq!(
        PTT_KEYS,
        [
            ("RCTRL", "Ctrl phải", 0xA3),
            ("RALT", "Alt phải", 0xA5),
            ("F8", "F8", 0x77),
            ("F9", "F9", 0x78),
            ("PAUSE", "Pause", 0x13),
            ("XBUTTON1", "Nút chuột bên (lùi)", 0x05),
            ("XBUTTON2", "Nút chuột bên (tiến)", 0x06),
        ]
    );
    assert_eq!((VK_LCONTROL, VK_RCONTROL), (0xA2, 0xA3));
}

#[cfg(windows)]
mod windows {
    use std::time::{Duration, Instant};

    use mt_core::hotkeys::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};
    use mt_platform::{Callback, HotkeyRegistration, Hotkeys, PTT_KEYS, WinHotkeys};

    fn noop() -> Callback {
        Box::new(|| {})
    }

    fn register(specs: &[&str]) -> Box<dyn HotkeyRegistration> {
        WinHotkeys
            .register(specs.iter().map(|s| (s.to_string(), noop())).collect())
            .expect("the hotkey thread started")
    }

    #[test]
    fn register_again_after_stop_twenty_times() {
        let spec = "Ctrl+Alt+Shift+F24"; // a combination no keyboard has
        for round in 0..20 {
            let mut h = register(&[spec]);
            assert!(h.failed().is_empty(), "round {round}: {:?}", h.failed());
            h.stop();
        }
    }

    #[test]
    fn taken_repeated_and_bad_specs_are_reported() {
        const HELD: &str = "Ctrl+Alt+Shift+F23";
        const FREE: &str = "Ctrl+Alt+Shift+F22";
        let holder = register(&[HELD]);
        assert!(holder.failed().is_empty(), "{:?}", holder.failed());

        let mut second = register(&[FREE, HELD, "Ctrl+Nope", FREE]);
        assert_eq!(second.failed(), [HELD, "Ctrl+Nope", FREE]);
        second.stop();

        let mut nothing = register(&[HELD, ""]);
        assert_eq!(nothing.failed(), [HELD, ""]);
        let t = Instant::now();
        nothing.stop();
        assert!(
            t.elapsed() < Duration::from_millis(500),
            "a registration with nothing registered waited {:?} to stop",
            t.elapsed()
        );

        drop(holder);
        let mut again = register(&[HELD]);
        assert!(again.failed().is_empty(), "{:?}", again.failed());
        again.stop();
    }

    #[test]
    fn dropping_a_registration_unregisters() {
        let spec = "Ctrl+Alt+Shift+F21";
        drop(register(&[spec]));
        let mut again = register(&[spec]);
        assert!(again.failed().is_empty(), "{:?}", again.failed());
        again.stop();
    }

    #[test]
    fn key_state_reads_without_error() {
        for name in ["", "rctrl", "LCTRL", "F10", "Ctrl"] {
            assert!(
                !WinHotkeys.key_down(name).unwrap(),
                "{name:?} is no PTT key"
            );
        }
        for (name, _, _) in PTT_KEYS {
            WinHotkeys.key_down(name).unwrap();
        }
        assert!(!WinHotkeys::vk_down(0x87), "VK_F24 is on no keyboard");
        for vk in [0x100, 0xFFFF, u32::MAX] {
            assert!(!WinHotkeys::vk_down(vk), "{vk:#x} is no key");
        }
        let all = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_WIN;
        assert_eq!(WinHotkeys::mods_down() & !all, 0);
    }
}

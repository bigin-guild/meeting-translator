# 2026-12-04-m-hotkey-register
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-hotkey-register.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 8 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: ad29590
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: ad29590 tree 064d8a8e9e5607f26e0903b6bd705676edabb9b8
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline, because one Windows module and its tests fit one session

## Handoff
- Python source: mt/winutil.py:166-290 at tag python-baseline-2026-12-03 (PTT_KEYS, vk_down, key_down, mods_down, Hotkeys); unchanged on main
- Split: C29b is the mt-platform half; parsing is mt_core::hotkeys (C29a, PR #32)
- Unit tests of the thread live in src/win/hotkeys_tests.rs (#[path]) so the test lock does not lock the implementation file
- Rule 15: tests register only Ctrl+Alt+Shift+F21..F24, stop every registration, inject no input

## Tasks
1. **PTT_KEYS and VK consts, exports** — AC-001
   - Files: `crates/mt-platform/src/hotkeys.rs`, `crates/mt-platform/src/lib.rs`
2. **WinHotkeys: register thread, stop, key state** — AC-002 AC-003 AC-004 AC-005 AC-006 AC-007
   - Files: `crates/mt-platform/src/win.rs`, `crates/mt-platform/src/win/hotkeys.rs`, `crates/mt-platform/src/win/hotkeys_tests.rs`, `crates/mt-platform/tests/hotkeys_windows.rs`, `crates/mt-platform/Cargo.toml`
3. **Parity map row of test_hotkey_specs** — AC-002
   - Files: `docs/parity/python-tests.md`

## Public Surface
- export `mt_platform::WinHotkeys` — AC-002
- export `mt_platform::PTT_KEYS` — AC-001
- export `mt_platform::VK_LCONTROL/VK_RCONTROL` — AC-001
- dependency `windows features Win32_System_Threading, Win32_UI_Input_KeyboardAndMouse, Win32_UI_WindowsAndMessaging` — AC-002

## Test lock
- `crates/mt-platform/src/win/hotkeys_tests.rs` sha256:e4f097ef3e789d58e9bdd4a233f1b4a6c72530042f9a2a942aa8be050dc5feab
- `crates/mt-platform/tests/hotkeys_windows.rs` sha256:0c2ce514e67b3bc84311e1cbcb87b502902ea6c51cbf8b4975dec8b4f3c6324d

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-04 Stage 3: fail — round 1: F1 medium bug (refused callbacks dropped before ready), F2, F7 low bugs
- 2026-12-04 F1 red: tests/hotkeys_review.rs refused_callbacks_are_dropped_after_register_returns failed before the fix (panicked at line 47, 1.02 s)
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass — round 2 PASS (no high); R2-1 medium and low bugs R2-2..R2-5, R2-7 fixed now, test first, closed by verify
- 2026-12-04 R2-1 red: tests/hotkeys_review.rs a_slow_refused_callback_does_not_hold_up_stop failed before the fix (stop waited 1 s)
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 test-change crates/mt-platform/tests/hotkeys_windows.rs What: cargo fmt rewrapped one assert after the red step. Why: lint (cargo fmt --check) requires it; no assertion changed. Effect: none
- 2026-12-04 crates/mt-platform/tests/hotkeys_review.rs What: new test file for review finding F1 (refused callbacks dropped after register returns). Why: round 1 fix, test first; the locked AC test files stay untouched. Effect: one more Windows test, no AC change

## Open questions
-

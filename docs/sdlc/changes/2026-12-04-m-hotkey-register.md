# C29b · Windows global hotkeys and held-key state in `mt-platform` (`WinHotkeys`)

## Why

**Request (verbatim):** Port phần đăng ký phím tắt toàn cục và đọc trạng thái phím giữ của mt/winutil.py sang crates/mt-platform (trait `Hotkeys`, cài cho Windows), dùng phần phân tích chuỗi phím đã có ở mt_core::hotkeys (C29a, PR #32). Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C29 và mục "Quy tắc chung"; constitution mục IV (kiểm trùng trước khi đăng ký); mã F-53.
Phạm vi: `vk_down`, `key_down` (với `PTT_KEYS`), `mods_down`, lớp `Hotkeys` (đăng ký với MOD_NOREPEAT, báo phím bị chiếm, dừng).
Bằng chứng: ca `test_hotkey_specs` có mặt (gồm vòng đăng ký lại); kiểm tay có ghi lại: đăng ký, báo trùng, giữ phím và nhả phím.
Ngoài phạm vi: cửa sổ xuyên chuột, DPI, `TtkMonitorGuard` (giao diện).

The translate hotkeys and the push-to-talk key (F-53, F-11; `meeting-translator-spec@5e57783:product/feature-inventory.md`) need a Windows implementation of the `Hotkeys` trait that C23 defined: register global hotkeys from their specs (parsed by `mt_core::hotkeys::parse_hotkey`, C29a), report the ones another app or Windows already holds, unregister on stop so registering them again right after works, and tell whether a push-to-talk key or any key is held while another app has focus. Behaviour is `mt/winutil.py` at tag `python-baseline-2026-12-03` (unchanged on `main`), lines 166–290. Evidence: behaviour tests on the real Win32 calls (tier `test` of `meeting-translator-spec@5e57783:architecture/parity.md`) plus the manual checks, which this unattended run leaves "chưa làm" (rule 15).

**The user's words:** None asked (unattended run; "Quyết định trước" and the code settle every choice below).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| `WinHotkeys` (unit struct, `cfg(windows)`) implements the existing `Hotkeys` trait; the trait is unchanged | Adding `vk_down`/`mods_down` to the trait | C23 took the trait's signatures from what the session calls; `vk_down` and `mods_down` are called only by the Tk window (`app.py` 385, 2814: hotkey capture and the Ctrl-click check), so they are associated functions `WinHotkeys::vk_down(vk)` and `WinHotkeys::mods_down()`, not trait methods every fake must carry |
| `PTT_KEYS` (name, label, virtual-key code, Python's order), `VK_LCONTROL`, `VK_RCONTROL` are platform-free consts in `mt_platform`'s `hotkeys` module and exported | Windows-only consts; moving them to mt-core | The settings screen lists the PTT labels on every platform; the values are the Python table's verbatim (rule 5) |
| One thread per registration (`hotkeys`), as Python: it registers each spec with `RegisterHotKey(NULL, i, mods \| MOD_NOREPEAT, vk)` (ids 1, 2, … in binding order), reports, then pumps `GetMessageW`; on exit it unregisters what it registered | A shared hotkey thread | `RegisterHotKey(NULL, …)` binds to the calling thread's queue; Python's shape keeps stop-and-register-again independent per registration |
| A spec `parse_hotkey` refuses, or one `RegisterHotKey` refuses (another app, Windows, or an earlier binding in the same list), goes to `failed()`, in binding order; its callback never runs | Returning an error | Python's `failed` list; the app turns it into its conflict message (constitution IV: the conflict is known before the hotkey is relied on) |
| The thread calls `PeekMessageW(PM_NOREMOVE)` before it reports ready | Relying on `RegisterHotKey` to create the queue | With every spec failed no USER call made a queue, and `PostThreadMessageW(WM_QUIT)` from `stop` would fail; the queue must exist before anyone can post to it |
| `register` waits for the thread's report without a timeout | Python's `ready.wait(2)` | Registering never blocks; a thread that dies before reporting is an error (`PlatformError::Failed`), not an empty `failed` list |
| `stop` posts `WM_QUIT` and waits up to 1 s for the thread to unregister, skipping the wait when called from the hotkey thread itself (a callback stopping its own registration); dropping a registration stops it | Unbounded join | Python's `join(1.0)` and its current-thread check; a callback that blocks cannot hang the caller |
| A panicking callback is caught (`catch_unwind`), logged as `[hotkey] <message>` on stderr, and the thread keeps serving | Letting the panic end the thread | Python: "never kill the hotkey thread" |
| `key_down(name)`: `false` for a name not in `PTT_KEYS`, else the key's `GetAsyncKeyState` high bit; `vk_down` the same for any code (a code past `i32` is `false`); `mods_down` reads 0x11, 0x12, 0x10, 0x5B/0x5C as Python | | Python's functions verbatim |
| `windows` gains features `Win32_UI_Input_KeyboardAndMouse`, `Win32_UI_WindowsAndMessaging`, `Win32_System_Threading` | A new crate | `windows` is in Q5 and already a dependency (C25); no new crate |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** `PTT_KEYS` holds Python's seven push-to-talk keys in Python's order with their labels and virtual-key codes (`RCTRL` "Ctrl phải" 0xA3 … `XBUTTON2` "Nút chuột bên (tiến)" 0x06), and `VK_LCONTROL`/`VK_RCONTROL` are 0xA2/0xA3.
- **AC-002** (`test_hotkey_specs`' register-again loop) Registering `Ctrl+Alt+Shift+F24` and stopping it, twenty times in a row, reports no failed spec each time.
- **AC-003** While one registration holds a hotkey, a second registration of it lists that spec in `failed()` and registers its other specs; within one list, a repeated spec and a spec that does not parse are listed too, in binding order; a registration whose every spec failed stops at once (its thread still gets the stop); once the holder stops, the hotkey registers again.
- **AC-004** Dropping a registration without calling `stop` unregisters its hotkeys: registering them again right after reports nothing failed.
- **AC-005** A hotkey message for a registered binding runs that binding's callback on the hotkey thread; a callback that panics is logged and the next hotkey message still runs its callback; a failed binding's callback never runs.
- **AC-006** A callback that stops its own registration returns, and the registration's thread ends.
- **AC-007** `key_down` of a name not in `PTT_KEYS` is `false`; `vk_down` of `VK_F24` (no keyboard has it) and of codes past the key range is `false`; `mods_down` returns only `MOD_CONTROL`, `MOD_ALT`, `MOD_SHIFT`, `MOD_WIN` bits; `key_down` of every PTT name answers without error.
- **AC-008** Manual (rule 15): on a real Windows desktop, a registered hotkey runs its action while another app has focus; a hotkey another app holds is reported; holding and releasing each PTT key (Ctrl phải, Alt phải, F8, F9, Pause, both side mouse buttons) flips `key_down` while another app has focus.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-platform/tests/hotkeys_windows.rs › ptt_keys_match_python | `cargo test -p mt-platform --test hotkeys_windows ptt_keys_match_python` |
| AC-002 | crates/mt-platform/tests/hotkeys_windows.rs › register_again_after_stop_twenty_times | `cargo test -p mt-platform --test hotkeys_windows register_again_after_stop_twenty_times` |
| AC-003 | crates/mt-platform/tests/hotkeys_windows.rs › taken_repeated_and_bad_specs_are_reported | `cargo test -p mt-platform --test hotkeys_windows taken_repeated_and_bad_specs_are_reported` |
| AC-004 | crates/mt-platform/tests/hotkeys_windows.rs › dropping_a_registration_unregisters | `cargo test -p mt-platform --test hotkeys_windows dropping_a_registration_unregisters` |
| AC-005 | crates/mt-platform/src/win/hotkeys_tests.rs › hotkey_message_runs_its_callback_and_survives_a_panic | `cargo test -p mt-platform --lib hotkey_message_runs_its_callback_and_survives_a_panic` |
| AC-006 | crates/mt-platform/src/win/hotkeys_tests.rs › callback_stopping_its_own_registration_returns | `cargo test -p mt-platform --lib callback_stopping_its_own_registration_returns` |
| AC-007 | crates/mt-platform/tests/hotkeys_windows.rs › key_state_reads_without_error | `cargo test -p mt-platform --test hotkeys_windows key_state_reads_without_error` |
| AC-008 | manual | Needs a person at a Windows desktop pressing and holding keys; tests must not inject input (rule 15). Unattended run: chưa làm |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crate is not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: only `windows` crate features of `mt-platform` change; nothing of the Python app or build.bat
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- No test leaves a global hotkey registered: every registration a test makes is stopped or dropped before the test ends, and the tests use only combinations no keyboard has (`Ctrl+Alt+Shift+F21` to `Ctrl+Alt+Shift+F24`) so no real key press of the user's is taken while they run.
- Tests never inject input (`SendInput`, `keybd_event`) or change a system setting (rule 15).
- `mt/**`, `app.py`, `main.py` stay as they are; the `Hotkeys` trait, `NotSupported` and `FakeHotkeys` keep their behaviour.
- `mt_core::hotkeys` and its golden are not touched.

## Failure modes

- Concurrent use: `stop` from the hotkey thread itself (a callback) must not wait on itself → AC-006.
- A callback that panics → AC-005.
- Every spec failing (no queue made by `RegisterHotKey`) → `stop` still ends the thread → AC-003 (the second registration of a held key with only failed specs is stopped and the test ends).

## Out of scope

- Click-through windows, DPI, `TtkMonitorGuard`, `hide_ttk_monitor` (UI).
- `MODIFIER_VKS` and the Tk hotkey capture of `app.py` (UI).
- The app-level conflict check `hotkey_conflict` of `app.py` (UI/session wiring, later changes).

## Review

- **Recommended and chosen:** code, because `## Public Surface` is not `- none` (new exports `WinHotkeys`, `PTT_KEYS`, `VK_LCONTROL`, `VK_RCONTROL`; `windows` features); chosen by the trigger list (low risk, not asked). Security and UI did not fire (risk low, no path in `areas.sensitive` or `areas.ui`).
- **Verdicts:** built-in `code-review high --max-findings all`, round 1 → `.sdlc/.work/findings/2026-12-04-m-hotkey-register/code-reviewer-r1.md` → FAIL — F1 (medium, bug), F2, F7 (low, bug); F3–F6, F8 low, not bugs. Round 2 (closing check) → `code-reviewer-r2.md` → PASS — no high; R2-1 (medium, bug), R2-2–R2-5, R2-7 (low, bug) fixed after the round, test first, closed by verify; R2-6, R2-8, R2-9 low.
- **Fixed:**
  - F1 + R2-1 + R2-3 (one class: a callback dropped on the hotkey thread while someone waits on that thread): the callbacks of refused bindings were dropped before `register` returned (F1), then, after the first fix, before the message loop, so a slow drop held up `stop` for its full second with the keys still registered (R2-1) and a panicking drop ended the thread after `register` returned Ok (R2-3). Now every callback, registered or refused, is dropped only after the keys are unregistered and `stop`'s waiter answered. Proven by `crates/mt-platform/tests/hotkeys_review.rs › refused_callbacks_are_dropped_after_register_returns` and `› a_slow_refused_callback_does_not_hold_up_stop`, each seen failing before its fix.
  - R2-2: a thread that dies before reporting is no longer joined by `register` (its bindings may still be unwinding on it).
  - F2 + R2-4: a failed `PostThreadMessageW(WM_QUIT)` is said once on stderr (`[hotkey] …, its hotkeys stay registered`) and `stop` returns without waiting for a signal that cannot come.
  - R2-5: `stop` posts nothing when the thread has already ended (its id may belong to another thread by then).
  - F7, R2-7: trait docs: `failed()` also lists specs that do not parse; `stop` waits up to a bound and not from its own callback.
  - F8: the parity row of `test_hotkey_specs` names both crates and tiers. R2-8, R2-9: the review test uses F21/F22 and its module doc says what it checks.
- **Tickets:**
  - F3 (Q8, kept as Python): `stop` gives up after 1 s (`join(1.0)`) when a callback runs long, and returns with the keys still registered, unreported.
  - F4: a callback that stops its registration and registers the same specs again from the hotkey thread gets them all as failed; the session wiring must re-register off the hotkey thread (Python routes callbacks through the UI thread).
  - F5: a panicking callback is logged twice (the default panic hook, then `[hotkey] <message>`); Python prints only the second.
  - F6 (Q8): `vk_down` passes codes 0x100…`i32::MAX` to `GetAsyncKeyState` as Python does; this machine answers `false` for 0x100 and 0xFFFF.
  - R2-6: `FakeHotkeys` (C23) does not refuse unparsable specs, which `WinHotkeys` lists in `failed()`.
- **Drift and manual checks:**
  - Deviation (test-change): `cargo fmt` rewrapped one assert of `tests/hotkeys_windows.rs` after the red step; `verify.py red --at ad29590` showed AC-001–AC-004, AC-007 still fail without the feature.
  - Deviation: new test file `crates/mt-platform/tests/hotkeys_review.rs` for the review fixes (the locked AC test files stay untouched).
  - AC-008 (manual, rule 15): register a hotkey and use it while another app has focus; a hotkey another app holds reported; hold and release each PTT key while another app has focus: **chưa làm**. F-53 is "đạt một phần" until done.

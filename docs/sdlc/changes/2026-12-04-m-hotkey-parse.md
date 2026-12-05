# C29a · Port the hotkey spec parsing of `mt/winutil.py` to `mt_core::hotkeys`, with goldens

## Why

**Request (verbatim):** Port phần phím tắt của mt/winutil.py: phân tích chuỗi phím sang crates/mt-core với golden, đăng ký phím toàn cục và đọc trạng thái phím giữ sang crates/mt-platform (trait `Hotkeys`). Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C29 và mục "Quy tắc chung"; constitution mục IV (kiểm trùng trước khi đăng ký); mã F-53.
Phạm vi: `parse_hotkey`, `hotkey_spec`, `hotkey_problem`, `vk_down`, `key_down`, `mods_down`, lớp `Hotkeys`.
Bằng chứng: golden cho ba hàm phân tích trên danh sách chuỗi phím hợp lệ và không hợp lệ; ca `test_hotkey_specs` có mặt; kiểm tay có ghi lại: đăng ký, báo trùng, giữ phím và nhả phím.
Lưu ý: hai nửa nằm ở hai crate; nếu sdlc xếp là hai bề mặt thì tách thành hai change, nửa mt-core trước.
Ngoài phạm vi: cửa sổ xuyên chuột, DPI, `TtkMonitorGuard` (giao diện).

Global hotkeys are typed by the user ("Ctrl+Alt+Y", "F8") and checked before they are saved or registered (F-53, `meeting-translator-spec@5e57783:product/feature-inventory.md`). The settings screen and the Rust session need the same reading of a hotkey string, the same label written back, and the same refusal message as `mt/winutil.py` at tag `python-baseline-2026-12-03` (unchanged on `main`). Evidence is tier 1 (`meeting-translator-spec@5e57783:architecture/parity.md`).

**This change is the mt-core half only (C29a).** The request spans two crates whose halves ship on their own: the parsing is platform-free, while registering (`Hotkeys`, `RegisterHotKey`), `vk_down`, `key_down` and `mods_down` are Windows calls in `crates/mt-platform`. sdlc's "one intent per change" rule splits a request half of which could ship on its own, and the handoff says to split with mt-core first. The mt-platform half is **C29b**, a change of its own (it will use `parse_hotkey` from here, and owns the register-twice loop and the manual checks of `test_hotkey_specs`).

**The user's words:** None asked (unattended run; the handoff's "Lưu ý" settles the split).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Split C29 into C29a (mt-core, this change) and C29b (mt-platform) | One change over both crates | One intent per change; the handoff's note asks for mt-core first when split |
| `parse_hotkey(&str) -> Result<(u32, u32), HotkeyError>`; `HotkeyError` (`Empty`, `UnknownModifier(String)`, `UnknownKey(String)`) displays Python's `ValueError` text exactly | Returning `Option` | `Hotkeys` (C29b) and the settings need to tell a bad spec from a taken one; the golden records the message |
| `hotkey_spec(mods: u32, vk: u32) -> String`, `""` for a key a hotkey cannot use | `i64` or `Option<String>` | Win32 `RegisterHotKey` takes `UINT` for both; Python returns `""`; the golden refuses negative or wider ints |
| `hotkey_problem(&str) -> Option<&'static str>` with Python's two Vietnamese messages verbatim | Error enum | The text is what the user sees; rule 5 (constants as at the tag) |
| Parts split on `+` and stripped with `text::strip` (Python whitespace) | `trim()` | U+001C–U+001F; cases `py-space-*` |
| Modifier compared with `to_lowercase`, key with `to_uppercase` (`str`, full mapping) | ASCII-only case folding | Python's `str.lower`/`upper` map `ı` to `I` and `ſ` to `S`; the names are ASCII, so only mappings that land on ASCII matter and those are the same in Unicode 15 and Rust's tables (cases `dotless-i-upper`, `long-s-upper`, `long-s-modifier`) |
| Tables (`MOD_NAMES`, `VK`, `KEY_LABEL`, `SOLO_KEYS`) are private const arrays in Python's order; only `MOD_ALT`, `MOD_CONTROL`, `MOD_SHIFT`, `MOD_WIN` are exported | Exporting the tables | Every entry is pinned through the golden (one parse case per key name, one spec case per key code); C29b needs the flags |
| No new crate | | `serde_json` (already a dev need of mt-core) reads the golden |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given `tests/golden/hotkeys.json`, when `cargo test` runs, then `parse_hotkey` of every recorded string gives Python's `(mods, vk)` or Python's error message, `hotkey_spec` of each parsed pair gives Python's label (and that label parses back to the same pair), and `hotkey_problem` gives Python's message or none.
- **AC-002** Given the golden, when `cargo test` runs, then `hotkey_spec` of every recorded `(mods, vk)` pair gives Python's string, `""` for a key code no hotkey can use.
- **AC-003** Given the corpus, when `python tests/golden_test.py` runs, then `tests/golden/hotkeys.json` matches what `mt/winutil.py` produces now, case by case.
- **AC-004** A drifted case (a parsed code, an error message, a problem text, a label) or a case missing on either side is reported by its id.
- **AC-005** Regenerating under the recorded baseline only adds cases; a moved output needs a new label.
- **AC-006** A parse case whose input is not a string, and a spec case whose input is not a pair of integers from 0 to 0xFFFFFFFF (bools, negatives, wider ints, wrong length), are refused.
- **AC-007** The corpus holds every `parse_hotkey`, `hotkey_spec` and `hotkey_problem` call of `test_hotkey_specs`, every key name of the table in a parse case, every key code in a spec case, and the edges: empty parts, a repeated modifier, an unknown modifier and key, a modifier as the key, Python-only whitespace, case mapping to ASCII (`ı`, `ſ`), extra bits in `mods`, and both `hotkey_problem` messages.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-core/tests/golden_hotkeys.rs › parse_matches_python_golden | `cargo test -p mt-core --test golden_hotkeys parse_matches_python_golden` |
| AC-002 | crates/mt-core/tests/golden_hotkeys.rs › spec_matches_python_golden | `cargo test -p mt-core --test golden_hotkeys spec_matches_python_golden` |
| AC-003 | tests/golden_test.py › test_hotkeys_golden_matches_python | `python tests/golden_test.py` |
| AC-004 | tests/golden_test.py › test_hotkeys_drifted_golden_names_the_case | `python tests/golden_test.py` |
| AC-005 | tests/golden_test.py › test_hotkeys_regenerating_only_adds_cases | `python tests/golden_test.py` |
| AC-006 | tests/golden_test.py › test_hotkeys_bad_corpus_is_refused | `python tests/golden_test.py` |
| AC-007 | tests/golden_test.py › test_hotkeys_corpus_covers_the_python_test_and_edges | `python tests/golden_test.py` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crate is not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- `mt/**`, `app.py`, `main.py` and the Python tests in `tests/app_test.py` stay as they are (handoff rule 1).
- The recorded outputs of every other golden file do not change.
- `crates/mt-platform` (its `Hotkeys` trait and fake) is not touched; that is C29b.

## Out of scope

- C29b: `Hotkeys` for Windows (register, report a taken key, stop), `vk_down`, `key_down`, `mods_down`, `PTT_KEYS`, `MOD_NOREPEAT`, the register-twice loop of `test_hotkey_specs`, and the manual checks (register, a taken key reported, hold and release).
- Click-through windows, DPI, `TtkMonitorGuard` (UI).
- `MODIFIER_VKS` (used only by the Tk hotkey capture in `app.py`).

## Review

- **Recommended and chosen:** code, because `## Public Surface` is not `- none` (new `mt_core::hotkeys` exports); chosen by the trigger list (low risk, not asked). Security and UI did not fire (risk low, no path in `areas.sensitive` or `areas.ui`).
- **Verdicts:** built-in `code-review high --max-findings all`, round 1 → `.sdlc/.work/findings/2026-12-04-m-hotkey-parse/code-reviewer-r1.md` → FAIL — F1 (high, bug), F2 (low); round 2 (closing check) → `code-reviewer-r2.md` → PASS — four nits, none a bug.
- **Fixed:**
  - F1 (high): `vk_of` added `VK_F1 - 1 + n` before its range check, so `parse_hotkey("F4294967295")` (any F-number from 4294967185) panicked with an add overflow in debug and test builds where Python raises `ValueError("unknown key: …")`. Fixed for the class (arithmetic on a number from the user): F1–F24 are now matched by name and nothing typed is parsed into a number. Proven by `golden_hotkeys.rs › parse_matches_python_golden`, which panicked on the new cases before the fix.
  - F2 (low): five parse cases (`f-u32-max`, `f-past-u32`, `f-near-u32-max`, `f-first-overflow`, `f-plus-sign`) added to the corpus (golden only gained cases) and a guard in `test_hotkeys_corpus_covers_the_python_test_and_edges`.
  - Round 2 nits fixed in passing: `name_of` checks the F-range before its arithmetic (R2-1); `hotkey_problem` returns the not-a-key message instead of an `expect` if the two key tables ever drift apart (R2-2); private items use `//` comments (R2-4).
- **Tickets:**
  - R2-3: the F-number coverage guard asks for a number ≥ 0xFFFFFFFF rather than the first one that overflowed (4294967185); the corpus holds both.
  - C29b, the mt-platform half of C29, is still to do: `Hotkeys` for Windows (register with `MOD_NOREPEAT`, report a taken key, stop and unregister), `vk_down`, `key_down` with `PTT_KEYS`, `mods_down`, the register-twice loop of `test_hotkey_specs`, and its manual checks.
- **Drift and manual checks:**
  - Deviation: AC-001/AC-002 were recorded red with the module stubbed by `todo!()` and `tests/golden/hotkeys.json` not yet written, so the Rust tests first failed on the missing golden.
  - Deviation (test-change): `tests/golden_test.py` gained the F-number guard after round 1; `verify.py red --at 0a4ae3d` showed AC-003–AC-007 still fail without the feature.
  - Verify after round 1's fix: run 1 failed only at `test_passthrough` (known flaky, clock granularity), run 2 passed.
  - Recurring defect filed: arithmetic on a parsed user number before its range check (`docs/sdlc/recurring-defects.md`).
  - Manual checks: none in this change. The manual checks the handoff names for C29 (register, a taken key reported, hold and release) belong to C29b: chưa làm.

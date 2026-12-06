# C26 · Windows `KeyStore` on Credential Manager, reading and writing the Python app's keys

## Why

**Request (verbatim):** Cài đặt `KeyStore` cho Windows Credential Manager trong crates/mt-platform, tương thích với key bản Python đã lưu. Vùng nhạy cảm (bí mật): plan cần product lead duyệt. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C26 và mục "Quy tắc chung"; knowledge/decisions/2026-12-credential-storage.md; .claude/rules/sensitive.md; constitution mục III; mã F-52.
Phạm vi: mt/keystore.py: `get`, `put`, `load_into_env` (chỉ điền khi biến môi trường còn trống, nên `.env` được ưu tiên), tiền tố `MeetingTranslator/`.
Bằng chứng: key bản Python ghi thì bản Rust đọc được và ngược lại, kiểm trên máy thật với một mục thử có giá trị giả rồi xóa; ca `test_keystore` có mặt; test tự động dùng bản giả.
Không bao giờ: in, log hay ghi key ra file, test, ảnh chụp; đọc `.env` thật khi làm việc.
Dừng và hỏi: chọn `keyring` hay gọi thẳng API (tên mục phải trùng bản Python); mọi thay đổi về nơi lưu.

F-52 (`meeting-translator-spec@5e57783:product/feature-inventory.md`): API keys live in the operating system's secret store, and a `.env` wins over it. The Rust core already has the `KeyStore` trait, `NotSupported` and `FakeKeyStore` (C23, `crates/mt-platform/src/keys.rs`, `fake/keys.rs`); this change adds the real Windows implementation and the start-up loading, so the future Tauri app finds the keys users already saved with the Python app (`app.py` `save_keys`), and the Python app finds keys the Rust app saves, while both ship side by side. Behaviour comes from `mt/keystore.py` at tag `python-baseline-2026-12-03` (unchanged on `main`); the storage rule is [credential storage](../../../knowledge/decisions/2026-12-credential-storage.md) and constitution III.

Sensitive (secrets), so risk is high and the plan waits for the product lead's approval (handoff `dot-a2.md` D5: this run stops at the plan; nothing is built).

**The user's words:** None asked (unattended A2 run). The two "Dừng và hỏi" of the request and two more choices found while reading are listed under **Questions for the product lead**, each with the proposed answer the plan is written on.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| **(Q-1, proposed)** Call the Win32 API directly: `CredReadW`, `CredWriteW`, `CredDeleteW`, `CredFree` from the `windows` crate already in `mt-platform` (Q5), adding only its feature `Win32_Security_Credentials` | The `keyring` crate (in Q5 and in `kien-truc-dich.md`'s library table) | The entry must be byte-for-byte what `mt/keystore.py` writes. `keyring` 3.x on Windows, as documented (to be confirmed if it is chosen), stores `set_password` as UTF-16 (Python writes UTF-8), names the target `user.service` unless built with `new_with_target`, and persists as `CRED_PERSIST_ENTERPRISE` (Python: `LOCAL_MACHINE`); matching Python means bypassing most of it through `set_secret`/`new_with_target`, for a crate the workspace does not have yet. Direct calls are about 80 lines, mirror the Python's `ctypes` code line for line, and add no crate. `keyring` stays the candidate for macOS Keychain (phase 3), where there is no Python format to match |
| **(Q-2, proposed)** Storage does not change: target `MeetingTranslator/<NAME>`, `CRED_TYPE_GENERIC` (1), `CRED_PERSIST_LOCAL_MACHINE` (2), `UserName` = `<NAME>`, blob = the value's UTF-8 bytes with no terminator, no comment, no attributes, no alias | Any other prefix, type, persistence or encoding | "Mọi thay đổi về nơi lưu" needs the product lead; none is proposed. Same fields = both apps read each other's keys and the user sees one entry per key in Credential Manager |
| **(Q-3, proposed)** `get` keeps Python's results: the entry missing **or any other `CredReadW` failure** → `Ok(None)` (Python returns `""`); an entry with an empty blob → `Ok(None)`; a blob that is not UTF-8 → `Err(Failed)` naming the key, never its bytes (Python raises `UnicodeDecodeError`) | Mapping only `ERROR_NOT_FOUND` to `None` and every other failure to `Err` | Handoff Q8: the port keeps Python's behaviour and files a ticket. Ticket: a locked or broken store looks like "no key" in both apps |
| `put(name, "")` deletes the entry and ignores the delete's result, as Python does (deleting a missing key is not an error); a failing `CredWriteW` → `Err(Failed("CredWrite failed (<code>)"))`, Python's words, with the code from `GetLastError` | Reporting a failed delete | Same as Python; the error text never holds the value |
| A key name containing NUL → `Err(Failed)` and nothing is read, written or deleted | Truncating the name at the NUL | Python's `ctypes` refuses it (`ValueError: embedded null character`); truncating could touch another entry |
| `load_into_env(store, is_set, set)` in `mt_platform` takes the environment as two closures: for each of `KEYS` in order, if `is_set(name)` is false, read the store and, when it holds a non-empty value, `set(name, value)`. The first `get` error stops the loop and is returned (keys before it are already filled), as Python's raise does | Calling `std::env::set_var` inside the crate | In edition 2024 `set_var` is `unsafe` (other threads may read the environment); the caller (the Tauri app at start-up, before any thread, as `app.py` `load_env` does) owns that `unsafe`. Closures keep the library safe and let tests run without touching the process environment. `is_set` is "present and non-empty", Python's `not os.environ.get(k)` |
| `PREFIX = "MeetingTranslator/"` and `KEYS` (the six names, in Python's order) are public constants in `mt_platform` | Strings inside the Windows module only | `load_into_env` is platform-neutral and the future settings screen lists the same names |
| The Windows type is `WinKeyStore` (unit struct, `Send + Sync`, `Debug` prints only its name), exported under `cfg(windows)` like `WinHotkeys`; other platforms keep `NotSupported` (C23) | A constructor taking the prefix | One store, one prefix; a test cannot point it elsewhere, so tests use their own key names under the same prefix (below) |
| `CredFree` is always called through a guard that frees on drop, including when the blob is not UTF-8; the blob is copied once into the returned `String` | Freeing by hand on each path | No leak on the error path; no second copy of the secret |
| **(Q-4, proposed)** The Windows test writes and deletes **fake** entries in the real Credential Manager, named `MeetingTranslator/MT_RUST_TEST_DELETE_ME*` with values like `sk-test-123`, removed by a drop guard even when an assertion fails; it is skipped (with a printed reason) off Windows. Everything else (`load_into_env`, the trait's contract) runs on `FakeKeyStore` | Fake only, or the Windows test marked `#[ignore]` | The request wants `test_keystore`'s case present, and that case is a real-store round trip (`tests/app_test.py:1462`, run by every `test` already). Distinct names from Python's `TEST_KEY_DELETE_ME` so the two suites never race. No test reads any of the six real key names |
| Python ↔ Rust interop is proven in two layers: (1) automated, by layout: the Rust test reads back raw what `WinKeyStore::put` wrote and checks every field against Python's `put`, and writes an entry raw with Python's fields and checks `WinKeyStore::get` reads it; (2) manual, on Danh's machine, with the real Python module and a fake value (AC-009) | Calling Python from `cargo test` | Handoff rule 2: `cargo test` never calls Python |

**Proposals not asked for:** Zeroing the secret's memory after use (`zeroize`): dropped, Python does not, and the crate is outside Q5. A secret wrapper type with a redacting `Debug`: dropped here, A2-3 (SEC-001) owns key types in `mt-engine`; `load_into_env` hands values straight to the caller's closure and keeps none.

### Questions for the product lead

Each is a "Dừng và hỏi" of the request or a choice found while reading. The plan is written on the proposed answer; approving the plan approves these answers unless one is changed.

1. **`keyring` or the API directly?** Proposed: the API directly through `windows` (Decisions, Q-1). The entry name is exactly Python's in both cases.
2. **Change where keys are stored?** Proposed: no change at all (Q-2).
3. **A store that fails to read (not "missing")**: keep Python's "treat as no key" (Q-3, proposed, with a ticket), or report it as an error?
4. **The automated Windows test touches the real Credential Manager** with fake entries under `MeetingTranslator/MT_RUST_TEST_DELETE_ME*`, deleted at the end, as Python's `test_keystore` already does on every run (Q-4, proposed), or keep it out of the suite (`#[ignore]`, run by hand)?

**Answered 2026-12-06:** the product lead (Danh) approved the plan through the approval hook (`.sdlc/.work/approvals.json`, 2026-12-06T03:28:06Z), which accepts every proposed answer above: Q-1 the Win32 API directly through `windows` (no `keyring`), Q-2 no change to where or how keys are stored, Q-3 a read failure is handled as Python does (`None`, with a ticket), Q-4 the Windows test writes fake `MeetingTranslator/MT_RUST_TEST_DELETE_ME*` entries in the real Credential Manager and deletes them after.

## Acceptance criteria

- **AC-001** (`test_keystore`'s case) On Windows, `WinKeyStore::put("MT_RUST_TEST_DELETE_ME", "sk-test-123")` then `get` returns `Some("sk-test-123")`; `put(name, "")` deletes it and `get` returns `None`; `put(name, "")` on a missing name returns `Ok(())`.
- **AC-002** The entry `put` writes has Python's shape, read back raw with `CredReadW`: target `MeetingTranslator/<name>`, type generic (1), persistence local machine (2), user name `<name>`, blob equal to the value's UTF-8 bytes (a Vietnamese fake value with diacritics included), no comment.
- **AC-003** An entry written raw with exactly the fields of Python's `put` (a non-ASCII fake value) is returned unchanged by `WinKeyStore::get`; a missing name returns `None`; an entry with an empty blob returns `None`.
- **AC-004** No failure shows the value: `put` of a fake value longer than the store's 2560-byte limit fails with `CredWrite failed (<code>)` and the error does not contain the value; an entry whose blob is not UTF-8 makes `get` fail with an error naming the key and not containing the blob; a name containing NUL fails and writes nothing; `format!("{:?}", WinKeyStore)` contains no value.
- **AC-005** `PREFIX` is `MeetingTranslator/` and `KEYS` is `SONIOX_API_KEY`, `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY`, `DEEPSEEK_API_KEY`, `OPENROUTER_API_KEY`, in that order.
- **AC-006** `load_into_env` with a `FakeKeyStore` fills a variable that is missing or empty from the store, leaves a variable that is already set (the `.env` one) unchanged without reading the store for it, and sets nothing for a key the store does not hold.
- **AC-007** When the store fails for one key, `load_into_env` returns that error (with no value in it), the keys before it are filled and the keys after it are not touched.
- **AC-008** `NotSupported` still refuses `get` and `put`, and `load_into_env` over `NotSupported` returns the `Unsupported("KeyStore")` error at the first key that is not set.
- **AC-009** (manual, on the product lead's machine, fake values only) A key written by `mt.keystore.put` is read by the Rust `get`, a key written by the Rust `put` is read by `mt.keystore.get`, a key deleted by either is gone for both; the test entries are deleted afterwards and Credential Manager shows no `MeetingTranslator/MT_*TEST*` entry.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-platform/tests/keystore_windows.rs › put_get_delete_round_trip_like_python_test_keystore | `cargo test -p mt-platform --test keystore_windows` |
| AC-002 | crates/mt-platform/tests/keystore_windows.rs › put_writes_the_python_entry_shape | `cargo test -p mt-platform --test keystore_windows` |
| AC-003 | crates/mt-platform/tests/keystore_windows.rs › get_reads_an_entry_written_like_python | `cargo test -p mt-platform --test keystore_windows` |
| AC-004 | crates/mt-platform/tests/keystore_windows.rs › failures_never_show_the_value | `cargo test -p mt-platform --test keystore_windows` |
| AC-005 | crates/mt-platform/tests/keys_env.rs › prefix_and_key_names_match_python | `cargo test -p mt-platform --test keys_env` |
| AC-006 | crates/mt-platform/tests/keys_env.rs › load_into_env_fills_only_missing_or_empty_variables | `cargo test -p mt-platform --test keys_env` |
| AC-007 | crates/mt-platform/tests/keys_env.rs › load_into_env_stops_at_the_first_failing_key | `cargo test -p mt-platform --test keys_env` |
| AC-008 | crates/mt-platform/tests/keys_env.rs › load_into_env_over_not_supported_is_refused | `cargo test -p mt-platform --test keys_env` |
| AC-009 | manual | Needs the Python app's `mt.keystore` on the same machine, and `cargo test` never calls Python (handoff rule 2). Owed to the product lead (wave B, Q7); steps go in `## Review` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: no app calls the Rust store yet (Out of scope); the Python app is unchanged
- [x] Screenshots of every window a UI change touches — n/a: no UI change
- [x] build.bat still builds when dependencies, imports or assets change — n/a: build.bat packages the Python app; only a `windows` crate feature was added to a Rust crate it does not build
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- No key value is printed, logged, put in an error, a `Debug` output, a panic message, a file or a screenshot. Tests use fake values only (`sk-test-…`, fake Vietnamese strings).
- No test or tool reads the real `.env`, or reads, writes or deletes an entry for any of the six real key names; tests touch only `MeetingTranslator/MT_RUST_TEST_DELETE_ME*` and leave none behind, even when they fail.
- An entry written by either app is read unchanged by the other (same target, type, persistence, user name, UTF-8 blob).
- A variable already set (from `.env`) always wins; `load_into_env` never writes, rewrites or deletes a stored entry.
- `mt/**`, `app.py`, `main.py` and the Python tests stay as they are; no other `mt-platform` behaviour changes.
- No crate outside Q5; only one feature is added to `windows`.

## Failure modes

- Secrets reaching output → AC-004, AC-007, must-never-break line 1.
- Untrusted data read back (an entry another tool wrote: empty, not UTF-8, oversize) → AC-003, AC-004.
- A test crashing mid-way leaving a fake entry → drop guard, must-never-break line 2.
- Both apps writing the same key at once → `CredWriteW` replaces the entry atomically; last write wins, as between two Python runs today. No AC.
- Non-Windows build → `NotSupported` (C23), AC-008.
- Crash mid-write → the OS writes the entry atomically; nothing of ours is half-written. No AC.

## Out of scope

- Calling `load_into_env` from any app: `main.py` never reads the store (only `app.py` does), so `mt-cli` keeps reading `.env` only; the Tauri app wires it later.
- The key entry screen (`app.py` `save_keys`) and its messages: UI change.
- macOS Keychain (phase 3); the A2-3 secret types; deleting keys on uninstall; any migration of stored keys.

## Review

- **Recommended and chosen:** security (Risk: high, secrets) and code (`## Public Surface` not empty, Risk: high); chosen by the recommendation (unattended A2 run, not asked; `state.py log`).
- **Verdicts:** round 1: security → `.sdlc/.work/findings/2026-12-05-m-keystore-windows/security-r1.md` → FAIL — S-001; code (built-in `code-review high --max-findings all`) → `code-reviewer-r1.md` → FAIL — CR-1, CR-5. Round 2 (closing check): security → `security-r2.md` → PASS; code → `code-reviewer-r2.md` → PASS (six lows: CR2-5 a bug, fixed; the rest tickets or already done).
- **Fixed:**
  - S-001 (high): a stored value with NUL (what Credential Manager's own dialog writes: UTF-16LE, valid UTF-8) would reach the caller's `set_var`, which panics with the value in its message. `load_into_env` now returns `Failed("MeetingTranslator/<NAME>: the stored value contains NUL")` without calling `set`, as Python raises at that key. Test: `keystore_review.rs › load_into_env_refuses_a_value_with_nul`.
  - CR-1 / S-002 (high, data loss): Credential Manager lost an entry written while another thread wrote or deleted one (the parallel AC tests failed 1 run in 50; the 8-thread test 1 run in 3). A process-wide lock now wraps every Cred call in `WinKeyStore`. Test: `keystore_review.rs › win_key_store_keeps_every_entry_written_from_several_threads`.
  - CR-5 (medium): the credential decision said an app already calls `load_into_env`; reworded as the intended contract.
  - CR2-5 (low): the new test file's module doc named the review round; reworded.
- **Tickets:**
  - Q-3 parity (CR-2, CR2-1..3): any `CredReadW` failure reads as "no key", any `CredDeleteW` failure as deleted, and `load_into_env` stops at the first bad entry, so a locked store or one bad entry leaves later keys unloaded. All as Python does; revisit together.
  - CR-3: over `NotSupported`, `load_into_env` returns `Unsupported` unless all six variables are set (AC-008); the future caller must treat that as "no store", not a start-up failure.
  - S-003: the lock covers one process only; the Python and Rust apps saving different keys at the same moment may still lose one. Needs a two-process probe.
  - S-004: `WinKeyStore::get` returns a value with NUL to any caller; only `load_into_env` refuses it. A future caller (the key screen) must check too.
- **Drift and manual checks:** Deviations: Base moved from f0aae22 to b9f697f after the branch merged `origin/main` (coordinator asks Danh); `keys_env.rs` reformatted by `cargo fmt` (no assertion changed); `keystore_windows.rs` tests take turns through a mutex (the lost-write behaviour above; no assertion changed), both re-shown red at b9f697f; new `keystore_review.rs` with the round-1 fixes. AC-009 (manual) is **not done, owed** to the product lead in wave B: write a fake key with `mt.keystore.put`, read it with the Rust `get`, and the reverse, delete from each side, then confirm no `MeetingTranslator/MT_*TEST*` entry is left. Both reviews checked by reading that the entry fields match `mt/keystore.py` line for line, and AC-002/AC-003 check them against the real store.
- **Security:** S-001 fixed, S-002 fixed (as CR-1), S-003 and S-004 tickets; no value appears in any error, `Debug` output or panic of the crate; no new crate (one `windows` feature, `Win32_Security_Credentials`); no dependency audit tool installed (`cargo audit` absent), and no crate was added, so none ran. Tests touch only fake `MT_RUST_TEST_DELETE_ME*` entries and delete them through drop guards.
- **Lessons filed:** [credential storage decision](../../../knowledge/decisions/2026-12-credential-storage.md) (Rust store, lock, test entries); two lines in [recurring defects](../recurring-defects.md).

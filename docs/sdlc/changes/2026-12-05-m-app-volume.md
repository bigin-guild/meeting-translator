# C27 · Windows per-app volume (`AppVolume`) in `mt-platform`, with its restore file

## Why

**Request (verbatim):** Cài đặt `AppVolume` cho Windows trong crates/mt-platform: đọc và đặt âm lượng từng app trong Volume Mixer, có file khôi phục. Vùng nhạy cảm (đổi thiết lập âm thanh của app khác): plan cần product lead duyệt. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C27 và mục "Quy tắc chung"; constitution mục IV; .claude/rules/audio.md; mã F-26.
Phạm vi: mt/volume.py: `sessions`, `capture_sessions`, `peaks`, `app_levels`, `app_pids`, `raise_own`, `OriginalVolume` (apply, restore, recover, ghi backup trước mỗi lần đổi).
Bằng chứng: `test_original_volume_logic` chuyển thành test Rust trên bản giả; `test_original_volume`, `test_mixer_peaks`, `test_mixer_levels_on_the_way` skip khi thiếu phần cứng; kiểm tay có ghi lại: giảm rồi trả lại; tắt tiến trình giữa chừng rồi mở lại thì âm lượng được khôi phục.
File backup: theo Quyết định trước Q6.
Ngoài phạm vi: khi nào giảm tiếng gốc (phiên, C35).

F-26 ("Giảm tiếng gốc của app họp khi giọng dịch đọc; trả lại khi dừng hoặc sau khi crash"): the session (C35, `mt-engine::session::original`) already decides *when* to turn the meeting app down, through C23's `AppVolume` trait, but only `FakeVolume` and `NotSupported` implement it, so the Rust core cannot yet touch a real Volume Mixer. This change is the Windows implementation, ported from `mt/volume.py` at tag `python-baseline-2026-12-03` (unchanged since), so C28 (`AppRouter`, which reuses `sessions`/`capture_sessions`) and the session on real devices can follow. It changes other programs' system-wide settings and Windows remembers them per program across restarts, so constitution IV applies in full: every change is recorded in the restore file before it is made, and replayed after a crash. Rules: `meeting-translator-spec@5e57783:handoff/loi-rust.md` "Quy tắc chung" (1, 2, 5, 9, 10, 11, 15) and "Quyết định trước" Q5, Q6, Q7, Q8; constitution IV; `.claude/rules/audio.md`.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| **Split logic from COM.** `mt_platform::volume` gets `OriginalVolume` (the per-program bookkeeping of `volume.OriginalVolume`: `saved` exe -> [original, [levels we set]], `level`, `own_exe`, the backup path) driven through a small `Mixer` trait (list sessions as (pid, volume), set one session's volume, list processes). Two implementations: the Windows one (COM, below) and `fake::FakeMixer`, which behaves like Windows (each program remembers the volume it last had; a new session of it starts there), exactly the fake mixer of `test_original_volume_logic`. Pure helpers next to it: `app_pids(procs, exe)`, the `raise_own` and `app_levels` rules over a `Mixer` | Testing the logic only through COM; rebuilding `FakeVolume` | The logic is where the past bugs were (compounding 0.3 -> 0.09 -> 0.027, user changes overwritten); the fake must reproduce Windows' per-program memory to show them. Two implementations justify the trait (constitution V) |
| `FakeVolume` (C23, used by the session tests of C33–C36) stays as it is | Re-basing it on `OriginalVolume<FakeMixer>` | Its simplified rules are what the merged session tests assert; changing it is outside this change. Ticket: re-base it once this lands, so session tests run the real logic |
| **Q6: the backup file is Python's.** Same path, `%APPDATA%\MeetingTranslator\volume_restore.json` (else `<home>\MeetingTranslator\…`, as `settings.path().parent`), same schema: a JSON object `{"<exe lower-case>": [<original>, [<level we set>, …]]}`, where a set level may be the string `"any"`; deleted when nothing is lowered. Read side as Python's `recover`: the old format `{"<pid>": <volume>}` (pid of a running process -> its exe, `"any"`), malformed JSON, a non-object, or a bad entry are skipped, never an error | A Rust-only file or format | Q6: while both versions exist, whichever crashed, the other puts the volumes back. JSON values (not bytes) are what both readers see: Rust writes compact JSON with `serde_json`, Python `json.dumps` spacing; both parse either |
| **Backup before each change (Dừng và hỏi 1, proposed).** Before the first `set` that lowers a program not yet saved, or sets a level not yet in its list, the file is rewritten with the new entry; a program is dropped from the file only after it was put back (end of the pass, as Python). If the file cannot be written, nothing is lowered in that pass and `apply` returns `Failed("không ghi được file khôi phục âm lượng: <path>: <error>")` (the session shows it as "Không chỉnh được âm lượng giọng gốc: …"); putting volumes back never waits on the file | Python's order: `_write_backup()` once after the loop, its `OSError` swallowed | Python writes *after* lowering and ignores a failed write, so a crash between the two, or a full or read-only `%APPDATA%`, leaves Teams quiet with no record. The request says "ghi backup trước mỗi lần đổi" and constitution IV says MUST; Q8 (keep Python's behaviour) is for behaviour users see, and this changes only what a crash leaves behind. Needs Danh's yes (point 1) |
| **Atomic write (Dừng và hỏi 2, proposed).** Write `volume_restore.json.tmp` in the same folder, then rename over the file; create the folder if missing | Python's `write_text` in place | A kill mid-write in place leaves half a JSON object, which both readers treat as empty: the record is lost exactly when needed. The rename keeps the old or the new file whole; Python reads the result unchanged and ignores the `.tmp` |
| Own program never lowered: our pid, and every session whose exe is `own_exe` (default: this process's exe file name, lower-case), as Python's `own_exe`/`mine` | | Windows would hand a lowered level to our next start (Python: every source run is `python.exe`) |
| Constants and rules kept (rule 5): `SAME = 0.005`, `level >= 0.999` means "not lowered", levels clamped to 0..1 on set, the early return when `level >= 0.999` and nothing is saved, put back only sessions at a level we set (or `"any"`), a program seen and put back is dropped, one not seen stays pending | Tidying them | Rule 5 and Q8 |
| **COM on a helper thread.** `WinVolume` does each call on a short-lived thread in the multithreaded apartment (`on_com_thread`, as `Wasapi`); `matches` (a `&dyn Fn`, not `Send`) is evaluated on the caller's thread over the running pids from the ToolHelp snapshot (`processes()`, as Python's `names`), and the matched set goes to the COM thread | Initializing COM on the caller's thread | A UI thread must stay single-threaded; Python's `com_init` rule. The snapshot-then-apply order is Python's (`names` is taken once per `apply`); a session that starts in between is caught on the next pass (every 2 s) |
| `sessions()` / `capture_sessions()` are `pub(crate)` in `win/mixer.rs` (every active render / capture endpoint, optionally one endpoint id; pid 0 skipped; a device or session that fails is skipped, as Python's `except OSError`) for C28 to reuse; `peaks()` is the max `IAudioMeterInformation::GetPeakValue` per pid over every render endpoint | A public export | Only this crate uses them; C28 lives here too |
| `app_levels(device, exes)` resolves `device` as `approute.endpoint_id` does (exact name, else the first active output whose name contains it, ignoring case); an unknown device is `Failed("không thấy thiết bị phát “<name>”")`, which `cable_level_notes` already ignores | The fake's three-tier `find` | Python at the tag |
| `WinVolume::raise_own() -> Option<f64>` (associated fn, no state) is what the session's `RaiseOwn` closure calls | A method on the stateful mixer | `Relay` calls it from its own thread; Python's `raise_own` has no state |
| Dependencies (Q5): `serde_json` moves from `[dev-dependencies]` to `[dependencies]` (read and write the backup); the existing `windows` crate gains features `Win32_Media_Audio_Endpoints` (`IAudioMeterInformation`) and `Win32_System_Com` (`CoCreateInstance`, `CoTaskMemFree`). No new crate | `serde` derive; `wasapi`'s session API | `serde_json::Value` is enough for a two-level schema. `wasapi` 0.28 only reaches its own stream's session, not other apps' |
| **Hardware tests and the a2/rule-15 ban (Dừng và hỏi 3, proposed).** Read-only Windows tests (`peaks`, `app_levels`, `raise_own` returning without error, listing from several threads) run wherever there is an output device. The two that need sound or change a volume use a child copy of the test binary playing into **VB-Cable only** (never the speakers; recurring defect "hardware test that sends real sound somewhere"): `test_mixer_peaks`'s port skips without a cable; `test_original_volume`'s port changes only that child's session and also skips unless `MT_TEST_MIXER=1` is set, and always runs `recover` in its cleanup | Running the volume test whenever a cable is there (Python) | Rule 15 and the A2 rules forbid an automatic test changing a volume of the machine, and Windows keeps the child exe's level. The opt-in makes it a recorded manual step in đợt B. Needs Danh's yes (point 2) |
| Python and Rust running at the same time share one restore file (Dừng và hỏi 4, proposed: not supported, no lock) | A lock file or a second file | Q6 wants one file. Two live instances would each rewrite or delete the other's entries; during the parity period only Danh runs both. Recorded as a risk; revisit if the Rust app ships while Python is still installed |
| **Danh's approval (2026-12-06, plan dialog).** Dừng và hỏi 1–4 take the proposals above: backup written before each change and nothing lowered when it cannot be written (a departure from Python under Q8, since it changes only what a crash leaves behind); `volume_restore.json` written to a `.tmp` and renamed (Q6); `FakeMixer` for every automatic test; the real-mixer test opt-in; one shared file, no lock | Building before the approval | Rule 10 and constitution IV: changing other apps' audio settings needs the product lead |
| Golden for the file (tier 1): a new generator `tests/golden/volume_golden.py` runs Python's `OriginalVolume` against the same Windows-like fake mixer on fictional scenarios and records each backup file it wrote, each mixer state after `recover`, and the files of older formats; the Rust test reads them | Hand-written fixtures | Rule 2: proof that Rust reads what Python wrote and writes what Python reads, without calling Python from `cargo test` |

## Acceptance criteria

- **AC-001** (`test_original_volume_logic`, part 1) On the Windows-like fake mixer, lowering Teams to 30 % and then a new Teams session starting keeps both at 30 % of the original through repeated passes (never 9 %), and `restore` puts both back to 100 % with nothing pending.
- **AC-002** A program whose sessions all closed while lowered stays pending after `restore`; when it starts again (at the lowered level Windows remembered) the next `restore` puts it back to its original and it is no longer pending.
- **AC-003** Our own process and every session of our own exe are never lowered; only matching sessions are lowered (Teams' WebView2, not Outlook's, same exe); a level the user changed while lowered is left as the user set it on `restore`, and the program is dropped.
- **AC-004** The backup holds a program, with its original and the target, before any of its sessions is lowered (checked by the fake mixer at the moment of each set); the file is deleted only once nothing is lowered or pending.
- **AC-005** When the backup cannot be written, `apply` lowers nothing and returns the file error; putting volumes back still works. A write never leaves a partial file (the previous or the new content, whole).
- **AC-006** `recover` on a new instance puts back what a previous instance left lowered and deletes the file; it also handles the old `{"<pid>": <volume>}` format (a running pid's program put back from any level) and `"any"` entries, and treats a malformed or non-object file as nothing to restore, without error.
- **AC-007** (Q6) For every golden scenario, Rust reads the backup Python wrote and ends with the mixer volumes and file presence Python's `recover` gave; and the file Rust writes for the same scenario is equal, as a JSON value, to Python's.
- **AC-008** (`test_mixer_levels_on_the_way`, platform part) `raise_own` sets every session of our pid to 100 % and returns the lowest level it had (other programs untouched), and returns `None` when all were at 100 %; `app_levels` gives each listed exe's lowest level on one device only.
- **AC-009** `app_pids` returns every pid in the process trees of an exe (name ignoring case, children of children), and terminates on a cycle in parent links.
- **AC-010** On Windows with an output device: `WinVolume`'s `peaks`, `app_levels` (an unknown device fails with Python's message) and `raise_own` return without error from several threads at once; `test_mixer_peaks`: a child playing a tone into VB-Cable shows a peak above 0.05 (skip without an output device or a cable).
- **AC-011** (`test_original_volume`) On Windows with VB-Cable and `MT_TEST_MIXER=1`: a child playing into the cable is lowered to 25 % of its start level, the backup exists, a new instance's `recover` brings it back within 0.01 and deletes the file (skip otherwise; cleanup always recovers).
- **AC-012** (manual, đợt B) On Danh's machine with Teams or Chrome playing: lower then put back; kill the Rust process while lowered, start it again, the volume comes back; and across versions (Python crashes, Rust recovers, and the reverse). Recorded "chưa làm" until done (rule 15, Q7).

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-platform/tests/original_volume.rs › new_session_of_a_lowered_app_does_not_compound | `cargo test -p mt-platform --test original_volume new_session_of_a_lowered_app_does_not_compound` |
| AC-002 | crates/mt-platform/tests/original_volume.rs › closed_while_lowered_is_put_back_when_it_returns | `cargo test -p mt-platform --test original_volume closed_while_lowered_is_put_back_when_it_returns` |
| AC-003 | crates/mt-platform/tests/original_volume.rs › own_unmatched_and_user_changed_sessions_are_left_alone | `cargo test -p mt-platform --test original_volume own_unmatched_and_user_changed_sessions_are_left_alone` |
| AC-004 | crates/mt-platform/tests/original_volume.rs › backup_is_written_before_each_change | `cargo test -p mt-platform --test original_volume backup_is_written_before_each_change` |
| AC-005 | crates/mt-platform/tests/original_volume.rs › no_backup_no_change | `cargo test -p mt-platform --test original_volume no_backup_no_change` |
| AC-006 | crates/mt-platform/tests/original_volume.rs › recover_after_a_crash_and_old_formats | `cargo test -p mt-platform --test original_volume recover_after_a_crash_and_old_formats` |
| AC-007 | crates/mt-platform/tests/golden_volume.rs › backup_file_matches_python_golden | `cargo test -p mt-platform --test golden_volume backup_file_matches_python_golden` |
| AC-008 | crates/mt-platform/tests/original_volume.rs › raise_own_and_app_levels | `cargo test -p mt-platform --test original_volume raise_own_and_app_levels` |
| AC-009 | crates/mt-platform/tests/original_volume.rs › app_pids_walks_the_process_tree | `cargo test -p mt-platform --test original_volume app_pids_walks_the_process_tree` |
| AC-010 | crates/mt-platform/tests/mixer_windows.rs › mixer_reads_from_many_threads | `cargo test -p mt-platform --test mixer_windows mixer_reads_from_many_threads` |
| AC-010 | crates/mt-platform/tests/mixer_windows.rs › peaks_see_a_tone_in_the_cable | `cargo test -p mt-platform --test mixer_windows peaks_see_a_tone_in_the_cable` |
| AC-011 | crates/mt-platform/tests/mixer_windows.rs › real_mixer_lowers_and_recovers | `cargo test -p mt-platform --test mixer_windows real_mixer_lowers_and_recovers` |
| AC-012 | manual | Changes a real app's volume on Danh's machine; needs a person listening and Teams/Chrome. Run unattended, so "chưa làm" (rule 15, Q7) |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: nothing user-visible; `WinVolume` is not wired into `mt-cli` or a session yet (out of scope)
- [x] Screenshots of every window a UI change touches — n/a: no UI
- [x] build.bat still builds when dependencies, imports or assets change — n/a: build.bat builds the Python app only (no cargo); no new crate, Cargo.lock unchanged
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- `app.py`, `main.py` and every file under `mt/` stay as they are (rule 1); the Python app still recovers from a `volume_restore.json` the Rust side wrote, and the reverse (Q6).
- Our own process, and our own exe, are never turned down.
- A volume the user changed while the meeting was lowered is never overwritten when putting back.
- Every program lowered is in the restore file before its volume changes, and stays there until it has been put back; a crash at any moment leaves a whole file.
- Automatic tests never change a mixer volume unless `MT_TEST_MIXER=1` is set, and never play sound to the speakers (only into VB-Cable, or silence).
- `FakeVolume`, the session's behaviour and its merged tests, and every recorded golden output stay unchanged (the new golden only adds a module).

## Failure modes

- Crash or kill mid-write: atomic rename (AC-005); kill between backup and lowering: the backup already has it (AC-004); kill while lowered: next start's `recover` (AC-006, AC-011, AC-012).
- `%APPDATA%` missing or read-only: folder created; still unwritable, nothing lowered and the error shown (AC-005).
- Persisted data from another version or corrupt: old pid format, `"any"`, malformed JSON, wrong types (AC-006, AC-007).
- A device or session vanishing during enumeration: skipped, the rest continue (Python's `except OSError`).
- Concurrent use: the session thread and the relay's `raise_own` call COM from different threads, each on its own helper thread (AC-010). Two app instances sharing the file: not supported (Decisions).

## Out of scope

- When to turn the meeting down (the session, C35, merged); wiring `WinVolume` into `mt-cli` or a session on real devices.
- Moving apps between devices (`AppRouter`, C28), which will reuse `sessions`/`capture_sessions`.
- Re-basing `FakeVolume` on `OriginalVolume` (ticket).
- macOS (phase 3).

## Review

**What fired:** Security (`Risk: high`) and Code (`## Public Surface` not none, `Risk: high`, a crash mid-write in the failure modes). High-risk M run unattended: the recommendation was taken (`state.py log`). UI did not fire.

**Round 1.**
- Security (`sdlc:code-reviewer`, opus): FAIL on S-02. S-01 (high, unconfirmed: no fsync before the rename, so a power cut could leave an empty file), S-02 (medium bug: in `real_mixer_lowers_and_recovers` an `expect` between apply and recover could skip the recovery AC-011 requires), S-03 and S-04 (low).
- Code (built-in `code-review high --max-findings all`, my ratings): CR-1 **high** (a pass refused because the file could not be written still reported the new `level()`, so the capture gain would amplify about 3x), CR-2 **high** (after a refusal, a lowered program could be dropped from the list and the file: its original lost, breaks "stays there until it has been put back"), CR-3 medium not a bug, CR-4 low not a bug, CR-5 low bug (`FakeMixer` did not leave pid 0 out).
- Fixed, test first (`tests/original_volume_review.rs`): CR-1, a refused pass keeps the previous level; CR-2, a matched session skipped by a refusal keeps its program listed; CR-5, the fake drops pid 0; S-01, `File::create`, `write_all`, `sync_all`, then rename (no test can cut the power: fixed by reading); S-02, a `Cleanup` drop guard always recovers, kills the child and removes the folder (test-change deviation, red again at Base).

**Round 2 (closing check).** Security PASS (one new medium, S-05, unconfirmed: a pass refused partway leaves `level()` behind). Code PASS: CR2-2 (= S-05, medium bug), CR2-6 (low bug: the tone child's stdout closed early), the rest not bugs. Both fixed test first and closed by verify: each pass now computes every program and level it will set and writes the restore file once before any volume changes, so a refused write refuses the whole pass (`a_pass_writes_every_program_it_lowers_before_the_first_change`); the child's output is drained on a thread.

**Tickets.**
- CR2-1: an entry whose levels hold `"any"` (written after an old-format file left a program pending) is dropped by `recover`, in Python too (`float("any")`; golden `any-in-new-format`, `old-format-not-seen`). Kept for parity (Q6, Q8); Danh to decide whether both versions read it as "any level".
- CR-3: `app_levels` resolves the device as Python's `approute.endpoint_id` (exact, then the first containing it), not `device::best_match`.
- CR-4/CR2-4: `app_levels` compares exe names case-sensitively as Python; `FakeVolume` ignores case. Align when `FakeVolume` is re-based on `OriginalVolume` (with the ticket in Decisions).
- CR2-7: originals are kept per exe, while Windows remembers per program per device (Python has the same limitation).
- S-03: `recover` reads the whole file and is quadratic in its entries; S-04: a file that exists but cannot be read is treated as empty and the next write replaces it (Python's behaviour).
- Old-format files with two pids of one program: handled in document order as Python (pyjson keeps key order; golden `old-format-two-pids-document-order`).
- Python and Rust running at once share one file (Decisions, not supported).

**Drift.** Base moved to c7fcdca after the main merge; the restore file uses `mt_core::pyjson`/`pyval` (made `pub`) instead of `serde_json`, so no dependency moved; extra windows features `Win32_System_Com_StructuredStorage` and `Win32_System_Variant` (already compiled through `wasapi`, Cargo.lock unchanged); `capture_sessions` left to C28; extra exports `Session`, `Visit`, `raise_own`, `volume_backup_path_in`, `fake::SetSeen`; the tests reflowed by `cargo fmt` and changed by the review, each red again at Base. All in `## Deviations`.

**Hardware and manual checks.** On this machine (no VB-Cable): `mixer_reads_from_many_threads` reads the real mixer (peaks and levels, no change); `peaks_see_a_tone_in_the_cable` and `real_mixer_lowers_and_recovers` say SKIP (no cable; the second also needs `MT_TEST_MIXER=1`, never set here). AC-012 (manual, Danh's machine: lower then put back, kill while lowered then restart, Python/Rust crash across versions): **chưa làm** (rule 15, Q7). F-26 stays "đạt một phần" until then.

**Lessons filed:** a line in `docs/sdlc/recurring-defects.md` (a guard that refuses to act halfway through a pass).

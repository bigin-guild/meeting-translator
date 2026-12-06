# A2-2 · Flaky tests: the full `test` command gives the same verdict on a busy machine

## Why

**Request (verbatim):** Làm cho lệnh `test` đầy đủ chạy ổn định: tìm và sửa nguyên nhân của các test chập chờn. Track đề xuất: S. Quyết định trước D3 áp dụng.
Spec: meeting-translator-spec handoff/dot-a2.md, change A2-2; báo cáo đợt A mục 4.2; sổ `.sdlc/.work/core-run.md` (nhật ký các lần verify đỏ).
Danh sách: Python `test_passthrough`, `test_echo_cancel`, `test_process_capture_keeps_up` (tests/app_test.py); Rust `process_reader`; cộng mọi test khác đỏ trong lần đo đầu.
Phạm vi:
- Đo trước: chạy `test` đầy đủ 10 lần trên `main` khi máy rảnh và 10 lần khi máy đang build cargo song song; ghi test nào đỏ, bao nhiêu lần, thông báo lỗi. Phân loại từng test theo cơ chế (chờ đồng hồ thật, phụ thuộc tải máy, đua luồng, thứ tự test).
- Sửa theo cơ chế: test dựa vào `sleep` hay đồng hồ thật thì nhận đồng hồ từ ngoài hoặc chờ theo điều kiện; đua luồng trong code Rust thì sửa code.
- Không sửa `app.py`, `main.py`, `mt/**`. Nếu nguyên nhân nằm trong code Python (không phải trong test): ghi ticket Q8, đỗ riêng test đó, không che.
Không bao giờ: nới ngưỡng hay bỏ điều kiện kiểm của test; thêm vòng thử lại quanh test; thêm dòng vào `.sdlc/baseline.md`; đánh skip một test đang chạy được.
Bằng chứng: sau khi sửa, `test` đầy đủ xanh 10 lần liên tiếp khi rảnh và 10 lần liên tiếp khi máy đang build song song; bảng trước và sau trong pull request. Mỗi test đã sửa có một đột biến của code nó kiểm làm nó đỏ (chứng minh test còn kiểm đúng thứ cũ).
Dừng và hỏi: test nào chỉ sửa được bằng cách nới điều kiện.

Merging rests on the full `test` command, and it went red for reasons that were not the change under test: 3 of 4 runs at C36b, and "run again until green" hides real failures (D4). Every one of these tests checks real behaviour, so each is fixed at its cause and none is loosened or baselined (D3).

## Measurements before the fix

`main` at `6f80dfe`, this machine (20 threads), `.sdlc/.work/a2-2/measure.sh`: each part of the `test` command run even after an earlier part failed, and `cargo test --workspace --no-fail-fast`, so one run names every red test. Idle: 15 runs of the Python parts (the first 5 without `--no-fail-fast`, so cargo stopped at its first red binary) and 10 of every Rust binary. Loaded: 10 runs while `cargo build --workspace --all-targets` ran again and again into a target folder of its own. A Bluetooth headset was attached by the machine's user from idle run 1 until loaded run 5: it gave the machine a default microphone, which Windows' privacy setting (desktop apps: Deny) refuses to open.

| Test | Idle red | Loaded red | Message | Mechanism |
|---|---|---|---|---|
| `tests/app_test.py` › `test_passthrough` | 2 of 15 | 1 of 10 | `fades back in` | Real clock. `Gate` reads `time.monotonic()`, which on Python 3.12 for Windows is `GetTickCount64` in 15.6 ms steps; the test's `sleep(0.06)` then reads as 47 ms, under the gate's 50 ms hold (6 of 100 in a loop of that sleep alone) |
| `tests/app_test.py` › `test_echo_cancel` | 0 of 15 | 0 of 10 (red in `core-run.md` at C19, C34, C35a, C36b: `removed` 3.7 dB) | `assert removed > 25` | Real clock and machine load. The test paces the player and the capture with `asyncio.sleep`; one stall past 100 ms makes `Reference.add` start a new playback run with a gap the capture does not have. A 200 ms stall put in by hand at chunk 30 gives 4.1 dB; without one the result is 25.8 dB every time |
| `tests/app_test.py` › `test_process_capture_keeps_up` | 0 of 15 | 0 of 10 (red in `core-run.md` at C25) | `capture delivered only N% of real time` | Machine load. The reader's `sleep(0.005)` is measured against a source that keeps 20 ms of wall-clock time; sleeps that take 35 ms give 58% |
| `mt-platform` › `process_reader` › `keeps_up_with_a_source_that_keeps_20_ms` | 0 of 10 | 2 of 10 | `the reader polls every 10.5211ms`, `12.0835ms` | Machine load. The median gap between the reader's reads is measured on the wall clock |
| `mt-engine` › `soniox_tts` › `start_opens_and_keeps_the_connection_warm` | 0 of 10 | 4 of 10 | `left: None`, no `keep_alive` | A race in the test. It moves the fake clock to +24.9 s once the server has the request; the client sets the connection's last use when it has the answer, which under load comes after, so the idle time at +25.0 s is 0.1 s |
| `tests/app_test.py` › `test_portaudio_threads` | 14 of 15 | 5 of 10 | `[Errno -9996] Invalid device` | Machine state: a microphone exists and Windows refuses every open. Not timing: red in every run with the headset attached, skipped (`no mic or output device`) in every run without |
| `mt-platform` › `wasapi` › `mic_capture_reads_pcm16_mono` | 10 of 10 | 4 of 10 | `Access is denied. (0x80070005)` | The same |
| `mt-cli` › `live_runs` › `speak_captures_the_default_mic` | 15 of 15 | 4 of 10 | `Access is denied. (0x80070005)` | The same |
| `mt-engine` › `soniox_overlap` › `dropping_speak_while_voices_are_synthesized_closes_everything_at_once` | 0 of 10 | 0 of 10 before; 1 of 2 in the first loaded runs of the fixed tree | `assertion failed: s.tts.open.load(Ordering::SeqCst) > 0` | Real clock and machine load. The test sleeps 400 ms of real time and then asserts that a voice is already being synthesized |
| `tests/app_test.py` › `test_mixer_peaks` | 0 of 15 | 0 of 10 before; 1 of 10 in the second loaded runs of the fixed tree | `AssertionError: 0.0` | Real clock and machine load. The test listens for 2.5 s from the moment it starts a child Python that imports numpy, opens the output device and then plays for 3 s; on the busy machine the child was not playing yet |

Verdicts: idle 0 green of 15; loaded 3 green of 10 (runs 6, 9, 10, after the headset left). No test failed because of the order of tests or a data race in product code. Logs: `.sdlc/.work/a2-2/before-idle-a/`, `before-idle/`, `before-load/` (not committed).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Track S, as the handoff proposes, with a footprint of 6 files | M | Five of the six files are tests and the product change is one trait method. M locks the test files after the red step, and a test-only fix can never be re-proven red at Base |
| Python tests hand the module under test a clock: `audio.time`, `echo.time` and `proc_capture.time` are replaced for the test by `_Clock`, whose `monotonic()` (and, for the reader, `sleep()`) the test owns | A `clock` parameter on `Gate`, `cancel_echo` and `capture` | `mt/**` must not change (handoff rule 1). The modules read the clock through their `time` name, so replacing that name is the same clock from outside |
| The Rust reader waits through `Drain::wait(poll)`, a provided method that sleeps; the test's source overrides it to advance its own stream | A clock parameter on `spawn`; a `cfg(test)` hook | The source already is the reader's only collaborator, and integration tests cannot see `cfg(test)` code. The real stream (`Loopback` in `win.rs`) keeps the default |
| `keeps_up_with_a_source_that_keeps_20_ms` asserts more than 90% of the stream, as Python, in place of 50% | Keeping 50% | The 50% was a concession to the wall clock (its comment said so); on the stream's clock Python's check holds exactly |
| The keep-warm test waits for the opening round with `Tts::keep()` before moving the clock | A sleep; a larger timeout | `keep` takes the connection lock the opening round holds, so it returns exactly when the open has ended; at CLOCK it sends nothing |
| The drop test waits, after its 400 ms, until a TTS connection is open and a sentence has been asked for (20 s limit, then it fails with both counts) | A longer sleep | The two asserts were the precondition of the drop, not what the test checks; the wait keeps them as a condition, and the checks after the drop (everything closed within 1.5 s, nothing still open) are untouched |
| `test_mixer_peaks` listens until its child is heard or has exited | More polls | The child's exit is the real end of what can be heard; the assertion `best > 0.05` is as it was |
| A microphone that Windows refuses to open is a machine that lacks what the test needs: a test that opens the real microphone skips when the open fails **and** the consent store says `Deny` (`HKLM` or `HKCU` `…\ConsentStore\microphone`, or `HKCU …\microphone\NonPackaged`). Five places: the three red tests, the passthrough half of `relay_wasapi.rs` and the device tail of `test_passthrough` (review F2) | Parking the tests; skipping on the registry value alone (the first version, review F5); skipping on any failed open | Constitution II: a hardware-dependent test raises `Skip`. D3 forbids skipping a test that can run: with both conditions a test whose open succeeds always runs, and a failed open on a machine that allows the microphone still fails. These tests ran red in every run with the headset. **For the product lead to confirm** |
| A test proves the three Python tests ignore the machine: it runs them with a clock that has moved on a second at every reading, and with sleeps 30 ms late | Counting on the 10 + 10 runs alone | It is red before the fix every time, which the flaky tests themselves are not |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** `test_passthrough`, `test_echo_cancel` and `test_process_capture_keeps_up` pass, with their assertions as they were, on a machine whose clock has moved on by a second at every reading and whose sleeps take 30 ms longer than asked.
- **AC-002** The process-loopback reader reads a source that keeps 20 ms every 5 ms of the source's own clock and hands on more than 90% of a 1.5 s stream, however long the machine takes.
- **AC-003** `start_opens_and_keeps_the_connection_warm` moves its clock only after the client has finished opening the connection.
- **AC-004** On a machine with a microphone that Windows' privacy settings refuse, `test_portaudio_threads`, `mic_capture_reads_pcm16_mono`, `speak_captures_the_default_mic` and the passthrough half of `pipes_open_and_close_on_the_cable` report a skip that says so; where the microphone opens they run as before.
- **AC-005** The full `test` command is green 10 times in a row on the idle machine and 10 times in a row while `cargo build --workspace --all-targets` runs beside it.
- **AC-006** For each fixed test, one mutation of the code it checks turns it red.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | tests/app_test.py › test_timed_tests_ignore_the_machine | `python tests/app_test.py` |
| AC-002 | crates/mt-platform/tests/process_reader.rs › keeps_up_with_a_source_that_keeps_20_ms | `cargo test -p mt-platform --test process_reader keeps_up_with_a_source_that_keeps_20_ms` |
| AC-003 | manual | A race the test cannot be made to lose on demand without a hook in the fake server; shown by the loaded runs (4 of 10 red before) and by the binary run in a loop under load, recorded in `## Review` |
| AC-004 | manual | Needs a machine with a microphone attached and the privacy setting on Deny; observed while the headset was attached, recorded in `## Review` |
| AC-005 | manual | 20 runs of the whole `test` command, about two hours; `.sdlc/.work/a2-2/measure.sh`, results in `## Review` |
| AC-006 | manual | Each mutant is applied by hand in a scratch worktree (`mt/**` is never changed in the repo), the test run, the result recorded in `## Review` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: only tests and one trait method of the unshipped Rust crate change
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- `app.py`, `main.py` and every file under `mt/` stay as they are.
- No assertion of a fixed test is loosened or removed; no retry loop; no line in `.sdlc/baseline.md`; no skip of a test that can run on the machine.
- The real stream (`Loopback` in `win.rs`) and every other `Drain` keep polling every 5 ms of real time.
- No golden output changes; no new crate.

## Out of scope

- Timed tests that stayed green in every measured run (`failures_and_drop`'s stop within 0.9–1.5 s, `silence_and_pieces`, the 1.5 s close bound in `soniox_overlap`, the Python tests that sleep).
- The message the app shows when Windows refuses the microphone (`[Errno -9996] Invalid device` in Python, `Access is denied` in `mt-cli`): a ticket.
- Changing the machine's privacy setting or devices.

## Review

**What ran.** Code review, because the change adds a public trait method (`Drain::wait`); no security or UI trigger. Built-in `code-review high --max-findings all`, two rounds (the repo's limit).

- Round 1: FAIL (F1, F2, F6); seven findings, all fixed: the stalling-machine test no longer opens devices or replaces the test file's own `time`; the microphone skip covers every test that opens the real microphone and needs both the refused open and the `Deny` setting; `pauses_between_reads` tests the default `Drain::wait`; the timeout says what went wrong; wording.
- Round 2: PASS; five findings, all fixed. R2-1 (the reader's own working time had left the keeps-up assertions) was called "important" by the reviewer and rated medium, a bug, by the author of this change; it is fixed: the real time the reader spends between two waits is added to the stream's clock in both tests. R2-2: the skip matches the access-denied code (`0x80070005`, errno −9996). R2-3: the device tail of `test_passthrough` raises `Skip`. R2-4: a filler batch after the end makes `n == kept` hold for any poll. R2-5: the gate's reopening is checked at 60 ms.
- **Not reviewed:** two test-only fixes made after round 2, when the loaded runs of the fixed tree showed two more tests of the same mechanism: `soniox_overlap.rs` (wait for the voice by condition) and `test_mixer_peaks` (listen until the child is heard or has exited).

**After the fix** (final tree, the `test` command exactly as in `.sdlc/config.json`, `measure.sh <label> 10 exact`):

| Runs | Green | Red |
|---|---|---|
| Idle, 10 in a row (`after-idle`) | 10 | 0 |
| While `cargo build --workspace --all-targets` ran again and again (`after-load`) | 10 | 0 |

Runs of earlier trees, kept and not counted: `after-idle-a` 10 of 10 green (8 of them with the headset attached, so with the microphone skips taken); `after-load-a` red in run 2 (`soniox_overlap`); `after-load-b` red in run 8 of 10 (`test_mixer_peaks`). Each red run led to the fix above and the count started again. The headset was not attached during the final 20 runs: there the microphone tests skipped for want of a microphone, as on `main`.

| Test | Before, idle | Before, loaded | After, idle | After, loaded | Fix |
|---|---|---|---|---|---|
| `test_passthrough` | 2 of 15 | 1 of 10 | 0 of 10 | 0 of 10 | the gate's clock is the test's |
| `test_echo_cancel` | 0 of 15 (history: 4 red) | 0 of 10 | 0 of 10 | 0 of 10 | the reference's clock is the test's |
| `test_process_capture_keeps_up` | 0 of 15 (history: 1 red) | 0 of 10 | 0 of 10 | 0 of 10 | the reader's clock and sleep are the stream's |
| `process_reader` keeps up | 0 of 10 | 2 of 10 | 0 of 10 | 0 of 10 | `Drain::wait`; the stream's clock |
| `soniox_tts` keep warm | 0 of 10 | 4 of 10 | 0 of 10 | 0 of 10 | waits for the open to end |
| `soniox_overlap` drop | 0 of 10 | 0 of 10 (1 of 2 later) | 0 of 10 | 0 of 10 | waits for the voice by condition |
| `test_mixer_peaks` | 0 of 15 | 0 of 10 (1 of 10 later) | 0 of 10 | 0 of 10 | listens until the child is heard or gone |
| `test_portaudio_threads` | 14 of 15 | 5 of 10 | 0 of 10 | 0 of 10 | skips when Windows refuses the microphone |
| `wasapi` microphone | 10 of 10 | 4 of 10 | 0 of 10 | 0 of 10 | the same |
| `live_runs` speak | 15 of 15 | 4 of 10 | 0 of 10 | 0 of 10 | the same |

Loops of single tests under the parallel build: `process_reader` 0 red of 100 (and 0 of 100 idle), the keep-warm test 0 of 30, the three Python timed tests 0 of 40, `test_mixer_peaks` 0 of 25.

**Mutations (AC-006).** Python mutants in a scratch worktree of `6f80dfe` with this change's test file; Rust mutants in place and restored.

| Test | Mutation | Result |
|---|---|---|
| `test_passthrough` | `Gate` without its hold; hold × 1.3 | red: `still closed during the tail`; `fades back in` |
| `test_echo_cancel` | half the echo estimate subtracted; filter memory 0.5 | red: 6.1 dB; 18.5 dB |
| `test_process_capture_keeps_up` | `POLL_S = 0.05`; 30 ms of work in each loop | red: 40%; 14% |
| `process_reader` keeps up | `POLL` 50 ms; 30 ms sleep in the loop; a batch cut short | red: `polls every 50ms`; `35.9ms`; `n != kept` |
| `process_reader` pauses | default `wait` empty | red: `20 reads within 10.2µs` |
| `soniox_tts` keep warm | `idle > KEEPALIVE_S` | red |
| `soniox_overlap` drop | `Tracks::drop` leaves its tasks running | red: `still open: 2 TTS connections` |
| `test_mixer_peaks` | `peaks()` reports a hundredth of each level | red |

A mutant that loses 5% of every batch passes the Python keeps-up test, as it passed the test on `main` (the threshold is 0.9 in both).

**Skips seen (AC-004)** with the headset attached: `skip test_portaudio_threads (Windows keeps desktop apps from the microphone)`, `SKIP mic_capture_reads_pcm16_mono: Windows keeps…`, and the same from `speak_captures_the_default_mic`. Not seen: the passthrough half of `relay_wasapi.rs` and the device tail of `test_passthrough`, which need a virtual cable this machine lacks.

**Tickets.**
- The app's message when Windows refuses the microphone is `[Errno -9996] Invalid device` (Python) and a raw `Access is denied` (`mt-cli`). Python side: Q8.
- `Gate`'s 50 ms hold is read on a clock of 15.6 ms steps on Python 3.12 for Windows (Q8; the Rust gate should take a finer clock).
- A reader that polls by sleeping loses audio on a loaded machine: `sleep(5 ms)` took 10–12 ms (median) under the parallel build, in Python and in Rust.
- `echo.Reference` starts a new run after the player stalls for more than 100 ms; cancellation then falls to about 4 dB (Q8).
- Timed tests not seen red and left alone: `failures_and_drop` (0.9–1.5 s), `silence_and_pieces`, the 1.5 s close bound in `soniox_overlap`.
- Rust device tests report a skip as `ok` (as before this change).
- The Python keeps-up test no longer measures how late the machine's real sleeps are; that is what taking the clock from outside means.
- For the product lead: confirm that "Windows refuses the microphone" counts as missing hardware (Decisions).

**Lessons filed.** None.

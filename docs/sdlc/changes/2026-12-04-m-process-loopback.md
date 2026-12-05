# C25 · Windows per-app capture (WASAPI process loopback) in `mt-platform`

## Why

**Request (verbatim):** Cài đặt thu âm theo tiến trình (WASAPI process loopback) trong crates/mt-platform. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C25 và mục "Quy tắc chung"; knowledge/decisions/2026-12-audio-capture-per-process.md; knowledge/gotchas/process-loopback-silence-fallback.md; mã F-03.
Phạm vi: mt/proc_capture.py: hai chế độ (mọi thứ trừ cây tiến trình của mình; chỉ cây tiến trình của một app), `supported` (Windows 10 build 20348 trở lên), `processes`, `running_apps`, `root_pid`, giải phóng interface khi khởi tạo lỗi, không tụt lại khi chạy lâu.
Bằng chứng: test logic cây tiến trình trên dữ liệu giả; `test_process_capture_init_failure_releases_interfaces`, `test_process_capture`, `test_process_capture_keeps_up` chuyển thành test Rust (skip khi thiếu phần cứng); kiểm tay có ghi lại với một trình duyệt và một app họp, kể cả ca app không cho thu riêng.
Ngoài phạm vi: tự chuyển sang thu loa khi im lặng (`with_fallback`, C33).

The default Listen source of the app (F-03) is "all system audio except our own voice", and the other per-app choice is "only this meeting app": both are `mt/proc_capture.py` at tag `python-baseline-2026-12-03`. This change makes `Wasapi` answer `CaptureSource::System` and `CaptureSource::App` (left `Unsupported` by C24), and `running_apps`, so the session (C33, C35) can use them. Rules: `meeting-translator-spec@5e57783:handoff/loi-rust.md` "Quy tắc chung"; decision `knowledge/decisions/2026-12-audio-capture-per-process.md`.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Activation, `Initialize` and the capture client through `wasapi` 0.28's `AudioClient::new_application_loopback_client` (already a dependency, C24); `windows` 0.62.2 (Q5, already in `Cargo.lock` through `wasapi`) added directly, Windows only, with the features `Win32_System_Diagnostics_ToolHelp` (process snapshot, `processes`) and `Wdk_System_SystemServices` + `Win32_System_SystemInformation` (`RtlGetVersion`, the real build number as Python's `sys.getwindowsversion().build`) | Hand-written COM as Python's ctypes; `GetVersionExW` | `wasapi` makes the same calls (`VAD\Process_Loopback`, include or exclude tree, shared, `LOOPBACK | AUTOCONVERTPCM | SRC_DEFAULT_QUALITY` with autoconvert); `GetVersionExW` reports an old version to a process without a manifest. Checked on this machine before choosing: an Initialize at rate 0 fails with `0x80070057`, at 16 kHz mono the stream reads 29 760 bytes in 1 s |
| Format and timing as Python: PCM16 mono at the asked rate, polled (`PollingShared`), 200 ms asked of the device, drained every 5 ms (`POLL_S`), batched into pieces of at least 100 ms (`chunk_ms`), 250 ms of silence when nothing arrived for 250 ms | Event-driven reads | Rule 5 (constants kept); Python's comment: Windows keeps only tens of ms and drops the rest, so the reader must poll often |
| The reader is a platform-neutral `process` module: the pure rules (`MIN_BUILD`, `supported_build`, `MEETING_APPS`, `Process`, `running_apps`, `root_pid`) are public; the reader thread (`spawn`, `Drain`, `Pumped`, `OPEN_LIMIT`) is public too and tested with fake sources in an integration test, as `test_process_capture_keeps_up` replaces `ProcessCapture` (a unit test inside the crate cannot show its red step against Base, where the module does not exist) | Testing the reader only on hardware | The keeps-up and silence rules need a source that drops audio on purpose; `MEETING_APPS` (exe → display name) is public because `session.py` reads it (C35) |
| COM objects live on the reader's thread (multithreaded apartment), opened there and released there; the caller waits at most 5 s for the open (Python's activation timeout, message "process loopback activation timed out") | Opening on the caller's thread | Same rule as C24 (the caller may be a UI thread); `wasapi` waits on the activation without a limit |
| "Releases interfaces when init fails" is Rust's drop: each stage owns what it made and an error drops it, client last. The Python test faked COM calls; the Rust test makes a real `Initialize` fail (rate 0) after activation, checks Python's message, and that 20 such failures leave the next capture working | A seam that fakes `wasapi` | No mock layer over `wasapi` for one test (constitution V); the real failure path is what can leak |
| Messages kept word for word (rule 5): `Không thấy '<app>' đang chạy. Mở ứng dụng họp trước rồi bấm Bắt đầu.`, `Không mở được thu âm theo ứng dụng: <error>` with `<stage> failed: HRESULT 0x%08X`, `Thu âm theo ứng dụng bị lỗi: <error>`, and the stderr line `[audio] process loopback: …`. Python raises `SystemExit`; here `capture`/`read` return `PlatformError::Failed` with the same text | | Golden-free parity of user text |
| `System` excludes this process's tree (`std::process::id()`, Python's `os.getpid()` default); `supports(System | App)` is the build check; `running_apps` works on any build, as the Python function does | An `exclude_pid` parameter | Python's only caller passes none (`session.py:807`) |
| Tree expectations in the tests were checked once against Python's `root_pid`/`running_apps` with `processes()` replaced by the same fictional list | A golden file | The handoff asks for tests on fake data; the list is small and fixed |

## Acceptance criteria

- **AC-001** `root_pid` gives Python's answer on a fictional process list: the smallest pid named `exe` (any case) whose parent is not also `exe`, a parent missing from the list counts as not `exe`, a duplicated pid keeps its last entry, and an exe not running gives none.
- **AC-002** `running_apps` gives the known meeting apps running, sorted, each once, matched without case; `MEETING_APPS` holds Python's 13 exe names and display names in its order; `supported_build` holds from build 20348.
- **AC-003** The reader delivers at least 90% of real time from a source that keeps only its newest 20 ms (`test_process_capture_keeps_up`).
- **AC-004** The reader gives 250 ms of silence when nothing arrives for 250 ms, and pieces of at least 100 ms otherwise.
- **AC-005** An open failure, an open that takes over the limit, and a read error give Python's messages; dropping the capture stops the reader thread and closes the source.
- **AC-006** On Windows with process loopback, a failing `Initialize` after activation gives `Không mở được thu âm theo ứng dụng: IAudioClient.Initialize failed: HRESULT 0x80070057`, and after 20 such failures a capture of the system still opens and reads (`test_process_capture_init_failure_releases_interfaces`; skip without process loopback).
- **AC-007** On Windows with process loopback, a capture of everything but this process reads PCM16 mono at 16 kHz, continuous and about real time over 1.5 s (skip without process loopback).
- **AC-008** On Windows, `running_apps` is a sorted subset of `MEETING_APPS`; capturing an app that is not running fails with Python's message; `supports` gives the same answer for System and App.
- **AC-009** A child process playing a tone into CABLE Input is heard by an app capture of its tree and by a capture of everything but this process (`test_process_capture`; skip without process loopback or VB-Cable).
- **AC-010** (manual) Capture a browser playing audio and a meeting app in a call, by app and as "all but this app", and a meeting app that does not allow per-app capture (new Teams: silence); each recorded.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-platform/tests/processes.rs › root_pid_matches_python | `cargo test -p mt-platform --test processes root_pid_matches_python` |
| AC-002 | crates/mt-platform/tests/processes.rs › running_apps_and_build_match_python | `cargo test -p mt-platform --test processes running_apps_and_build_match_python` |
| AC-003 | crates/mt-platform/tests/process_reader.rs › keeps_up_with_a_source_that_keeps_20_ms | `cargo test -p mt-platform --test process_reader keeps_up_with_a_source_that_keeps_20_ms` |
| AC-004 | crates/mt-platform/tests/process_reader.rs › silence_and_pieces | `cargo test -p mt-platform --test process_reader silence_and_pieces` |
| AC-005 | crates/mt-platform/tests/process_reader.rs › failures_and_drop | `cargo test -p mt-platform --test process_reader failures_and_drop` |
| AC-006 | crates/mt-platform/tests/process_capture.rs › process_capture_init_failure_releases_interfaces | `cargo test -p mt-platform --test process_capture process_capture_init_failure_releases_interfaces` |
| AC-007 | crates/mt-platform/tests/process_capture.rs › system_capture_keeps_up | `cargo test -p mt-platform --test process_capture system_capture_keeps_up` |
| AC-008 | crates/mt-platform/tests/process_capture.rs › running_apps_and_missing_app | `cargo test -p mt-platform --test process_capture running_apps_and_missing_app` |
| AC-009 | crates/mt-platform/tests/process_capture.rs › process_capture | `cargo test -p mt-platform --test process_capture -- --exact process_capture` |
| AC-010 | manual | Needs a browser, a meeting app in a call and a person listening; run unattended, so recorded "chưa làm" (rule 15) |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crates are not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes; `windows` is a Rust crate the Python build does not use
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- `app.py`, `main.py` and every file under `mt/` stay as they are (rule 1); no event, setting or constant changes; no golden output changes.
- Tests never change the default device, a volume or a route (rule 15); the tone plays only into CABLE Input.
- A machine without process loopback or VB-Cable never fails the suite: the test says SKIP and checks nothing.
- `Wasapi`'s mic and loopback capture and output (C24) behave as before.

## Failure modes

- A long run: the reader must not fall behind or grow a queue (AC-003, AC-004).
- The activation never completes: the caller is released after 5 s (AC-005); the thread ends when it does.
- The capture is dropped while the reader is mid-poll: drop joins the reader, which releases COM on its own thread (AC-005).

## Out of scope

- Switching to the speakers when the per-app capture is silent (`with_fallback`, C33); `app_playing`, `app_levels` (C27).
- An `exclude_pid` other than this process.
- macOS (phase 3).

## Review

- **What fired and ran:** code review (Public Surface adds `mt_platform::process` and the `windows` dependency), built-in `code-review` at `high --max-findings all`, chosen without asking (low risk). Security and UI did not fire (no path in `areas.sensitive` or `areas.ui`; no untrusted input reaches a shell, path or database; no window).
- **Round 1: FAIL** (`.sdlc/.work/findings/2026-12-04-m-process-loopback/code-reviewer-r1.md`), no high; two bugs fixed test first:
  - F3: below 5 Hz the reader's batch is 0 bytes and `read()` returned empty pieces at once; it now skips empty pieces, as Python's `if item`, and still gives silence 250 ms after it began waiting.
  - F6: a test assertion depended on the reader ending within 250 ms (replaced again in round 2, R2-5).
  - F4, F5: doc comments corrected (the open limit covers the whole open; the three activation steps Python labels apart are one `wasapi` call).
- **Round 2: PASS** (`code-reviewer-r2.md`), no high. Fixed before Ship:
  - R2-1 (medium): `wasapi`'s `read_from_device_to_deque` builds a slice from `GetBuffer`'s pointer whenever the silent flag is clear; the reader now calls `IAudioCaptureClient::GetBuffer` itself and writes zeros for a silent packet or a null pointer, as Python (`windows` feature `Win32_Media_Audio`). No automated test: it needs Windows to hand back a null buffer; checked by reading, and the hardware tests still read through it.
  - R2-2 (medium): dropping the capture waited for the reader without limit; it now waits at most 1 s, as Python's `t.join(1.0)`, then leaves a stuck reader behind (test: a source stuck for 3 s).
  - R2-5: the round-1 test fix retried `read()`; the test now waits for the reader to drop its source, then reads once.
- **Tickets:**
  - F1: on an open timeout the reader thread stays blocked in `wasapi`'s activation (no limit there) for as long as the audio service hangs, one thread per attempt; a bounded activation needs our own `ActivateAudioInterfaceAsync` with a COM completion handler. The caller is released after 5 s, as in Python.
  - F2 (Q8): silence of `rate*2*250/1000` bytes is odd at 22 050 Hz, as Python's `capture()` (and C24's device capture).
  - F4/R2-3: the open timeout always says "process loopback activation timed out" (Python's text) though it covers Initialize, GetService and Start too.
  - R2-4: `process_capture`'s second pass captures everything but this process while the tone child is this process's child, as Python's `test_process_capture`; whether Windows counts the child in the excluded tree is unverified (no VB-Cable here). To check in the manual run.
  - R2-6: the state file's test lock still names the moved `src/process/tests.rs`.
  - Python's `test_process_capture_keeps_up` failed 1 run in 5 on this machine (88% of real time; a 5 ms sleep sometimes takes 50–90 ms): needs its own S change on the Python side.
- **Verify:** passing after the round-2 fixes (full `test` and `lint`). Two earlier runs stopped once at `mt-dsp` `golden_echo` without a message (untouched; same flake as C24; passes when run alone).
- **Drift:** deviations in the state file: the keeps-up test checks what the reader controls instead of Python's 90%-of-wall-clock (flaky here for Python too); the reader tests moved from a unit-test module to `tests/process_reader.rs` so their red step can run at Base, which made `process::{Drain, Pumped, spawn, OPEN_LIMIT}` public; clippy and review test changes, each with a fresh red.
- **Manual checks:** AC-010 (a browser and a meeting app captured by app and as "all but this app", and an app that does not allow per-app capture): chưa làm. `process_capture` (AC-009) reports SKIP here: no VB-Cable.
- **Golden:** none added or changed. New dependency: `windows` 0.62.2 (Q5, Windows only, already in `Cargo.lock` through `wasapi`).
- **Lessons filed:** None.

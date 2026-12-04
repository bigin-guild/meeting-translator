# C24 · Windows devices, mic and loopback capture, playback and cable names in `mt-platform`

## Why

**Request (verbatim):** Cài đặt cho Windows trong crates/mt-platform: liệt kê thiết bị, thu từ mic và từ loa (loopback), phát ra thiết bị hai kênh, nhận biết cáp ảo. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C24 và mục "Quy tắc chung"; .claude/rules/audio.md; research/am-thanh-theo-nen-tang.md mục Windows; mã F-03 (một phần), F-60 (phần kiểm tra cáp).
Phạm vi: phần thiết bị của mt/audio.py: `devices`, `device_name`, `best_match`, `find_device`, `capture` (ra PCM16 mono 16 kHz), `cable_key`, `cable_input`, thiết bị mặc định và theo dõi khi nó đổi; `AudioOutput` cho `Player`.
Bằng chứng: golden cho `best_match`, `find_device`, `cable_key` trên danh sách tên thiết bị hư cấu; test với thiết bị thật báo skip khi thiếu; kiểm tay có ghi lại: thu mic, thu loa, phát ra loa và ra CABLE Input. Các ca `test_same_device`, `test_hidden_stream_fallback` có mặt.
Dependency dự kiến: cpal hoặc wasapi, windows. Chọn một và nêu lý do.
Dừng và hỏi: nếu không thu được loopback bằng thư viện đã chọn.
Ngoài phạm vi: thu theo app (C25), `Relay` và `Passthrough` (C30).

The first real implementation of C23's `AudioCapture`, `AudioOutput` and `VirtualMic` traits: the Windows devices the Python app reaches through PyAudioWPatch (`mt/audio.py` at tag `python-baseline-2026-12-03`), so the session (C33–C36) and the CLI (C39) can capture a mic or the speakers and play the translated voice through `mt_dsp::Player`. Rules: `meeting-translator-spec@5e57783:handoff/loi-rust.md` "Quy tắc chung"; platform notes: `meeting-translator-spec@5e57783:research/am-thanh-theo-nen-tang.md` "Windows".

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Crate `wasapi` 0.28 (MIT), Windows-only (`[target.'cfg(windows)'.dependencies]`); no direct `windows` dependency (it comes in through `wasapi`) | `cpal` | C25 needs `wasapi` for process loopback anyway (`architecture/kien-truc-dich.md`: "`wasapi` cho process loopback"), so one Windows audio crate covers both; it gives PortAudio's own names (the endpoint's friendly name), the mix format, loopback on an output endpoint and shared-mode int16 conversion, as PyAudioWPatch did. Loopback was checked on this machine before choosing: an event-driven loopback client read 47 520 frames in 1 s while another stream played, so "Dừng và hỏi" does not apply |
| Also `regex` (Q5) and the workspace crates `mt-core` (`text::is_space`, `text::strip`: Python's whitespace) and `mt-dsp` (`Resampler`, the port of `audio.Resampler` that `capture` uses); `serde_json` for the golden test only | Rewriting them here | `regex` gives Python's `\w` as `[\p{L}\p{N}_]` for the `\b` of `cable_key`/`cable_input` (gotcha `python-rust-text-parity.md`); the others are already ported and goldened |
| The pure rules live in `mt_platform::device` (`DeviceTable::devices/find/device_name`, `best_match`, `cable_key`, `cable_input`, `cable_mic`, `same_device`, `is_virtual_mic`), checked by a new golden `tests/golden/devices.json`; `Wasapi` only builds the table from Windows and opens streams | Testing them through Windows | Golden needs fictional device lists; the generator replaces PyAudio (and `approute.endpoints`) with a fake table, as other goldens fix the clock |
| A numeric spec is an index into `Wasapi`'s own numbering (outputs, then inputs, then one loopback per output, in Windows' order), and only an ASCII number counts as one | PortAudio's index across all host APIs | PortAudio is gone; its numbers are not reproducible. The rule (`isdigit` → index, the messages) is golden-checked on fictional indexes. Python also takes Unicode digits (`"١"`) as an index: ticket |
| Messages kept word for word, "Run: python main.py devices" included (rule 5); a missing default device (Python: PyAudio's `IOError`) is `Failed("No '<kind>' device.")`, the fake's wording | New wording | Golden parity; the CLI change (C39) decides the CLI's own hint |
| `"speakers"` means the default output in `device_name` and `output`, as `device_name` and `Player` map it; `capture` keeps the spec as given, as Python does | | Python at the tag |
| `capture` mirrors `audio.capture`: device rate and channels from its mix format, int16 pieces of 100 ms resampled to mono at the asked rate, 250 ms of silence when nothing arrives for 250 ms; a stream error is printed once (`[audio] <kind>: …`) and reads go on giving silence, as PortAudio's stopped callback did (Q8, ticket) | Failing the read | Rule 1; the session's fallbacks (C33) measure that silence |
| Each stream runs on its own thread that owns the COM objects (multithreaded apartment), opens the device, reports the open's result before the first read or write, stops the stream before dropping the client, and is joined on drop; listing and `default_output` run on a short-lived thread too | Calling COM on the caller's thread | Python's `com_init` keeps the UI thread single-threaded (Tk's dialogs; Tauri's will be the same) and joins workers to the multithreaded one; a helper thread leaves the caller's apartment untouched (`test_portaudio_threads`) |
| `OutputStream::write` blocks while the device holds about 100 ms plus one written block; drop plays what is queued (at most ~2 s waited) then stops; a device with 0 channels is refused | Unbounded queue | PortAudio's blocking `write` and `stop_stream`; C13's note: close the device before drop, refuse 0-channel devices |
| `AudioOutput::default_output()` (new): Windows' default output asked each time (role multimedia, as `approute.default_device`); `devices()` re-lists every call. "Following the default" is the caller's poll (`follow_default`, C30/C33). `FakeAudio::default_output` is the first `out` name, `set_devices` changes the list | A notification thread here | Python polls every 2 s; PortAudio's frozen list ("unknown" device) does not exist with WASAPI enumeration |
| `test_same_device`: `device::same_device`, golden. `test_hidden_stream_fallback`: the device part, the target `with_fallback` switches to (`loopback(None)`: the first loopback containing the default output's name), golden; the wrapper and the rest of the case are C33's (its scope names `with_fallback`; C25 puts it out of scope) | Porting `with_fallback` here | `docs/parity/python-tests.md` lists the case for C24 and C33 |
| System and app capture and `running_apps` answer `Unsupported` until C25; `supports` says so | Stubs that fail | C25's scope |
| Hardware tests write `SKIP <test>: <reason>` to the process's stderr (shown even for a passing test) and check nothing when the device is missing; they play silence only | `#[ignore]` | Rule 11 and 15: the full `cargo test` runs them where the hardware is |

## Acceptance criteria

- **AC-001** `best_match` gives the index Python's gives on every golden case (exact name, else starting with, else containing, ignoring case; "CABLE Input" finds the virtual cable, not the Hi-Fi cable listed first).
- **AC-002** On every golden table, `devices()` lists mic, loopback and out names with the defaults first, and `find`/`device_name` give Python's device or its exact message for a default, a numeric spec, a name part, `"speakers"`, an unknown spec, and the loopback twin of the default speakers.
- **AC-003** `cable_key`, `cable_input` and `cable_mic` give Python's results and messages on every golden case (word boundaries, case, whitespace).
- **AC-004** `same_device` matches Python on every golden case, including `test_same_device`'s two; the hidden-stream fallback's target, `Loopback(None)`, is the default speakers' loopback as Python picks it.
- **AC-005** Without a default input or output device, `find` refuses with `No '<kind>' device.` (loopback: Python's message); `is_virtual_mic` holds for names with cable, virtual, voicemeeter or vb-audio in any case, and not for others.
- **AC-006** `Wasapi.devices()` lists the default output first and one `<out> [Loopback]` per output; `default_output()` is that device; `device_name` resolves none, `"speakers"` and a name, and an unknown spec fails with Python's message; app capture is not supported yet (skip without an output device).
- **AC-007** `Wasapi.output` opens the default (none, `"speakers"`) and a named device with its own rate and channels; writing blocks while the device is full; drop closes within 3 s; an unknown device fails (skip without an output device).
- **AC-008** A loopback capture of the default speakers, while something plays there, reads PCM16 mono at 16 kHz and 24 kHz, about real time, in pieces from the device besides the 250 ms silence fill (skip without an output device).
- **AC-009** A mic capture reads PCM16 mono at 16 kHz in about real time (skip without a mic).
- **AC-010** Six threads listing devices and opening and closing an output and a loopback capture five times each all succeed, and a thread that listed devices can still join a single-threaded apartment (skip without an output device).
- **AC-011** `FakeAudio::default_output` follows `set_devices` ("" when there is no output) and `NotSupported` refuses it as `AudioOutput`.
- **AC-013** `Wasapi`'s `VirtualMic` answers like these rules, finds the recording end of an installed cable (skip without one) and refuses an unknown cable with Python's message.
- **AC-012** (manual) On a machine with a mic, speakers and VB-Cable: capture the mic, capture the speakers' loopback, play to the speakers and to "CABLE Input", each heard or recorded as expected.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-platform/tests/golden_devices.rs › best_match_matches_python_golden | `cargo test -p mt-platform --test golden_devices best_match_matches_python_golden` |
| AC-002 | crates/mt-platform/tests/golden_devices.rs › find_device_matches_python_golden | `cargo test -p mt-platform --test golden_devices find_device_matches_python_golden` |
| AC-003 | crates/mt-platform/tests/golden_devices.rs › cable_names_match_python_golden | `cargo test -p mt-platform --test golden_devices cable_names_match_python_golden` |
| AC-013 | crates/mt-platform/tests/wasapi.rs › cable_names_on_windows | `cargo test -p mt-platform --test wasapi cable_names_on_windows` |
| AC-004 | crates/mt-platform/tests/golden_devices.rs › same_device_matches_python_golden | `cargo test -p mt-platform --test golden_devices same_device_matches_python_golden` |
| AC-004 | crates/mt-platform/tests/golden_devices.rs › hidden_stream_fallback_goes_to_the_default_speakers_loopback | `cargo test -p mt-platform --test golden_devices hidden_stream_fallback_goes_to_the_default_speakers_loopback` |
| AC-005 | crates/mt-platform/tests/devices.rs › missing_default_devices_are_refused | `cargo test -p mt-platform --test devices missing_default_devices_are_refused` |
| AC-005 | crates/mt-platform/tests/devices.rs › virtual_mic_words | `cargo test -p mt-platform --test devices virtual_mic_words` |
| AC-006 | crates/mt-platform/tests/wasapi.rs › devices_and_default_output | `cargo test -p mt-platform --test wasapi devices_and_default_output` |
| AC-007 | crates/mt-platform/tests/wasapi.rs › output_plays_frames_on_a_device | `cargo test -p mt-platform --test wasapi output_plays_frames_on_a_device` |
| AC-008 | crates/mt-platform/tests/wasapi.rs › loopback_capture_hears_what_plays | `cargo test -p mt-platform --test wasapi loopback_capture_hears_what_plays` |
| AC-009 | crates/mt-platform/tests/wasapi.rs › mic_capture_reads_pcm16_mono | `cargo test -p mt-platform --test wasapi mic_capture_reads_pcm16_mono` |
| AC-010 | crates/mt-platform/tests/wasapi.rs › devices_and_streams_from_many_threads | `cargo test -p mt-platform --test wasapi devices_and_streams_from_many_threads` |
| AC-011 | crates/mt-platform/tests/devices.rs › default_output_follows_the_devices | `cargo test -p mt-platform --test devices default_output_follows_the_devices` |
| AC-012 | manual | Needs a mic, VB-Cable and a person listening; run unattended, so recorded "chưa làm" (rule 15) |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crates are not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes; `wasapi` is a Rust crate the Python build does not use
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- `app.py`, `main.py` and every file under `mt/` stay as they are (rule 1); no event, setting or constant changes; no recorded golden output of another module changes.
- Tests never change the default device, a volume or a route (rule 15); they play only silence.
- A missing device never fails the suite: the test says SKIP and checks nothing.

## Failure modes

- Concurrent use: devices are listed and streams opened from several threads at once (Start opens players, passthrough and capture together); each call works on its own thread and COM apartment.
- A device unplugged while streaming: capture says it once and gives silence; output's next `write` fails with the device's error.

## Out of scope

- Per-app and all-but-us capture, `running_apps` (C25); `Relay`, `Passthrough` and following the default device while playing (C30); the session's wrappers, `with_fallback` included (C33); `mt-cli devices` (C39).
- macOS (phase 3).

## Review

- **What fired and ran:** code review (Public Surface adds `mt_platform::device`, `mt_platform::Wasapi` and `AudioOutput::default_output`), built-in `code-review` at `high --max-findings all`, chosen without asking. Security and UI did not fire (no path in `areas.sensitive` or `areas.ui`; no untrusted input reaches a shell, path or database; no window).
- **Round 1: FAIL** (`.sdlc/.work/findings/2026-12-04-m-windows-audio-devices/code-reviewer-r1.md`), six findings, all fixed:
  - F1 (high, raised: it broke the failure mode "a device unplugged while streaming: capture says it once"): the capture worker skipped `GetNextPacketSize` after a wait timeout, so a lost device was never reported. Fixed: it polls after every wait, timeout or not.
  - F2: a write that was not a whole number of frames shifted every later frame (channels swapped); the partial frame is now dropped, as PortAudio's blocking write does.
  - F3: `cable_mic` was built from the listed devices, which drop endpoints without a mix format; it now reads every active endpoint's name, as `approute.endpoints`.
  - F4: `default_output` turned every failure into "" (refined in round 2, R2-2).
  - F5: the hardware tests failed instead of skipping when devices could not be listed; a failed listing now counts as no device.
  - F6: the client was dropped before its stream stopped; the stream is now stopped, then the client dropped.
- **Round 2: PASS** (`code-reviewer-r2.md`). Fixed before Ship: R2-2 (medium) `default_output` gives "" for any failure to get the default device and an error only when its name cannot be read (Python's `approute.default_device`); R2-6 (medium) capture refuses an endpoint with 0 input channels (it spun on empty pieces), as output does; R2-3, R2-4 `cable_names_on_windows` skips when devices cannot be listed and checks the found recording end by its cable key.
- **No automated test** for F1, F2, F3, F4/R2-2 and R2-6: each needs a hardware fault (unplugged device, endpoint without mix format, 0-channel endpoint, failing default lookup) the suite cannot cause without changing the machine's devices (rule 15). They were checked by reading.
- **Tickets:**
  - R2-1: listing turns any default-device failure into no default (same rule as Python).
  - R2-5: a default output whose mix format cannot be read (held exclusively) is named by `default_output()` but not listed, so `output()` cannot open it.
  - R2-7: `find(Loopback, None)` takes the first loopback whose name contains the default output's name; ported on purpose and golden-checked (Q8).
  - Python takes a spec of Unicode digits (`str.isdigit`) as an index; the port takes ASCII digits only (no device index is written in other digits).
  - Capture gives silence after an error instead of raising (Python's behaviour, kept; Q8).
  - The messages keep "Run: python main.py devices"; C39 (`mt-cli devices`) decides the Rust wording.
  - `golden_echo` (mt-dsp, untouched) stopped one full run without a message and did not reproduce in 2 workspace runs or 60 direct runs; flake.
- **Verify:** passing after the round-2 fixes (full `test` and `lint`).
- **Drift:** deviations in the state file (`cargo fmt` rewraps of locked tests; `play_silence` waits for the first block; AC-013 split from AC-003 for the test lock; F5, R2-3 and R2-4 test changes), each with a fresh red at Base.
- **Manual checks:** AC-012 (mic capture, speaker loopback, playback to speakers and to CABLE Input, heard by a person): chưa làm. This machine has no mic and no VB-Cable, so `mic_capture_reads_pcm16_mono` and `cable_names_on_windows` report SKIP here.
- **Golden:** new `tests/golden/devices.json` only; no golden of a merged module changed. New dependencies: `wasapi` 0.28 (Windows only; loopback checked on this machine before choosing it), `regex`, workspace `mt-core` and `mt-dsp`, `serde_json` (dev).
- **Lessons filed:** None.

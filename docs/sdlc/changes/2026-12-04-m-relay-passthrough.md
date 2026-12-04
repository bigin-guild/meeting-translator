# C30 · `Relay` and `Passthrough` in `mt-platform`

## Why

**Request (verbatim):** Port `Relay` và `Passthrough` của mt/audio.py sang crates/mt-platform. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C30 và mục "Quy tắc chung"; .claude/rules/audio.md; mã F-07, F-13.
Phạm vi: `Passthrough`: mic thật đi vào cáp qua chuỗi `OwnVoice` (cân mức, giảm tiếng phòng, âm lượng). `Relay`: phát tiếng gốc từ cáp ra loa, theo loa mặc định khi nó đổi, mức "Giọng gốc" đọc trực tiếp khi đang chạy.
Bằng chứng: `test_passthrough`, `test_cable_relay`, `test_relay_follows_default` chuyển thành test Rust với thiết bị giả; kiểm tay có ghi lại với VB-Cable.
Ngoài phạm vi: khi nào bật (phiên).

F-13 (your real voice goes straight into the cable while Speak is not translating) and F-07 (the original sound played from the cable to the speakers) (`meeting-translator-spec@5e57783:product/feature-inventory.md`) need the two device-to-device pipes of `mt/audio.py` (lines 384–455 and 458–666 at tag `python-baseline-2026-12-03`, unchanged on `main`) in Rust, on the `AudioCapture`/`AudioOutput` traits (C23, C24) and the level stages of `mt-dsp` (C12). Evidence tier `test` (`meeting-translator-spec@5e57783:architecture/parity.md`): the three Python tests become Rust tests against `FakeAudio`; the VB-Cable listening check is manual and this unattended run leaves it "chưa làm" (rule 15).

**The user's words:** None asked (unattended run; "Quyết định trước", the code and the Python tests settle every choice below).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Each pipe is a device-free core (`PassthroughCore`, `RelayCore`: `heard(pcm)` and `play(frames, …)`, Python's `_heard`/`_play`) plus a runner (`Passthrough`, `Relay`) with one input thread and one output thread that own the streams and share the core under one mutex | PortAudio-style callbacks | The traits are blocking streams (C24's `OutputStream::write` blocks until queued); the cores keep Python's tests possible without devices, as Python's tests use `__new__` |
| `AudioCapture` gains `input(spec) -> InputStream` (name, rate, channels, `read()` of interleaved int16 in ~10 ms blocks at the device's own format; empty after ~50 ms of nothing, so a thread can look at its stop flag); `Wasapi`, `FakeAudio` and `NotSupported` implement it | Using `capture()` | `capture()` gives mono 16 kHz in 100 ms pieces: the relay must keep stereo (Python: "stereo video sound stays stereo") and both pipes take 10 ms blocks at the device rate (`frames_per_buffer = rate // 100`) |
| The clock reaches `Passthrough` as `mt_dsp::Monotonic` and `PassthroughCore::play` takes `closed` and `now` | Reading `Instant` inside | Rule 7; `test_passthrough`'s gate part used `time.sleep(0.06)` (the known flaky test): the Rust test passes the times, so it cannot flake |
| `OwnVoice` is shared as `Arc<Mutex<OwnVoice>>` and copied at each block; `closed` and the relay's level are `Fn` closures called once per block, outside the core's lock | A snapshot at open | Python reads `self.own` and `level()` in every callback, so a settings change applies at once |
| Relay's stereo resampling runs one `mt_dsp::FloatStream` per channel; `FloatStream` (C12's float32 libsoxr stream, `pub(crate)`) becomes a public export of `mt-dsp` | A multi-channel `Soxr`; a new crate | libsoxr filters each channel alone, so two mono streams give the stereo stream's samples without touching C12's code paths or goldens |
| Arithmetic follows numpy's types: float32 for `_heard`, the relay's ramp (`self.g + arange(float32) * step`) and its output; float64 after `Gate.apply`; int16 by truncation after `clip`; a stereo-to-mono output as the float64 mean of the two int16 samples, truncated | | Same samples as Python where a test could compare them later |
| The level asked for is clamped as Python's `min(1.0, max(0.0, v))`, so NaN gives 0; the closure cannot raise, so Python's "a broken level keeps the gain" path has no Rust counterpart | Catching a panic | A Rust `Fn() -> f64` has no exception; a panic in it is a bug, not a broken setting |
| `Relay::open` takes `raise_own: Fn() -> Option<f64>`, called after opening and after each move (`Relay::raised`) | Calling a volume module | `volume.raise_own` is C27 (wave B, not merged); the session passes it in, as Python's test patches `_raise_own` |
| `follow_default` uses `AudioOutput::default_output` for the Windows default and `AudioCapture::devices().out` (exact name) for "known"; an error from `default_output` means "nothing to do", as Python's `OSError` | | Python's `_default_dst` and `default_name`; on WASAPI the list is read fresh, so `Unknown` comes back only for a device that is not an active output |
| A move that fails to open goes back to the old device and returns the error; when reopening the old device fails too, that second error is returned | | Python raises from inside `except`, so the reopen's error wins |
| `FakeAudio` gains `set_input_format`, `feed_input(device, frames)`, `set_default_output`, `outputs()` (names of the outputs opened, in order), and its outputs take real time to write (frames / rate), as a device does | A test-only wrapper | The runners loop on `write`; an instant fake would spin and fill memory. The later session changes (C35, C36) need the same fake |
| Latency is Python's buffer sizes in the cores (`MAX_LAG_S = 0.12`, 10 ms blocks); the device buffer stays C24's 100 ms | Changing `WasapiOutput` | C24's output is shared with `Player`; the ~30 ms feel is a manual check |
| No new crate | | Q5: nothing needed beyond `mt-dsp`, `wasapi`, `windows` |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** (`test_passthrough`, plumbing) A `PassthroughCore` taking stereo 44.1 kHz in and playing 48 kHz stereo: one second of a 300 Hz tone fed in 100 ms blocks leaves at most `MAX_LAG_S` (0.12 s) buffered; the next 10 ms block played has the same sample in both channels and a peak above 5000; with nothing buffered it plays silence.
- **AC-002** (`test_passthrough`, gate) While `closed` is false the voice passes untouched; when it turns true the first block fades (starts below full, ends lower), and after the fade nothing gets through; for `Gate::HOLD_S` (0.3 s) after the last closed block it stays silent, then fades back in and returns to untouched; the times come from the clock passed in.
- **AC-003** (`test_passthrough`, `OwnVoice`) The settings are read at every block: a quiet mic (-40 dBFS) fed for 4 s comes out more than 3 times louder with auto level on than off; volume 2.0 doubles the plain level (±2), volume 0 is silent; at volume 2.0 a loud voice (0.8) never exceeds `AutoLevel::LIMIT` × 32767 + 1; with reduce room off, room sound after a loud voice passes at its plain level, while with it on it is turned down.
- **AC-004** `Passthrough::open` with fake devices plays the mic into the output named (`"speakers"` and `None` are the default output), the same sample on every output channel, keeps playing silence after the mic stops, names `(mic, out)`, and `close` returns with both threads ended; an unknown mic or output is refused with the device error, and on `NotSupported` it is refused as unsupported.
- **AC-005** (`test_cable_relay`) A `RelayCore` with stereo in and out keeps both channels at full level (8000 and -4000); level 0.25 ramps down without a jump (first sample above 7000, never rising) and after 7 blocks of 10 ms plays 2000 and -1000; at most `MAX_LAG_S` stays buffered; a mono cable plays on every output channel, stereo on a mono output is the mean of the two, stereo on four channels fills the first two and leaves the rest silent; a level above 1 plays as 1, below 0 or NaN as 0.
- **AC-006** `Relay::open` refuses to play the cable into itself (Python's message "Âm thanh gốc không thể phát lại vào chính cáp …"), opening nothing; otherwise it plays the cable's sound on the default output at the level read while running, names `(cable, output)`, records `raised` from `raise_own`, and `close` ends both threads.
- **AC-007** (`test_relay_follows_default`) With the default output: `follow_default` returns nothing while the default is unchanged; moves to a new default (`Moved`, names updated, `raised` read again, output opened there once); ignores the cable itself as the default; returns `Unknown` once for a default not among the outputs, then nothing; for a default that fails to open, returns the error, plays on the old device again and does not try it again; returns nothing once closed; never moves a relay opened on a named device.
- **AC-008** On this Windows machine, with VB-Cable installed: a `Passthrough` from the default mic into `CABLE Input` and a `Relay` from `CABLE Output` to the default speakers open and close cleanly (silent: nothing plays into the cable); without the cable or a mic, the tests say SKIP and check nothing.
- **AC-009** Manual (rule 15): with VB-Cable, speak into the real mic with Passthrough on and hear yourself in a meeting app using `CABLE Output` as its mic, with no audible delay and with "Giọng dịch" volume and auto level applied; play a video into `CABLE Input` with Relay on and hear it stereo on the speakers, turning "Giọng gốc" down while it plays without clicks; switch the Windows default output while it plays and hear it move.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-platform/tests/passthrough.rs › core_plays_the_mic_resampled_on_every_channel | `cargo test -p mt-platform --test passthrough core_plays_the_mic_resampled_on_every_channel` |
| AC-002 | crates/mt-platform/tests/passthrough.rs › core_gate_follows_closed_on_the_clock_given | `cargo test -p mt-platform --test passthrough core_gate_follows_closed_on_the_clock_given` |
| AC-003 | crates/mt-platform/tests/passthrough.rs › own_voice_settings_apply_at_every_block | `cargo test -p mt-platform --test passthrough own_voice_settings_apply_at_every_block` |
| AC-004 | crates/mt-platform/tests/passthrough.rs › passthrough_runs_on_fake_devices | `cargo test -p mt-platform --test passthrough passthrough_runs_on_fake_devices` |
| AC-005 | crates/mt-platform/tests/relay.rs › core_keeps_stereo_and_ramps_the_level | `cargo test -p mt-platform --test relay core_keeps_stereo_and_ramps_the_level` |
| AC-006 | crates/mt-platform/tests/relay.rs › relay_runs_on_fake_devices | `cargo test -p mt-platform --test relay relay_runs_on_fake_devices` |
| AC-007 | crates/mt-platform/tests/relay.rs › relay_follows_the_default_output | `cargo test -p mt-platform --test relay relay_follows_the_default_output` |
| AC-008 | crates/mt-platform/tests/relay_wasapi.rs › pipes_open_and_close_on_the_cable | `cargo test -p mt-platform --test relay_wasapi pipes_open_and_close_on_the_cable` |
| AC-009 | manual | Needs a person listening with VB-Cable installed; this machine has no mic and no VB-Cable. Unattended run: chưa làm |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crates are not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no Python import, asset or dependency changes; no new crate
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- Tests never change the default device, a volume or any routing (rule 15); the hardware test plays nothing into the cable and nothing audible.
- `mt/**`, `app.py`, `main.py` stay as they are; the goldens of `mt-dsp` (levels, resample, player, echo) keep their outputs: `FloatStream` only changes visibility.
- `capture()`, `output()`, `default_output()` of `Wasapi`, `FakeAudio`, `NotSupported` keep their behaviour.
- The relay never plays into the cable it records (the same `cable_key`), at open or when following the default.

## Failure modes

- Concurrent use: `follow_default` (a timer thread) against `close` and against the audio threads → `follow_default` and `close` share one lock and a closed relay never opens an output again (AC-007); the core's state changes only under its mutex.
- A device that fails or vanishes while running: the thread that hit the error says it once on stderr and ends; the other keeps going (output: silence) → AC-004.
- A move to a device that fails to open → back on the old one (AC-007).

## Out of scope

- When either pipe runs (session: C35, C36), `session.cable_watch` (the silent-cable notice in `test_cable_relay`, C33/C35) and the timer that calls `follow_default`.
- `volume.raise_own` itself (C27).
- `cable_key`, `cable_input` (C24, already ported and tested).

## Review

- **Recommended and chosen:** code, because `## Public Surface` is not `- none` (new exports `InputStream`, `AudioCapture::input`, `Passthrough`, `PassthroughCore`, `Relay`, `RelayCore`, `Followed`, `Level`, `RaiseOwn`, `Closed`, `mt_dsp::FloatStream`, new `FakeAudio` methods); chosen by the trigger list (low risk, not asked). Security and UI did not fire (risk low, nothing in `areas.sensitive` or `areas.ui`, no untrusted input reaching a shell, path or database).
- **Verdicts:** built-in `code-review high --max-findings all`, round 1 → `.sdlc/.work/findings/2026-12-04-m-relay-passthrough/code-reviewer-r1.md` → FAIL — F2 (high), F1 (medium, bug), F5, F10 (low, bug); F3, F4, F6–F9, F11 low, not bugs. Round 2 (closing check) → `code-reviewer-r2.md` → PASS — no high; R2-3, R2-4 (low, bug) fixed after the round, test first where a test can run, closed by verify; R2-1, R2-2, R2-5, R2-6 low, not bugs.
- **Fixed:**
  - F2 (high) + F5: the hardware test `relay_wasapi.rs` sent the real mic into CABLE Input and played the cable on the speakers, against "the hardware test plays nothing into the cable and nothing audible". The passthrough half now runs closed at gain 0 and the relay at level 0; a machine whose default output or default mic is the cable says SKIP. Test-change deviation; `verify.py red --at ea85363 AC-008` saw it fail without the feature.
  - F1: the pipes played into C24's output with a 100 ms device buffer (PortAudio's high latency, chosen for `Player`), ~100 ms late against Python's low-latency PortAudio streams, and push-to-translate closed ~100 ms late. `AudioOutput` gains `live_output` (default: `output`; `Wasapi`: a 20 ms device buffer) and both pipes use it; `Player`'s `output` is unchanged. Proven by `crates/mt-platform/tests/pipes_review.rs › live_output_keeps_a_short_device_buffer` (30 blocks of 10 ms returned after 210 ms before, at least 250 ms after), seen failing first. This supersedes the Decisions row "the device buffer stays C24's 100 ms" (R2-5; deviation logged).
  - F10: an output under 100 Hz wrote 0-frame blocks and spun; the block is at least one frame (`pipes_review.rs › an_output_under_100_hz_still_plays`, seen failing first). R2-4, the same on the WASAPI input side, has the same guard (no device below 100 Hz to test with).
  - R2-3: `FakeAudio`'s input failed as soon as nothing was queued, against `InputStream::read`'s contract, so a pipe opened before `feed_input` never heard what came after; it now returns an empty block after 5 ms (`pipes_review.rs › a_pipe_hears_what_is_fed_after_it_opened`, seen failing first).
  - F9: doc comments on crate-private helpers became `//` comments. F11: no per-frame `Vec` in the relay's audio path.
- **Tickets:**
  - F3: after a failed move the old device is reopened by name; with two outputs of the same friendly name the first one opens (Python reopened its device entry). The traits have no device id.
  - F4 (Q8, as Python): when the reopen fails too, the relay stays silent and returns only the reopen error.
  - F6 + R2-1: `follow_default` holds the switch lock while it stops the old output and opens the new one (Python's `_switch` too), and `Worker` joins without a deadline, so a render device that stalls without an error (C24's blocking `write`) would hold up `close`, `names` and `raised`.
  - F7 (Q8, as Python): the starting gain is `level()` unclamped (`self.g = float(level())`).
  - F8 + R2-6: a panicking `Level`, `Closed` or clock closure ends that pipe's output thread silently (Python caught exceptions of `level()`); recorded decision: the closures cannot raise; reporting a dead thread is for the session (C35).
  - R2-2: Python keeps float32 after a steady-open `Gate.apply` (it returns `x`), C12's Rust `Gate` returns f64, so passthrough samples can differ by 1 LSB; the Decisions row's "same samples" holds for the relay and `_heard`, not for the passthrough's output. No golden or AC compares them; a tier-4 golden of the passthrough would need this first.
- **Drift and manual checks:**
  - Deviation (test-change): `relay_wasapi.rs` after F2/F5, re-red at Base. Deviation: new test file `pipes_review.rs` and `AudioOutput::live_output` (F1).
  - AC-008's red was recorded with a temporary `todo!()` in `Wasapi::devices` (this machine has no VB-Cable, so the test says SKIP), then `win.rs` restored from a copy; here it reports SKIP.
  - `FakeAudio` outputs now take frames / rate of real time per write (a must-never-break line says its `output()` keeps its behaviour: the frames written are the same, only the timing changed; the existing fake tests still pass).
  - AC-009 (manual, rule 15): with VB-Cable, hear your voice through a meeting app using `CABLE Output` as its mic with no audible delay and with volume and auto level applied; play a video into `CABLE Input` and hear it stereo on the speakers, turning "Giọng gốc" down without clicks; switch the Windows default output and hear it move: **chưa làm** (no mic and no VB-Cable on this machine). F-07 and F-13 are "đạt một phần" until done.

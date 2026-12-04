# C33 · The session's audio-source wrappers in `mt-engine`

## Why

**Request (verbatim):** Port các lớp bọc nguồn âm trong mt/session.py sang crates/mt-engine. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C33 và mục "Quy tắc chung"; .claude/rules/session.md; mã F-04, F-08, F-10, F-11.
Phạm vi: `Plan`; `finalize_on_pause`, `mark_finalize`; `on_demand` và `push_to_talk` (mở kết nối khi nhấn kèm 0,3 giây âm trước đó, giọng thật mờ dần, `TRANSLATE_WAIT_S`); `amplified`; `with_fallback` (tự chuyển sang thu loa, `CAPTURE_SILENT`, `APP_AUDIBLE`); `metered` (mức âm, báo sau 12 giây im lặng); `cable_watch`, `cable_level_notes`, `follow_default`, `own_voice_gate`.
Bằng chứng: các ca `test_push_to_talk`, `test_on_demand`, `test_finalize_on_pause`, `test_metered`, `test_cancel_once`, `test_start_speak_flushes_held_gate_and_starts_plan` chuyển thành test Rust với nguồn âm và đồng hồ giả.
Ngoài phạm vi: lớp `Session` (C35, C36).

The two session changes (C35 Listen, C36 Speak) build their pipelines from the wrappers `mt/session.py` puts around the captured audio (lines 76–162, 252–536 at tag `python-baseline-2026-12-03`, unchanged on `main`) and from the silence hint of `app.py` (`SILENT_LEVEL`, `SILENT_HINT_S`, `_silence_check`). This change ports them to `crates/mt-engine` as stream adapters over the audio type `soniox::speak` already takes, on the platform traits of C23–C30. Evidence tier `test` (`meeting-translator-spec@5e57783:architecture/parity.md`): the Python tests listed in `docs/parity/python-tests.md` for C33 (plus `test_hidden_stream_fallback`'s `with_fallback` part and `test_cable_relay`'s `cable_watch` part, which that file gives to C33) become Rust tests with fake sources and clocks. No manual check belongs to this change.

**The user's words:** None asked (unattended run; "Quyết định trước", the code and the Python tests settle every choice below).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| One module `mt_engine::session` (`session.rs`, `session/sources.rs`, `session/cable.rs`); every wrapper takes and returns `Audio = Pin<Box<dyn Stream<Item = Result<Chunk, AudioError>> + Send>>`, the item `soniox::speak` and `translate` already take | Generic adapter structs per wrapper | One boxed type chains like Python's generators and lets `with_fallback` switch to a stream of another type |
| Every wrapper that reads the time takes `Clock` (`Arc<dyn Fn() -> f64 + Send + Sync>`, the type `speak` uses) | `Instant::now()` inside | Rule 7; the tests drive the clock from the fake source, so they cannot flake as `test_passthrough` does |
| `on_demand` runs its utterance worker inside the same future (`tokio::select!` over the source and the worker), not a spawned task; when the source ends or fails, the open utterance is ended and the worker dropped, as Python cancels its task; an error `run` returns is returned at the next chunk, as Python's `task.result()` | `tokio::spawn` | No `'static`/`Send` bound on `run` and no runtime needed beyond the caller's; dropping is Python's cancel |
| Odd-length audio chunks are an error (`buffer size must be a multiple of element size`, numpy's words) where Python decodes them with `np.frombuffer` (`finalize_on_pause`, `amplified` with a gain, `with_fallback`, `cable_watch`, `metered`) | Dropping the odd byte | Python raises there and the run ends with that error; same outcome |
| `Chunk::Finalize` is never decoded as audio: `with_fallback`, `cable_watch` and `metered` skip it, `amplified`, `push_to_talk` and `mark_finalize` pass it on, `on_demand` drops it | Python's bytes sentinel `b"<finalize>"`, which `with_fallback` would decode as 5 samples | In the session's pipeline nothing before `finalize_on_pause` yields one (it is added after), so no output changes; the Rust enum has no bytes |
| RMS as numpy computes it on float32 (pairwise sum): `mt_dsp::levels`'s private `rms` becomes the public `mt_dsp::rms` | A new f64 RMS | The thresholds (`CAPTURE_SILENT`, `loud_rms`, the meter) are compared on the same numbers as Python; no `mt-dsp` behaviour or golden changes |
| `own_voice_gate` is a closure over C12's `mt_dsp::own_voice_off` and `Translating` (shared as `Arc<Mutex<Translating>>`) with the clock passed in, returned as a `Held` (`Arc<dyn Fn() -> bool>`, the shape of `Passthrough`'s `Closed`) | Porting the rule again | C12 ported the rule and its test (`test_own_voice_gate`); the fade of your real voice is C12's `Gate` inside C30's `Passthrough` |
| The app-side `app_playing(exe)` (mixer check) is ported as `session::app_playing(volume, exe)` on `AppVolume::peaks`/`app_pids`, our own pid left out, a mixer error returned as the check's error | Leaving it to C35 | `with_fallback` and `cable_watch` are only useful with it, and `APP_AUDIBLE` is in scope; it runs on a blocking thread (`spawn_blocking`), as Python's `asyncio.to_thread` |
| `cable_level_notes(cable, raised, volume)` takes the cable's name and `raised` instead of a relay, and asks `AppVolume::app_levels` by the name of the cable's playback end (`cable_input`); a mixer error ends the list as Python's `except Exception` | Taking `&Relay`; `approute.endpoint_id` | Python only reads `relay.names[0]` and `relay.raised`; the endpoint id lookup is C28 (wave B, not merged), and the trait's `device` is the device the platform resolves |
| `follow_default(relay: Arc<Relay>, warn, every_s)` sleeps with `tokio::time::sleep` and calls `Relay::follow_default` on a blocking thread; the three warnings are Python's text | Its own clock | It reads no time, it waits; the test pauses tokio's time |
| Python's `round()` in the notes uses `f64::round_ties_even` | `f64::round` | Python rounds halves to even (rule 8) |
| The 12 s silence hint is `SilenceHint` (`SILENT_LEVEL = 0.2`, `SILENT_HINT_S = 12.0`): the timing of `app.py`'s `_silence_check` and `on_event("level")`; the note text stays with the session/UI (C35) | Porting the note text | Its text depends on the app's settings (source kind, app name), which belong to the session changes |
| `test_cancel_once` becomes `Cancel` (cancel once, idempotent, `run(work)` returns `None` when cancelled) and `finish(close)` (a blocking close on a blocking thread, awaited to the end); a run's cleanup runs after `run` returns and no later `cancel` reaches it | Aborting tasks (`JoinHandle::abort`) | Rust cannot cancel twice into a cleanup, but an abort drops the cleanup future: `Cancel` keeps Python's guarantee that cleanup always finishes |
| `test_start_speak_flushes_held_gate_and_starts_plan` becomes `start_speak(gate, fresh, now, plan, show, start)`: what the old `EchoGate` holds is shown, the gate replaced by the fresh one, then the plan started | Leaving it to the UI change | It is app.py's `_start_dir` order that the review finding was about; C35/C36 and the Tauri side call it |
| `Plan` is a struct with Python's fields and defaults (`Plan::new(src, dst, capture, device, voice_out)`); callables become `Arc<dyn Fn …>`, `live` is `Arc<Mutex<Live>>`, `own` is `Arc<Mutex<OwnVoice>>`, the test hook `source` is `Option<Box<dyn FnOnce() -> Audio + Send>>`, `translation_terms` are Soniox's JSON objects as `Options` holds them | An enum for `capture` | Python's string values are what settings and the UI pass; a later change can narrow it |
| `Chunk` gains `Clone, Debug, PartialEq` | Test-side copies | The tests compare chunks; nothing else changes |
| `mt-engine` depends on `mt-platform` (a workspace crate); no external crate | | Q5: nothing new is needed |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** (`test_finalize_on_pause`) `finalize_on_pause` with `pause_s` 0.3 over 5 quiet, 5 loud (3000), 8 quiet, 2 loud, 2 quiet chunks of 100 ms passes the 22 audio chunks unchanged and adds exactly one `Finalize`, at output index 13; silence before any speech and a pause shorter than `pause_s` add none; an odd-length chunk ends the stream with numpy's error.
- **AC-002** `mark_finalize` passes every chunk unchanged and calls `on_finalize` once per `Finalize`.
- **AC-003** (`test_push_to_talk`) `push_to_talk` with `tail_s` 0.15 over 8 chunks of 100 ms, held at chunks 2 and 3: chunk 1 comes out as silence of the same length, chunks 2–5 as the real audio (4 and 5 are the tail, released 0 and 0.1 s ago), 6–8 as silence, and exactly one `Finalize`, right after chunk 6; the clock is the one passed in.
- **AC-004** (`test_on_demand`) `on_demand` with preroll 0.2 s and tail 0.25 s over 20 chunks of 100 ms, held at 6–8 and 15–16: `run` is called twice, one at a time; the first utterance starts with chunks 4, 5, contains 6–9 and not 12; the second contains 15, 16 and not 1; `sent` gets silence for idle chunks and never a `Finalize`; an error `run` returns is returned by `on_demand` at the next chunk.
- **AC-005** `amplified` reads the gain at every chunk: within 1 % of 1.0 the chunk passes unchanged, else it is scaled and clipped to int16 as `mt_dsp::amplify`; `Finalize` passes.
- **AC-006** (`test_hidden_stream_fallback`, `with_fallback` part) Silent capture while the app plays: after `need` (3) checks of `every_s` in a row it ends the capture and yields the fallback's chunks; a quiet app, audible capture, or a quiet passage (amplitude 33) of an app turned down with gain 4.0 never switch; real silence with gain 4.0 still switches; a capture that ends by itself never starts the fallback; the mixer is asked only when the capture is silent (`CAPTURE_SILENT` 0.001).
- **AC-007** (`test_metered`) `metered` reports the level (0..1 from −60 dBFS) of silence, 3000 and 30000 as 0.0, between 0.5 and 0.8, above 0.95, at most once per `every_s`, and passes the chunks unchanged; `SilenceHint` asks for the hint once after 12 s with no level at or above 0.2 since the start, not before, and a level at or above 0.2 after the hint says to drop it and starts the 12 s again.
- **AC-008** (`test_cable_relay`, `cable_watch` part) `cable_watch` with `need` 3 calls `warn` once when the cable stays silent while something plays, never when nothing plays, and passes every chunk unchanged; `app_playing` on `FakeVolume` is true only for a peak above `APP_AUDIBLE` (0.03) of the exe's pids, or of any pid but ours when no exe is given.
- **AC-009** (`test_app_router`, `cable_level_notes` part; `follow_default`) `cable_level_notes` says our raised level ("…ở 30%…đã đưa về 100%.") and each meeting app on the cable's playback end below `QUIET_APP` (Teams' note names its speaker slider), in exe order, and nothing when neither applies; `follow_default` on a `Relay` over `FakeAudio` warns, in Python's words, when the original moves to a new default device and when that device is unknown, and keeps running.
- **AC-010** `own_voice_gate` keeps your voice off while the key is held, while a translation runs (until `wait_s` after the key was last held, `TRANSLATE_WAIT_S` 10 s by default) and while the voice plays, on the clock passed in; `Plan::new` has Python's defaults (voice "Adrian", catch-up 1.0, voice gain 1.0, translate on, finalize pause 0, no push-to-talk, no recording).
- **AC-011** (`test_cancel_once`) A run stopped and started again in the same tick, and stopped again while it cleans up, is cancelled once and its cleanup finishes once; `finish` returns only after the blocking close has ended, even when the run's `Cancel` fires meanwhile.
- **AC-012** (`test_start_speak_flushes_held_gate_and_starts_plan`) `start_speak` with an `EchoGate` holding " hi" shows that word, replaces the gate with the fresh one and starts the plan given (the same plan, once), in that order.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/session_sources.rs › finalize_on_pause_closes_a_phrase_once | `cargo test -p mt-engine --test session_sources finalize_on_pause_closes_a_phrase_once` |
| AC-002 | crates/mt-engine/tests/session_sources.rs › mark_finalize_reports_each_finalize | `cargo test -p mt-engine --test session_sources mark_finalize_reports_each_finalize` |
| AC-003 | crates/mt-engine/tests/session_sources.rs › push_to_talk_passes_only_while_held | `cargo test -p mt-engine --test session_sources push_to_talk_passes_only_while_held` |
| AC-004 | crates/mt-engine/tests/session_sources.rs › on_demand_connects_per_press | `cargo test -p mt-engine --test session_sources on_demand_connects_per_press` |
| AC-005 | crates/mt-engine/tests/session_sources.rs › amplified_reads_the_gain_per_chunk | `cargo test -p mt-engine --test session_sources amplified_reads_the_gain_per_chunk` |
| AC-006 | crates/mt-engine/tests/session_sources.rs › with_fallback_switches_on_a_hidden_stream | `cargo test -p mt-engine --test session_sources with_fallback_switches_on_a_hidden_stream` |
| AC-007 | crates/mt-engine/tests/session_sources.rs › metered_reports_levels_and_silence_hint | `cargo test -p mt-engine --test session_sources metered_reports_levels_and_silence_hint` |
| AC-008 | crates/mt-engine/tests/session_cable.rs › cable_watch_says_a_silent_cable_once | `cargo test -p mt-engine --test session_cable cable_watch_says_a_silent_cable_once` |
| AC-009 | crates/mt-engine/tests/session_cable.rs › cable_notes_and_follow_default | `cargo test -p mt-engine --test session_cable cable_notes_and_follow_default` |
| AC-010 | crates/mt-engine/tests/session_run.rs › own_voice_gate_and_plan_defaults | `cargo test -p mt-engine --test session_run own_voice_gate_and_plan_defaults` |
| AC-011 | crates/mt-engine/tests/session_run.rs › cancel_once_and_finish_waits | `cargo test -p mt-engine --test session_run cancel_once_and_finish_waits` |
| AC-012 | crates/mt-engine/tests/session_run.rs › start_speak_flushes_held_gate_and_starts_plan | `cargo test -p mt-engine --test session_run start_speak_flushes_held_gate_and_starts_plan` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crates are not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no Python import, asset or dependency changes; no new external crate
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- `mt/**`, `app.py`, `main.py` stay as they are; no golden file changes; `mt-dsp`'s `rms` only changes visibility.
- Constants and user-facing text are Python's at the tag: `CAPTURE_SILENT` 0.001, `APP_AUDIBLE` 0.03, `QUIET_APP` 0.5, `TRANSLATE_WAIT_S` 10.0, `SILENT_LEVEL` 0.2, `SILENT_HINT_S` 12, `finalize_on_pause`'s 0.3 s and 200 RMS, `on_demand`'s 0.3 s preroll and tail, `push_to_talk`'s 0.3 s tail, `with_fallback`'s 1 s × 3, `cable_watch`'s 1 s × 5, `metered`'s 0.1 s, `follow_default`'s 2 s, and the notes' Vietnamese wording.
- Tests open no real device and change no volume, default device or routing (rule 15).
- A wrapper never changes the audio it passes on, except where Python does (silence outside push-to-talk, `amplified`'s gain).

## Failure modes

- Concurrent use: `on_demand`'s utterances run one at a time in press order; the source keeps being read while one runs (AC-004).
- The capture or `run` failing: the error ends the wrapper's stream (or `on_demand`) as Python's exception does (AC-001, AC-004).
- A mixer check that fails: `with_fallback`/`cable_watch` end with its error, as Python's `to_thread` raises; `cable_level_notes` stops listing (AC-009).

## Out of scope

- `Session` and its `_run` (C35, C36), which wires these wrappers, the recorder (`recorded`, `Recorder`, `VoiceRecorder`: C34), `SelfEchoFilter` (C34), `same_device` (C24 already ported it as `mt_platform::device::same_device`).
- The silence note's text and the UI that shows it (C35, UI change).
- `approute.endpoint_id` (C28), `volume.raise_own` (C27).

## Review

- **Recommended and chosen:** code, because `## Public Surface` is not `- none` (the new `mt_engine::session` module, `mt_dsp::rms`, `mt-engine` depending on `mt-platform`); chosen by the trigger list (low risk, not asked). Security and UI did not fire (risk low, nothing in `areas.sensitive` or `areas.ui`, no untrusted input reaching a shell, path or database).
- **Verdicts:** built-in `code-review high --max-findings all`, round 1 → `.sdlc/.work/findings/2026-12-04-m-session-sources/code-reviewer-r1.md` → FAIL — F1, F2 (medium, bug), F3 (low, bug); F4 low, not a bug. Round 2 (closing check on the fixes and the whole module) → `code-reviewer-r2.md` → PASS — every round-1 finding gone, no new bug; R2-1..R2-5 low, not bugs.
- **Fixed:**
  - F1: after `with_fallback` switched to the fallback, and after `cable_watch` warned, an error from the stream passed on did not end the wrapper's stream (Python's generator ends at its first exception). Both now go through one helper that drops the stream after an error. `crates/mt-engine/tests/session_review.rs › an_error_of_the_fallback_ends_with_fallback` was seen failing first (`audio 9` after the error); `› an_error_after_the_warning_ends_cable_watch` covers the second instance (written after the fix; its first version was masked by the first half's failure and a stale fake clock).
  - F2: `app_playing(volume, Some(""))` looked for an exe with an empty name; Python's `if exe` makes it any app but us (`› an_empty_exe_is_any_app_but_us`, seen failing first).
  - F3: `Cancel` is documented as one per run, as Python's task per start (`› a_cancelled_cancel_stays_cancelled`).
  - F4, R2-2, R2-3, R2-4, R2-5: comments (`level()`, the module doc, private items as `//`), the review test file's header and one behaviour per test.
- **Tickets:**
  - R2-1: `push_to_talk` passes an upstream `Chunk::Finalize` on unchanged; Python would turn its bytes sentinel into silence while the key is up. Recorded in Decisions; the session's pipeline adds finalize requests only after these wrappers, so nothing changes today. C35/C36 should keep it that way or revisit.
  - `follow_default` sleeps on tokio's timer, not on the injected clock (it reads no time); its test pauses tokio's time.
  - `on_demand`'s `run` returning `Ok` is the normal case; a panic in `run` unwinds through `on_demand` (Python would log the exception at the next chunk).
- **Drift and manual checks:**
  - Deviations: the `amplified` test gave four gains for five chunks (Python reads the gain for the finalize request too) and `cargo fmt` reflowed the three test files after the red step; each was re-run red at Base (`verify.py red --at 8eae2c3`). New test file `session_review.rs` for round 1.
  - Verify ran red twice on `golden_echo` of `mt-dsp` (`STATUS_ACCESS_VIOLATION` under the full run, the flaky crash noted in C24/C25; it passed 8 of 8 runs alone, and this change only makes `rms` public there) and once on an `unused_mut` lint; each rerun passed.
  - No manual check belongs to this change (tier `test`).

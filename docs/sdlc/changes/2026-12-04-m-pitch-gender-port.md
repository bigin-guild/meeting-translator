# C21 · Port pitch and voice gender `mt/pitch.py` to `mt_dsp::pitch`, wired into `speak()`

## Why

**Request (verbatim):** Port mt/pitch.py sang crates/mt-dsp và nối vào chọn giọng của `speak()`. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C21 và mục "Quy tắc chung"; mã F-23.
Phạm vi: `f0_frames`, `sentence_gender`, `Tape`, `Genders` (speech, flush, gender, settled, stats) với mọi ngưỡng giữ nguyên; thay nguồn giới tính giả của C16 bằng bản thật; sự kiện `pitch`.
Bằng chứng: tầng 4 trên giọng tổng hợp hư cấu ở các cao độ quanh ngưỡng (F0 từng khung trong ngưỡng, kết luận nam hay nữ giống hệt); golden cho `Genders` trên chuỗi F0 hư cấu. Các ca `test_pitch_gender`, `test_voice_by_sentence_pitch`, `test_voice_by_gender_flow` có mặt.
Ngoài phạm vi: đổi ngưỡng.

F-23 (`meeting-translator-spec@5e57783:product/feature-inventory.md`) reads each meeting speaker in a voice of their own kind, a man's or a woman's, judged by the pitch of their voice. C16 (PR #22) ported `speak()` with the gender source as a seam (`GenderSource`) and only fakes behind it; this change ports the real measurement of `mt/pitch.py` at tag `python-baseline-2026-12-03` (unchanged since) and puts it behind that seam. The run log's notes for C21 apply: `mishear` gets its `pcm` once there is a tape; the real measurement must not block the audio pump through the shared mutex; the fake source's `flush` measures nothing (goldens of C16 keep their fake). Evidence: parity tier 4 for `f0_frames` and `sentence_gender` on fictional synthetic voices, tier 1 for `Tape` and for `Genders` on fictional F0 sequences, tier 2/3 for `speak()` against fake servers (`meeting-translator-spec@5e57783:architecture/parity.md`; rules from `meeting-translator-spec@5e57783:handoff/loi-rust.md` "Quy tắc chung").

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Autocorrelation is computed directly, only at the lags read (0 and `rate/F0_MAX - 1 ..= rate/F0_MIN + 1`, Python's slice `r[lo-1:hi+2]` mirrored), not through an FFT. The frame's mean and RMS follow numpy (the int16 sum is exact in any order; `np.mean(fr*fr)` is numpy's pairwise sum) | An FFT crate (`rustfft`) | No FFT crate is in Q5. The direct sum differs from numpy's FFT only in the last bits of each lag's value; a frame's F0 is `rate / lag` with an integer lag, so it is exact unless two lags tie within rounding. The tier-4 golden measures it; target 0 Hz |
| `Genders` in Rust is two-phase: `speech` and `flush` return the stretch now due for measuring (`Stretch`), and `measured(speaker, hz)` adds its frames and judges. `mt_engine`'s `PitchSource` measures the stretch between the two | `Genders` holding the `Tape` and measuring inside `speech` | The tier-1 golden drives `Genders` with fictional F0 per stretch (the request's "chuỗi F0 hư cấu"), and the engine can copy the audio from the tape and measure it without holding the tape's lock |
| `GenderSource` methods take `&self` (`Send + Sync`), and the source gets `audio(start_ms, end_ms)`. `speak()` keeps it beside the shared state, not inside it: the audio pump writes to the tape under the tape's own lock only; `sentence()` copies the samples and measures with no lock held; a speaker's stretch (at most about `MEASURE_MS` plus one word) is measured under the genders' lock, never under the shared state's | Keeping `Box<dyn GenderSource>` inside `Shared`'s mutex | Run log note for C21: with the source inside the shared mutex, a sentence measured for the voice would hold up every audio chunk and every STT event. The three test fakes and the CLI's source change to `&self` (counters behind a `Mutex`) |
| `speak()` still takes the source as an argument; the CLI passes `PitchSource::default()` instead of its `NoPitch`, as `main.py`'s `speak()` always builds `pitch.Tape()` | Building the source inside `speak()` | The golden harnesses of C16–C18 replace `mt.pitch` from outside in Python and need the same seam in Rust |
| `mishear` carries `pcm`: the tape's audio from `max(0, start_ms - 500)` to `end_ms + 500`, little-endian PCM16; empty when either time is missing (`MISHEAR_CLIP_PAD_MS = 500`) | Leaving it `None` | Python's `speak()` attaches it to every `mishear` (run log note for C21) |
| `PitchStats` and `SentencePitch` move to `mt_dsp::pitch` and `mt_engine::soniox::speak` re-exports them unchanged | Two copies of the same structs | One definition; fields as before |
| mt-engine depends on mt-dsp (a crate of this workspace) | | `PitchSource` needs `Tape`, `Genders`, `f0_frames`. No new external crate |
| Python quirks kept (rule 1, Q8): `Tape.write` of an odd byte count raises in Python (`np.frombuffer`); Rust drops the odd byte. `Tape.get` with NaN times raises in Python (`int(nan)`); Rust's `as i64` gives 0. Neither happens in the app (audio chunks are whole samples, times come from Soniox) | | Recorded as tickets, not ported crashes |
| Golden `tests/golden/pitch_golden.py` over `pitch_cases.json`: `frames` (tier 4: an int16 input file, the F0 of every frame as a float64 file, the `sentence_gender` triple in the manifest), `tape` scripts (writes of counting samples, each `get` recorded as runs of consecutive values, so the manifest holds them exactly and small), `genders` scripts on fictional F0 (each measured stretch yields one frame per 20 ms hop from a timeline of `[start_ms, end_ms, hz]`; the script records every op's changed speakers and their stats and `settled`, then every speaker's at the end). Signals add `voice` (`tests/app_test.py`'s `_voice_like`) and `rumble` (the noise of `test_pitch_gender`) to tier 4's kinds | Recording `Genders` internals | Every decision is compared without exposing internals; the budget of tier 4 (512 KiB with the manifest) holds |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given `tests/golden/pitch.json` and its audio files, when `cargo test` runs, then `mt_dsp::pitch::f0_frames` gives as many voiced frames as Python and each frame's F0 within `MAX_ABS_DIFF_HZ` of Python's (target 0), and `sentence_gender` gives Python's gender, rounded median and frame count exactly, for: synthetic voices at 100–240 Hz, voices around every threshold (`THRESHOLD_HZ` 160, `SENTENCE_MALE_HZ` 125, `SENTENCE_FEMALE_HZ` 190, `SHORT_MALE_HZ` 130, `SHORT_FEMALE_HZ` 200), short sentences (fewer than `MIN_FRAMES`, at least and below `SHORT_FRAMES`), silence, rumbling noise, a signal shorter than one frame, empty input, and another rate (8 kHz).
- **AC-002** Given the recorded `tape` scripts, `Tape::get` returns Python's samples exactly: across the ring's wrap, a chunk longer than the ring, a span before the kept window or not yet written, an empty or reversed span, fractional milliseconds, and `total`.
- **AC-003** Given the recorded `genders` scripts on fictional F0, every op's changed speakers, each speaker's stats (rounded median, frames, verdict) and `settled` equal Python's: words merged within `MERGE_GAP_MS`, a stretch measured once `MEASURE_MS` long, a new speaker flushing the last, `flush`, a stretch with no voiced frame, fewer than `SPEAKER_MIN_FRAMES` frames, the hysteresis keeping and flipping a verdict, `SETTLED_FRAMES`, the `KEEP_FRAMES` window, a median ending in .5 (ties to even), and `gender`/`settled` of no speaker and of an empty one.
- **AC-004** `test_pitch_gender` ported (`crates/mt-dsp/tests/pitch.rs`): synthetic voices at 100–240 Hz measure within 8 Hz; silence and rumbling noise give no frame; the tape returns audio by stream times across the ring's wrap; `Genders` on a man's and a woman's audio give "m" and "f"; a speaker is settled from `SETTLED_FRAMES` frames with a verdict; `sentence_gender`'s clear, in-between, too-short and short-but-clear sentences.
- **AC-005** `test_voice_by_gender_flow` ported: `speak()` with `PitchSource`, diarizing, three sentences of a man, a woman and the man (fictional audio) are read as Daniel, Maya, Daniel; `pitch` events report both speakers ("m" under 140 Hz, "f" over 190 Hz), each logged again only when it moved `PITCH_LOG_STEP_HZ` or the verdict changed; `voice_pick` reports speaker, gender, voice, `by` "dst" and `from` "sentence" per sentence.
- **AC-006** `test_voice_by_sentence_pitch` ported: a man and a woman under one speaker, all read after both spoke: the sentences are read as Daniel, Maya, Daniel, and the short "Yes." in the speaker's voice (Daniel); `voice_pick` says `from` sentence, sentence, sentence, speaker with genders m, f, m, m and a measured hz each.
- **AC-007** With a repair, `speak()`'s `mishear` carries the tape's audio of the sentence with 500 ms around it, cut to what was sent (port of `test_mishear`'s `pcm` assertion: 1 s sent, sentence at 0.1–1.5 s → the whole second).
- **AC-008** While `PitchSource::sentence` measures 30 s of taped audio on one thread, `write` on another thread returns without waiting for it.
- **AC-009** Given the corpus, `python tests/golden_test.py` finds `tests/golden/pitch.json` and its audio files equal to what `mt/pitch.py` produces now.
- **AC-010** A drifted frame file or op is reported by its case id, a stray or changed audio file is reported, regenerating under the recorded label only adds cases, a malformed corpus is refused, the golden stays within its budget, and the corpus has a case for each Python test (`test_pitch_gender`, and the threshold edges of AC-001/AC-003).

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-dsp/tests/golden_pitch.rs › frames_match_python_golden | `cargo test -p mt-dsp --test golden_pitch frames_match_python_golden` |
| AC-002 | crates/mt-dsp/tests/golden_pitch.rs › tape_scripts_match_python_golden | `cargo test -p mt-dsp --test golden_pitch tape_scripts_match_python_golden` |
| AC-003 | crates/mt-dsp/tests/golden_pitch.rs › genders_scripts_match_python_golden | `cargo test -p mt-dsp --test golden_pitch genders_scripts_match_python_golden` |
| AC-004 | crates/mt-dsp/tests/pitch.rs › test_pitch_gender | `cargo test -p mt-dsp --test pitch test_pitch_gender` |
| AC-005 | crates/mt-engine/tests/soniox_pitch.rs › test_voice_by_gender_flow | `cargo test -p mt-engine --test soniox_pitch test_voice_by_gender_flow` |
| AC-006 | crates/mt-engine/tests/soniox_pitch.rs › test_voice_by_sentence_pitch | `cargo test -p mt-engine --test soniox_pitch test_voice_by_sentence_pitch` |
| AC-007 | crates/mt-engine/tests/soniox_pitch.rs › mishear_carries_the_taped_audio | `cargo test -p mt-engine --test soniox_pitch mishear_carries_the_taped_audio` |
| AC-008 | crates/mt-engine/tests/soniox_pitch.rs › writing_audio_does_not_wait_for_a_measurement | `cargo test -p mt-engine --test soniox_pitch writing_audio_does_not_wait_for_a_measurement` |
| AC-009 | tests/golden_test.py › test_pitch_golden_matches_python | `python tests/golden_test.py` |
| AC-010 | tests/golden_test.py › test_pitch_drift_and_files_are_reported, test_pitch_regenerating_only_adds_cases, test_pitch_bad_corpus_is_refused, test_pitch_stays_small_and_write_keeps_the_budget, test_pitch_corpus_covers_the_python_tests_and_edges | `python tests/golden_test.py` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crates are not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes (mt-engine's new dependency is the workspace's own mt-dsp)
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing new is sent anywhere; `mishear`'s `pcm` stays in the process (`#[serde(skip)]`)

## Must never break

- `mt/pitch.py`, `mt/soniox.py`, `app.py`, `main.py` and every other file under `mt/` stay as they are (handoff rule 1); every threshold and time is copied unchanged (rule 5).
- The recorded outputs of every existing golden file in `tests/golden/` do not change (the `soniox_speak`, `soniox_relay` and `cli` goldens still pass with their fake or real sources).
- Writing the audio never waits for a pitch measurement (AC-008); a sentence is measured with no lock held. A speaker's stretch (about `MEASURE_MS` of audio) is measured under the shared and genders' locks (never the tape's), so a new connection's restart can't fall between a measurement and its report, and an STT word arriving meanwhile waits for it, as everything waits on Python's one loop.
- No new external crate; corpus signals are synthetic (no recorded speech, no real names).

## Failure modes

- Concurrent use: the pump writes the tape while the voice worker and the STT side measure (AC-008); lock order is shared state → genders → tape, never the reverse.

## Out of scope

- Changing any threshold (request). Feeding `pitch`/`voice_pick` to the echo gate (C36). The session's use of `mishear` audio (saving WAVs, C35/C36).
- The `Voices` assertions inside `test_pitch_gender` (ported with `voices`, C14).

## Review

- **What fired and ran:** code review (the change exports `mt_dsp::pitch` and `PitchSource`, changes `GenderSource`, and touches more than five files), built-in `code-review` at `high --max-findings all`, chosen without asking (low risk). Security and UI did not fire (risk low; no path in `areas.sensitive` or `areas.ui`; no untrusted input reaches a shell, path or database).
- **Round 1: FAIL** (`.sdlc/.work/findings/2026-12-04-m-pitch-gender-port/code-reviewer-r1.md`), five findings, none high; the port of `f0_frames`, `sentence_gender`, `Tape` and `Genders` was found to match `mt/pitch.py`:
  - F1 (medium, bug): `genders.flush()`/`speech()` ran outside the shared lock and their `report` inside it, so on a multi-thread runtime a new connection's `restart` could fall between them and log a `pitch` event with no Hz for a speaker. Flush or speech and the report now run under the shared lock (the sentence is still measured with no lock held). No test reaches it: the race needs two runtime threads, and the workspace's tokio has no `rt-multi-thread` for mt-engine (the CLI runs current-thread), so it is fixed by construction and recorded here.
  - F2 (low): the measurement runs on the CLI's one runtime thread. Ticket (as G1).
  - F3 (low): direct autocorrelation costs more than numpy's FFT. Ticket (as G1).
  - F4 (medium): AC-008's test compared wall-clock times. Now structural: 50 ms of one-sample writes must all return before a 30 s measurement ends; shown to fail against a version that holds the tape lock while measuring; fresh red at Base.
  - F5 (low): private helpers carried doc comments; now plain comments.
- **Round 2: PASS** (`code-reviewer-r2.md`), four findings, none high, none a bug. Tickets:
  - G1 (medium): measure release timings of a 20–30 s sentence; if it stalls the pump, scan only the lags the peak search reads or move measurement to `spawn_blocking`.
  - G2 (low): AC-008's test assumes a 30 s measurement outlasts 50 ms of writes (about 1 s in the debug build verify runs); under `--release` on a fast machine it may not.
  - G3 (low): parity is exact on the fictional corpus; on real speech a last-bit difference from numpy's FFT could flip a near-tie (peak, octave check). Add a real-speech-like corpus when one can be committed without meeting content.
  - G4 (low): `Tape::write` drops an odd trailing byte (Python's `np.frombuffer` raises); carry it over or refuse odd chunks.
- **Verify:** passing after the fixes (full `test` and `lint`).
- **Drift:** deviations in the state file (locked-test changes with a fresh red at Base, the golden audio files named one by one, the must-never-break wording).
- **Manual checks:** none for this change (no hardware, no window).
- **Golden:** `tests/golden/pitch.json` and `tests/golden/audio/pitch/` are new (label `python-baseline-2026-12-03`; 29 frame cases, 565 frames, largest difference 0 Hz; 3 tape and 11 genders scripts; 501 042 bytes of the 512 KiB budget); no other golden file changed.
- **Provisional thresholds:** none (`MAX_ABS_DIFF_HZ = 0.0`).
- **Lessons filed:** None.

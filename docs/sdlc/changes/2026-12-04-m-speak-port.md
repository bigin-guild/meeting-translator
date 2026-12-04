# C16 · `speak()` in `mt_engine::soniox::speak`: final translations gathered into sentences and read per speaker, with tier-2/3 goldens

## Why

**Request (verbatim):** Port chuỗi "dịch rồi đọc" `speak()` của mt/soniox.py sang crates/mt-engine: gom bản dịch đã chốt thành câu, chọn giọng, đọc từng câu. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C16 và mục "Quy tắc chung"; .claude/rules/engines.md; mã F-20, F-22.
Phạm vi: chỉ đọc bản dịch đã chốt; gom câu bằng `SentenceBuffer` theo dấu câu, khoảng lặng và độ dài; bỏ từ đệm và câu lặp do cắt ngang trước khi đọc; mỗi người nói một giọng (C14) với nguồn giới tính là một tham số (bản thật nối ở C21); `_Feed`, `_Gate`; sự kiện `voice_pick`. Đường một giọng, công tắc chồng tắt.
Bằng chứng: phát lại tin nhắn STT hư cấu với server TTS giả → danh sách câu được đọc, giọng của từng câu và chuỗi sự kiện giống bản Python. Các ca `test_voice_skips_fillers`, `test_cut_off_repeats_read_once`, `test_voice_per_speaker`, `test_voice_by_gender_flow` (với giới tính giả) có mặt.
Ngoài phạm vi: đổi ngôn ngữ khi đang chạy và đọc lại câu (C17), hai giọng chồng (C18), echo guard (C20, nối ở C36).

`speak()` is the translated voice of both directions (F-20 voice, F-22 one voice per speaker, `meeting-translator-spec@5e57783:product/feature-inventory.md`): it runs the STT client (C11), gathers final translations into sentences, drops fillers, backchannels and repeated cut-off fragments (C02), picks each sentence's voice (C14) and reads it through the warm TTS connection (C15). The Rust engine must read the same sentences in the same voices, with the same events, as `mt/soniox.py` at tag `python-baseline-2026-12-03` (unchanged since). Rules from `meeting-translator-spec@5e57783:handoff/loi-rust.md` "Quy tắc chung"; evidence tiers 2 and 3 (`docs/parity/protocol.md`, section `speak()`).

**The user's words:** None asked (unattended run). The API key stays a caller's parameter (rule 10), as in C11 and C15.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Recording: `tests/golden/soniox_speak_golden.py` runs `mt.soniox.speak` unchanged against a fake STT server playing a script (`{"after": n, "after_said": k, "send": [...]}`: after n audio frames and k TTS streams answered) and a fake TTS server answering every stream (75 bytes of audio, then `terminated`, or an `error_code` for the streams in `tts_errors`); only `STT_URL`, `TTS_URL`, `usage` and `pitch` are patched. The Rust test plays the same scripts with Rust fakes; `cargo test` never runs Python | Driving time with a virtual clock | `speak()` waits with `asyncio.wait_for`; gating each step on what was read (`after_said`) makes the result independent of timing, and the flushes by silence still show in what is read. 5 Python and 3 Rust runs gave the same output |
| Golden layout: the STT configuration, what the TTS server received per connection, then the STT side's events and the voice's events as two separate ordered lists, then how `speak` ended | One merged event list | Which side emits first depends on timing; within each side the order is fixed |
| The gender source is a trait, `GenderSource` (`write` the audio sent, `speech`, `flush`, `gender`, `settled`, `stats`, `sentence`), passed in as `Box<dyn GenderSource>`; the goldens use a fake (verdict from a speaker's first word, hz per word from a list, `flush` measures nothing, a sentence's gender by its span's start), patched into Python as `mt.pitch` | Porting `mt.pitch` now | Request: the real source comes with C21. The fake's `flush` returning nothing keeps every `pitch` event on the STT side, so the lists stay deterministic |
| API: `speak(Speak { stt, tts, api_key, options, voice, flush, live, clock }, audio, genders, stt_meter, tts_meter, emit) -> Result<(), SpeakError>`; `Live { voice, tts_speed, speak_same, voice_per_speaker, voice_by_gender }` behind `Arc<Mutex<_>>` read for every item and sentence; `Flush { idle 1.2 s, end 0.2 s, burst 0.15 s, min_chunk 12 }` as Python's defaults; `PITCH_LOG_STEP_HZ = 5`; `Feed` and `Gate<T>` public for C17's relay | Reading the meters' file or `Live` from settings | Rule 5 (constants copied), rule 7 (the clock is a parameter: `Repeats` and the feed's `t0` read it); meters and settings belong to C09/C06 |
| Kept from Python (rule 1, Q8): a Soniox TTS error (`error_code`, Python's `RuntimeError`) is an `error` event and the next sentence is read; another TTS failure (refused handshake, unreadable message) stops the voice and `speak` returns it after the STT stream ends; a failing STT connection or audio source stops the voice at once, the backlog unread; the worker closes the TTS connection on every path | | Same outcomes as Python's worker task and `_Relay` |
| One connection only: `_Relay`'s switch, `Live.langs`, `replayers`, `_Tracks` and `echo` are left out; `speak` builds the single-connection path from `Feed` (the audio and the time of its first sample, asked by the STT client as `T0::Ask`) and an open `Gate` | Porting `_Relay` now | C17 owns the switch and replay, C18 the overlap, C20/C36 the echo check |
| `repair` is passed to the STT client unchanged, but a `mishear` event's `pcm` (the sentence's audio from the tape) is not attached: there is no tape before C21 | Dropping `repair` | Out of scope with the tape; ticket |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given each session of `tests/golden/soniox_speak.json`, when `cargo test` runs `mt_engine::soniox::speak::speak` against Rust fake STT and TTS servers playing that session's script with the fake gender source, then the STT configuration, every TTS stream configuration (voice, language, speed) and text, the STT side's events, the voice's events (`tts_start`, audio length, `tts_end`, `voice_pick`, `error`) and the result are what `mt/soniox.py`'s `speak()` gave, each list in order.
- **AC-002** Given the corpus, when `python tests/golden_test.py` runs, then `tests/golden/soniox_speak.json` matches what `mt/soniox.py` produces now, case by case.
- **AC-003** The corpus has sessions taken from `test_voice_skips_fillers`, `test_cut_off_repeats_read_once`, `test_voice_per_speaker` (on and off) and `test_voice_by_gender_flow` (their translation texts appear in those tests), and sessions for: endpoint flush, decimals kept whole, several sentences in one piece, a late translation keeping its speaker's voice, the voice by the sentence's own pitch (another kind for one sentence, the speaker's verdict for a short one), a settled speaker, pitch logged only on a step of 5 Hz or a new verdict, voice by the original's speaker and by the translation's, a speaker change flushing pending text, flushes after silence (idle, burst, sentence end) and at the end of the stream, speaking same-language speech on and off, no translation, voice off, speed, a TTS error, and a run-on sentence cut at 220 characters; and `_Feed` and `_Gate` scripts (first audio sets `t0`, an empty chunk, only the end; open, held then released, an empty release).
- **AC-004** A drifted golden output is reported by its case id and step; regenerating under the recorded label only adds cases; a session with an unknown or missing field, an unknown `Live` field, an int speed, no STT step, a step without `send` or with an unknown field, a non-int `after`, a TTS error number below 1, or a malformed pitch spec, a feed script not ending with `null` or with an unknown op, a gate op that is unknown or calls an unknown callback, and a repeated id are refused.
- **AC-005** `Feed` and `Gate` give, for each script of the corpus, what `_Feed` (its `t0` after each put and the chunks it yields up to the end) and `_Gate` (each callback's calls in order, held until released) gave.
- **AC-006** When the STT connection fails (a Soniox `error_code`) while a translation waits to be read, `speak` returns that error in Python's words and the waiting translation is not read.
- **AC-007** When the audio source fails, `speak` returns the source's error.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/soniox_speak.rs › sessions_match_python_golden | `cargo test -p mt-engine --test soniox_speak` |
| AC-002 | tests/golden_test.py › test_soniox_speak_golden_matches_python | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_soniox_speak_corpus_covers_the_scenarios_and_the_python_tests | `python tests/golden_test.py` |
| AC-004 | tests/golden_test.py › test_soniox_speak_drift_names_the_case_and_step_and_regenerating_only_adds, test_soniox_speak_bad_corpus_is_refused | `python tests/golden_test.py` |
| AC-005 | crates/mt-engine/tests/soniox_speak.rs › feeds_match_python_golden, gates_match_python_golden | `cargo test -p mt-engine --test soniox_speak` |
| AC-006 | crates/mt-engine/tests/soniox_speak.rs › a_failing_stt_connection_ends_speak_with_its_error_and_reads_nothing_more | `cargo test -p mt-engine --test soniox_speak` |
| AC-007 | crates/mt-engine/tests/soniox_speak.rs › a_failing_audio_source_ends_speak_with_its_error | `cargo test -p mt-engine --test soniox_speak` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crate is not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes, and no crate is added
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing new is sent; tests reach only 127.0.0.1

## Must never break

- `mt/soniox.py`, `app.py`, `main.py`, every other file under `mt/` and `tests/mock_test.py` stay as they are (handoff rule 1).
- The recorded outputs of every merged golden file (`text`, `fillers`, `events`, `pace`, `stretch`, `resample`, `levels`, `player`, `captions`, `transcript`, `soniox`, `soniox_client`, `soniox_tts`, `voices`) do not change.
- C11's STT client and C15's TTS client keep their behaviour and goldens.
- No test reaches anything but 127.0.0.1: no Soniox, no paid API. The API key is never logged or put in an error, event or golden (the goldens' key is the fictional `test-key`).
- Only final translations are read; event names and payloads stay C03's; no crate outside Q5 (none is added).

## Failure modes

- A failing STT connection or audio source mid-session → AC-006, AC-007 (the voice stops, the backlog is not read).
- Soniox refusing one sentence (`error_code`) → AC-001 (`tts-error` session: an `error` event, the next sentence read).
- Concurrency between the STT side and the voice worker (shared voices and pitch state) → AC-001 (the `after_said` sessions, stable over repeated runs).

## Out of scope

- The language switch (`_Relay`, `Live.langs`, `target`), lines read again (`_replay`, `replay_once`, `Live.replayers`): C17. Two overlapping voices (`_Tracks`, `Live.overlap`): C18. The echo check and `echo` events, `on_tokens`: C20/C36. The real pitch measurement and tape (`mt.pitch`), and with it a `mishear` event's `pcm`: C21. Usage meters' file: C09.

## Review

- **What fired and ran:** code review (`## Public Surface` lists the `mt_engine::soniox::speak` exports), built-in `code-review` at `high --max-findings all`, chosen without asking (low risk). Security did not fire (risk low; no `areas.sensitive` path; the API key is only passed to C11's and C15's clients, which keep it in the `Authorization` header). UI did not fire.
- **Code round 1: FAIL** (`.sdlc/.work/findings/2026-12-04-m-speak-port/code-reviewer-r1.md`), no correctness bug found in `speak.rs` against Python; my ratings:
  - F2 (medium, bug): AC-006's test hung on the 0.15 s burst flush ("Pending words" is 13 characters), so a slow runner could read it before the STT error. Fixed: a pending text below `min_chunk` (1.2 s idle flush).
  - F4 (low, bug): the harness's field error listed valid optional fields. Fixed: unknown and missing named apart, tested.
  - F5 (low, bug): the drift test's last assertion had a redundant `or`. Fixed.
  - F1 (low): the golden JSON was not intent-added; staged with the change. F3 (low): a stuck step was reported as a session timeout; fixed with the round-1 fixes. F6, F7: tickets.
- **Code round 2: PASS** (`code-reviewer-r2.md`, no high). Its bugs were fixed after it, test first where a test can reach them, closed by verify: R2-F1 (medium: on Windows the Python step wait counted 2000 × 5 ms sleeps, ~31 s with the 15.6 ms timer; now a clock deadline), R2-F2 (one deadline for all steps in both harnesses), R2-F3 (pitch and STT-step errors name only the wrong fields; a step without `send` says so), R2-F4 (each error message checked, with an `else` branch), R2-F6 (`hz` must be a non-empty list of ints, `settled` a bool), R2-F5 (a blank speaker label is not a speaker change, as Python's `if next_speaker`; no test: the STT client never emits a blank label, as Python's `if spk`). R2-F7: the state file is staged by Ship.
- **Tickets:**
  - With `repair` set, a `mishear` event carries no `pcm` (Python attaches the tape's clip, `b""` without times): comes with the tape in C21 (F6).
  - The gender source runs under the shared `std::sync::Mutex` on async tasks (`pick`, the audio pump); fine for the fake, C21's real measurement should not block the pump (F7).
  - The golden's fake pitch `flush` measures nothing, so `report(genders.flush())` in `pick` and at an endpoint is exercised only with an empty list; the real flush path is C21's to cover.
  - `Live.overlap`, `langs`, `replayers` and `echo` are not ported (C17, C18, C20/C36); `speak` takes one connection.
- **Drift:** deviations in the state file: the implementation and golden were written before the red step and set aside for it; `cargo fmt` of the locked test; locked tests changed in both rounds, each with a fresh red at Base.
- **Manual checks:** none required by an AC. Not done ("chưa làm"): reading translated sentences through the real Soniox STT and TTS over `wss://` and hearing the voices per speaker (needs a real key and spends money; handoff rule 4).
- **Golden:** `tests/golden/soniox_speak.json` is new (label `python-baseline-2026-12-03`, 21 sessions, 3 feeds, 3 gates); no other golden file changed. 5 Python runs and 3 Rust runs gave the same output.
- **Lessons filed:** None (the layout and the `after_said` rule are in `docs/parity/protocol.md`).

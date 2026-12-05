# C10 · Soniox STT messages to events as a socket-free state machine in `mt_engine::soniox`, with tier-2 replay goldens

## Why

**Request (verbatim):** Dựng bộ parity tầng 2 (phát lại sự kiện) và port phần biến tin nhắn Soniox STT thành sự kiện của mt/soniox.py sang crates/mt-engine, dưới dạng máy trạng thái không đụng mạng. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C10 và mục "Quy tắc chung"; architecture/parity.md tầng 2; docs/soniox-pipeline.md của repo này; mã F-02, F-46 (phần phát hiện).
Phạm vi: phần xử lý token của `_transcribe` và `translate`: thứ tự nguồn rồi bản dịch, chốt và chưa chốt, `speaker` và `dst_speaker`, `pause` (`PAUSE_BREAK_MS`), `endpoint`, `fin`, `same` và `same_partial`, `language`, mốc thời gian âm thanh, `_split_at_end`, `_tail_span`, `SENTENCE_ENDS`; `_Mishear` (`final`, `boundary`, `resolve`, `MISHEAR_MAX_WORDS`, giới hạn 2 giây) với một hàm sửa giả.
Bộ kiểm: file JSONL hư cấu gồm các tin nhắn Soniox; một script Python đưa chúng qua bản gốc và ghi chuỗi sự kiện; test Rust đưa cùng file qua máy trạng thái và so từng sự kiện, bỏ qua thời gian.
Corpus phải có: tiếng Việt có dấu, đổi ngôn ngữ giữa câu, hai người nối nhau dưới 0,5 giây, lời đã ở ngôn ngữ đích, câu dài không ngắt, từ đệm và nói lắp, câu bị nghe nhầm ngôn ngữ ở đầu. Các ca `test_soniox_*`, `test_same_language`, `test_no_translation`, `test_mishear*`, `test_t0_asked_at_first_sample`, `test_language_hints` có mặt.
Lưu ý: tách xử lý khỏi socket là cách làm đề xuất để tầng 2 chạy được không cần mạng; nêu trong Decisions.
Ngoài phạm vi: WebSocket (C11), gọi AI sửa câu (C32).

Every caption, transcript line and spoken sentence starts as Soniox tokens turned into events (F-02; the mishear detection of F-46, `meeting-translator-spec@5e57783:product/feature-inventory.md`). The Rust engine must turn the same server messages into the same events, in the same order, as `mt/soniox.py` at tag `python-baseline-2026-12-03` (unchanged since). Evidence is parity tier 2, event replay (`meeting-translator-spec@5e57783:architecture/parity.md`); rules from `meeting-translator-spec@5e57783:handoff/loi-rust.md` "Quy tắc chung"; pipeline background in `docs/soniox-pipeline.md` §4–5.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| The token handling is a state machine with no socket: `soniox::Transcriber` takes one server message (its JSON text) at a time and hands each output to a callback; `finish()` is the end of the stream (`boundary` then `endpoint`); `set_t0` is the time of the first audio sample, given by the caller when it sends it (Python's `t0` function, asked at the first chunk). Outputs are `Event` (C03's `mt_core::events::Event`), `Tokens` (Python's `on_tokens(finals, heard)`) and `Speech` (`on_speech(speaker, start_ms, end_ms)`), in Python's order | Porting `_transcribe` with its socket; an async stream | The handoff's proposal: tier 2 then runs without any network, and C11 only adds the WebSocket around it |
| Python is driven unchanged through its own `translate()`: the golden script replaces `soniox.connect` with a fake socket that replays the corpus messages once the audio has ended, `soniox.usage` with a meter that writes nothing, and `soniox.time` with a fixed clock (so the `mishear` payload's `ms` is 0 on both sides). No network, not even localhost | A local fake server (as `app_test.py` does); calling `_transcribe`'s body piece by piece | The original code runs as is, deterministically; "bỏ qua thời gian" is met by fixing the clock rather than dropping the field |
| `_Mishear.resolve`'s repair call runs on a thread and is given up after the timeout (`MISHEAR_TIMEOUT_S` = 2 s by default), as `asyncio.wait_for(asyncio.to_thread(…))` does; the repair returns `Ok(text)`, `Err(Timeout)` or `Err(Failed(message))`. A repair that itself reports a timeout gives the same `"quá 2 s"` error, as a `TimeoutError` raised inside Python's repair does; the golden's fake repair uses that for its timeout case, and a Rust test proves the real timeout with a short one | A blocking call with no limit; an async repair | Same observable behaviour, testable without a 2 s wait in the golden |
| Token fields must have the types Soniox sends (`text`, `translation_status`, `speaker`, `language` strings; `is_final` bool; `start_ms`/`end_ms` numbers; each may be absent or null); another type makes `message` return `SttError::Malformed` instead of guessing Python's duck typing. A null `end_ms` is kept apart from an absent one, as `tok.get("end_ms", start)` does. Unknown fields are ignored | Mirroring Python truthiness on every type | Python crashes or misbehaves on such input; a typed error is the Rust equivalent, and real Soniox input is covered |
| `mt_core::text::is_space` and `strip` become public: `_Mishear`'s `strip`, `split` and `rstrip` and `_tail_span`'s `isspace` use Python's whitespace (U+001C–U+001F too) | Copying them into mt-engine | One shared check (`knowledge/gotchas/python-rust-text-parity.md`); case `py-space` |
| Server errors (`_check`), the configuration message, the usage meter (`meter.add(output=…)`) and `FINALIZE` stay with the client (C11); `language_hints` (pure) is ported here because its test is mapped to C10 | Porting them now | Scope of C10 vs C11 in the handoff |
| Golden layout: `tests/golden/soniox_cases.json` (streams of server messages, `t0`, `translate`, `dst`, the fake repair's answers; `_tail_span` and `language_hints` cases) → `tests/golden/soniox_golden.py` → `tests/golden/soniox.json`, one flat output list per stream: a `msg` marker before each message, each event as its C03 log line (`t` 0), token times, speech times and each repair request. Registered as golden module `soniox` | One file per stream | Same tooling as tier 1 (`common.py`, `--write soniox <label>`) |
| Dependencies: mt-engine gets `mt-core` (workspace path) and `serde_json` (already in the lock, Q5); no new crate | `serde` derive for the token | Tokens are read field by field from `serde_json::Value` to keep null and absent apart |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given `tests/golden/soniox.json`, when `cargo test` replays every recorded stream through `mt_engine::soniox::Transcriber` (with its `t0`, `translate`, target language and fake repair answers), then the outputs are those Python produced, one by one and in order: every event (compared as its log line, so `600` and `600.0` differ), every token-time report, every speech time and every repair request.
- **AC-002** Given the corpus, when `python tests/golden_test.py` runs, then `tests/golden/soniox.json` matches what `mt/soniox.py` produces now, case by case.
- **AC-003** A drifted golden output is reported by its case id and step, a case missing on either side by its id; regenerating under the recorded label only adds cases; a stream with no messages, an unknown repair answer, a repair asked more often than it has answers, a `t0` of 0 (Python takes it as unknown) or a repeated id is refused.
- **AC-004** The corpus has Vietnamese with diacritics, a language switch mid-sentence, two speakers following each other within 0.5 s, speech already in the target language, a long sentence with no end, fillers and stammering, sentences misheard as the target language at their start (AI answer, AI failure, timeout, empty answer, a head too long, another speaker, held across `<end>`, `<fin>` and more target-language speech), Python-only whitespace, float and null times, no `t0`, and a stream with no `finished`; and a case for each of `test_soniox_reports_audio_times`, `test_soniox_reports_times_per_utterance`, `test_soniox_same_partial`, `test_soniox_pause`, `test_same_language`, `test_no_translation`, `test_mishear`, `test_mishear_prompt`, `test_t0_asked_at_first_sample` and `test_language_hints`, whose token texts come from that test.
- **AC-005** Given the recorded `_tail_span` and `language_hints` cases, `mt_engine::soniox::tail_span` and `language_hints` give Python's results.
- **AC-006** A repair slower than its timeout yields a `mishear` event with the error `"quá <timeout> s"` and Soniox's own translation; a message that is not a JSON object, or a token field of the wrong type, is an `SttError`, not a panic.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/golden_soniox.rs › streams_match_python_golden | `cargo test -p mt-engine --test golden_soniox` |
| AC-002 | tests/golden_test.py › test_soniox_golden_matches_python | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_soniox_drifted_golden_names_the_case_and_step, test_soniox_regenerating_only_adds_cases, test_soniox_bad_corpus_is_refused | `python tests/golden_test.py` |
| AC-004 | tests/golden_test.py › test_soniox_corpus_covers_hard_cases_and_the_python_tests | `python tests/golden_test.py` |
| AC-005 | crates/mt-engine/tests/golden_soniox.rs › tail_span_and_hints_match_python_golden | `cargo test -p mt-engine --test golden_soniox` |
| AC-006 | crates/mt-engine/tests/soniox_machine.rs › a_slow_repair_times_out_and_keeps_sonioxs_translation, malformed_messages_are_errors | `cargo test -p mt-engine --test soniox_machine` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crate is not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere (no network in this change)

## Must never break

- `mt/soniox.py`, `app.py`, `main.py` and every other file under `mt/` stay as they are (handoff rule 1).
- The recorded outputs of every merged golden file (`text`, `fillers`, `events`, `pace`, `stretch`, `captions`, `transcript`) do not change.
- No test reaches a network: no Soniox, no AI provider, no local server in the golden.
- Event names and payloads are C03's (`docs/parity/events.md`): no new kind.
- No new crate; corpus text is fictional (no real names or meeting content).

## Failure modes

- Untrusted input: server messages come from the network in C11; a malformed one must give an error, never a panic (AC-006).
- A repair that never returns must not stop the stream past its timeout (AC-006).

## Out of scope

- The WebSocket, configuration message, audio frames, `FINALIZE`, server errors (`_check`, `_auth`) and the usage meter (C11).
- The AI repair itself and its prompt (C32): the golden uses a fake repair with scripted answers; `test_mishear_prompt`'s case reuses its texts as a mishear with a `before`.
- `speak()`'s use of the events (sentence buffer, echo, voices, `pcm` of `mishear`) (C16 onward).

## Review

- **What fired and ran:** code review (`## Public Surface` lists the `mt_engine::soniox` exports, `mt_core::text::is_space`/`strip` made public and mt-engine's dependencies), built-in `code-review` at `high --max-findings all`, chosen without asking (low risk). Security and UI did not fire (risk low; no path in `areas.sensitive` or `areas.ui`; server messages reach no shell, file path or database).
- **Round 1: FAIL** (`.sdlc/.work/findings/2026-12-04-m-soniox-stt-events/code-reviewer-r1.md`), six findings:
  - F1 (high, bug): the golden script let a repair asked two or more times past its scripted answers through (the sentinel it queued was popped by the next request and the error swallowed by `_Mishear.resolve`). Fixed with a separate count of extra requests; `test_soniox_bad_corpus_is_refused` gained the "twice more" case and failed first.
  - F2 (medium, bug): `Transcriber::message` could return `Malformed` from an i64 overflow of a pause gap after outputs were emitted. Fixed: the gap is computed in i128 and becomes a float past i64, so every error comes from parsing, before any output; `a_gap_past_i64_is_a_pause_not_an_error` failed first.
  - F3, F4, F6 (low): documented on `message` and `set_t0` (server errors are the client's to check; the repair may block up to its timeout; Python's fallback for a `t0` of 0 is the caller's).
  - F5 (low): ticket below.
- **Round 2: PASS** (`code-reviewer-r2.md`): F1 and F2 gone in every instance, no new bug. Six low findings: R2-F1 (the comment of the overflow fix claimed Python's arithmetic) and R2-F4 (`finish` not called after a server error) fixed as doc comments; R2-F2 (test locks stale) not confirmed, every test change has a deviation and a fresh red at Base; the rest are tickets.
- **Tickets:**
  - `RepairError::Failed("")` gives `error: ""` where Python records the exception's type name (F5, R2-F3): the C32 repair must name its failure; the golden script could refuse an empty `error` answer.
  - Each repair runs on a detached thread and a timed-out one keeps running; Python's `to_thread` uses a bounded executor (R2-F6): the C32 repair should time out on its own.
  - An integer `start_ms`/`end_ms` above i64::MAX is `Malformed`, and a pause gap past i64 is a float, where Python keeps exact ints (R2-F1, R2-F5): no real stream comes near.
  - For C11: check `error_code` before `message` and do not call `finish` after a server error; call `message` off the audio thread (the repair blocks up to 2 s); give `set_t0` the capture time, with Python's fallback when it is unknown or 0; the usage count of final tokens (`meter.add(output=…)`) is the client's.
  - The AC-004 reader takes token texts from dict literals and the `tok`/`w` helpers only; a test that builds tokens another way is checked only by its tag.
- **Drift:** eight deviations in the state file: the two Rust test files reformatted by `cargo fmt` and one clippy fix, the corpus case `from-test-split-at-end` added and two times moved in `py-space-and-float-times` (a mutation, `trim` for `strip` in the pause check, passed the first version), and the two review fixes' tests; each test change with a fresh red at Base.
- **Mutation checks:** `split_whitespace` for Python's `split()` in the head word count, and `trim` for `strip` in the pause check, each make `streams_match_python_golden` fail at a named step of `py-space-and-float-times`.
- **Manual checks:** none for this change (no hardware, no window, no network).
- **Golden:** `tests/golden/soniox.json` is new (label `python-baseline-2026-12-03`, 22 streams, 6 `_tail_span` and 5 `language_hints` cases, about 75 KB); no other golden file changed.
- **Lessons filed:** None (the tier-2 layout is in `docs/parity/replay.md`).

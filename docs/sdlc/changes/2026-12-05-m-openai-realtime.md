# C38 · Port the OpenAI realtime engine of `mt/openai_rt.py` to `mt_engine::openai_rt`, command line only

## Why

**Request (verbatim):** Port mt/openai_rt.py sang crates/mt-engine; engine này chỉ dùng cho dòng lệnh. Track đề xuất: S.
Spec: meeting-translator-spec handoff/loi-rust.md, change C38 và mục "Quy tắc chung"; knowledge/decisions/2026-12-engine-soniox-vs-openai.md; mã F-59.
Phạm vi: `translate` qua một WebSocket; `OPENAI_RT_URL`, `OPENAI_RT_TRANSCRIBE_MODEL`.
Bằng chứng: tầng 3 theo cách của C11 với kịch bản server giả của tests/mock_test.py.
Lưu ý: bản Python cấm giao diện import engine này. Bản Rust giữ ranh giới đó bằng một feature của crate hoặc cách tương đương; nêu trong Decisions.

F-59 (`meeting-translator-spec@5e57783:product/feature-inventory.md`): the command line can compare Soniox with OpenAI's speech-to-speech model. `mt-cli --engine openai` (C39) needs the Rust engine; the desktop app never uses it ([engine decision](../../../knowledge/decisions/2026-12-engine-soniox-vs-openai.md)). Behaviour comes from `mt/openai_rt.py` at tag `python-baseline-2026-12-03` (unchanged on `main`). Evidence is tier 3 (`meeting-translator-spec@5e57783:architecture/parity.md`), as C11 did it: a Python harness records `mt.openai_rt.translate` against a fake server on 127.0.0.1, a Rust test plays the same scripts against `mt_engine::openai_rt::translate`.

Sized M, not the suggested S: the footprint is about 12 files (harness, corpus, golden, Python checks, module, three Rust tests, manifest, docs).

**The user's words:** None asked (unattended run; the handoff's "Quyết định trước" and the code settle it).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| `mt-engine` feature `openai` (off by default) compiles `pub mod openai_rt` and its only extra crate, `base64`; `mt-engine` turns it on for its own tests through a dev-dependency on itself; `apps/cli` will turn it on in C39 | A separate crate; a runtime flag; leaving the module always compiled | Mirrors Python's build exclusion: a GUI build that does not ask for the feature cannot link the engine. A test (`openai_rt_boundary.rs`) is the equivalent of Python's `grep -n openai_rt app.py mt/session.py`: the feature is off by default, no workspace member but `apps/cli` names it, and no session or Soniox source mentions it |
| API key is a parameter of `translate`, put only in a sensitive `Authorization: Bearer` header (C11's `open`) | Reading `OPENAI_API_KEY` here | Where keys are read is "Dừng và hỏi" (rule 10) and belongs to the caller (`main.py`'s `need()`, C39) |
| Reuse C11's `open`, `close`, `closed`, `lost` and `py_str` (made `pub(crate)` in `soniox::client`) | Copying them | Same `websockets` behaviour to mimic: 10 s open and close timeouts, no size limit, the close wording |
| Events are `mt_core::events::Event`: `Src`, `Dst` (deltas as sent), `Audio { track: 0 }`, `Error("OpenAI {code}: {message}")` with Python's `str()` of each value, `Endpoint` only on a normal end | A new output type | Same names and payloads as Python (rule 6); track 0 is the bare Python payload |
| `Options { dst, want_audio, near_field, drain }`, `drain` 15 s; `Server { url, transcribe_model }` with `from_env()` reading `OPENAI_RT_URL` and `OPENAI_RT_TRANSCRIBE_MODEL` (empty values kept, as `os.environ.get`) | Reading env vars inside `translate` | Python reads them at import; the caller holds them, as C11's `Server` |
| After `session.close` the client waits `drain`, then closes; if the server does not answer the close in 10 s the session fails with `websockets`' words (`sent 1000 (OK); no close frame received`) | Waiting for ever | Python's `ws.close()` gives up after `close_timeout` (10 s) and the receive loop raises |
| A failing audio source closes the connection and its error is lost once the server answers (session ends with `endpoint`) | Reporting the error | Python's sender is cancelled at that point (golden `audio-source-fails`); C11 recorded the same |
| A message OpenAI never sends (not JSON, not an object, binary that is not UTF-8, an audio delta missing or not base64, a transcript delta that is not a string, an `error` that is not an object) ends the session with an error naming OpenAI | Python's raw exception texts (`'delta'`, `JSONDecodeError`) | Python raises too; its texts are library internals (recurring defect "verbose library errors"); not in the golden, Rust-only test |
| No usage meter | Counting OpenAI usage | `mt/openai_rt.py` counts nothing; pricing is C09's |
| Dependency: `base64` (Q5) as an optional normal dependency (it was a dev-dependency) | A hand-written codec | Q5 lists it; needed to encode audio and decode `session.output_audio.delta` |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given `tests/golden/openai_rt.json`, when `cargo test` runs, then for every session what the fake server received (Authorization header, request path, `session.update`, each `session.input_audio_buffer.append`, `session.close`, the client's close code) and what the client gave its caller (events in order, the error) equal what `mt/openai_rt.py` did, step by step.
- **AC-002** Given the corpus, when `python tests/golden_test.py` runs, then `tests/golden/openai_rt.json` matches what `mt/openai_rt.py` produces now, case by case.
- **AC-003** The corpus holds `tests/mock_test.py`'s two OpenAI runs (speak: `en`, audio kept, near-field noise reduction, its transcript deltas and an audio delta; listen: `vi`, audio dropped, no noise reduction) and sessions for: the error event (with and without code and message), unknown events and a missing delta, Vietnamese with diacritics, a custom transcription model, drain giving up, the server closing normally, with an error code and with a private code, the connection lost, `session.closed` while the source holds, and a failing audio source.
- **AC-004** A drifted step is reported by its case id and step; regenerating under the recorded baseline only adds cases.
- **AC-005** A corpus with an unknown or missing field, an unknown audio item, audio after a hold, a step that never runs or ends the session before the audio is sent, a step racing a failing source's close, nothing that ends the session, a drain longer than 1 s or not a float, or a repeated id is refused.
- **AC-006** `Server::default()` is Python's URL and transcription model, `OPENAI_RT_URL` and `OPENAI_RT_TRANSCRIBE_MODEL` override them (an empty value is kept), and `IN_RATE` and `OUT_RATE` are 24000.
- **AC-007** When the handshake is refused (HTTP 401) or nothing listens, or the key cannot be a header, `translate` fails with an error naming OpenAI that never contains the key, and emits nothing.
- **AC-008** `mt-engine` compiles `openai_rt` only under its `openai` feature, which is off by default.
- **AC-009** A message OpenAI never sends ends the session with an error naming OpenAI, without `endpoint` and without a panic.
- **AC-010** A binary frame holding a JSON event is read like a text frame (as `json.loads` reads bytes).

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/openai_rt.rs › sessions_match_python_golden | `cargo test -p mt-engine --test openai_rt` |
| AC-002 | tests/golden_test.py › test_openai_rt_golden_matches_python | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_openai_rt_corpus_covers_the_scenarios | `python tests/golden_test.py` |
| AC-004 | tests/golden_test.py › test_openai_rt_drift_names_the_case_and_step_and_regenerating_only_adds | `python tests/golden_test.py` |
| AC-005 | tests/golden_test.py › test_openai_rt_bad_corpus_is_refused | `python tests/golden_test.py` |
| AC-006 | crates/mt-engine/tests/openai_rt_env.rs › server_settings_follow_python | `cargo test -p mt-engine --test openai_rt_env` |
| AC-007 | crates/mt-engine/tests/openai_rt.rs › the_api_key_never_shows_in_errors | `cargo test -p mt-engine --test openai_rt` |
| AC-008 | crates/mt-engine/tests/openai_rt_boundary.rs › the_engine_is_behind_a_feature_that_is_off_by_default | `cargo test -p mt-engine --test openai_rt_boundary` |
| AC-009 | crates/mt-engine/tests/openai_rt.rs › a_message_openai_never_sends_ends_the_session_with_an_error | `cargo test -p mt-engine --test openai_rt` |
| AC-010 | crates/mt-engine/tests/openai_rt.rs › a_binary_json_message_is_read_as_text | `cargo test -p mt-engine --test openai_rt` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust engine is not wired to any command yet (C39)
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes; `base64` is a Rust crate behind a feature
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere yet; the Python CLI's `--engine openai` is already in docs/user-guide.md ("Command line")

## Must never break

- `mt/**`, `app.py`, `main.py`, `tests/mock_test.py` and the other Python tests stay as they are (handoff rule 1).
- The recorded outputs of every other golden file do not change; `soniox_client`, `soniox_tts` and the sessions behave as before (only a visibility change in `soniox::client`).
- The key is never logged, printed or put anywhere but the `Authorization` header; no test calls OpenAI (fake servers on 127.0.0.1 only).
- No session code (`session`, `soniox`) uses the OpenAI engine, and the engine is not compiled unless a crate asks for the `openai` feature.

## Failure modes

- Untrusted input (server messages) → AC-009, AC-010.
- The server never answers the close after draining → the 10 s close timeout (Decisions); not tested (a 10 s wait), ticket if review wants it.
- Secrets → AC-007; `tungstenite` logs the handshake at trace level (SEC-001 from C11): the module's doc says a logger must keep its targets at info or above.

## Out of scope

- `mt-cli --engine openai`, the `--terms`/`--max-speed` warnings, `need("OPENAI_API_KEY")` and turning the feature on in `apps/cli` (C39).
- Usage counting and pricing for OpenAI (none in Python).
- Auto-reconnect (none in Python).

## Review

- **Recommended and chosen:** code, because `## Public Surface` is not `- none` (new module, feature, dependency, env vars); chosen by the trigger list (low risk, not asked). Security did not fire (risk low, no path in `areas.sensitive`, no untrusted input to a shell, file path or database); UI did not fire.
- **Verdicts:** built-in `code-review high --max-findings all`. Round 1 → `.sdlc/.work/findings/2026-12-05-m-openai-realtime/code-reviewer-r1.md` → FAIL — F2, F3, F4, F5, F7, F8 (all bugs, none high). Round 2 (closing check) → `code-reviewer-r2.md` → PASS (no high); its two medium bugs R2-1, R2-2 and the low R2-10 fixed after it, test first, closed by `verify.py`.
- **Fixed:** F2 boundary test counts any non-comment mention of `openai` (other members, any other feature incl. a multi-line `default`, mt-engine's dependencies); F3/R2-2 every tungstenite error goes through one `ws_error`: a lost connection in `websockets`' words, any other error names OpenAI, on the receive side and on the `session.update` send (`openai_rt_review.rs` › `a_frame_tungstenite_rejects_ends_the_session_with_an_error_naming_openai`, `a_reset_right_after_the_handshake_is_worded_as_python`; the send path itself is checked by reading the code, a reset cannot be timed to hit it); F4/R2-1 audio deltas decoded by `py_b64decode`, Python's non-validating `b64decode` (skips characters outside the alphabet, stops at completing padding, ignores trailing bits, refuses non-ASCII text) (`audio_deltas_are_read_as_pythons_lenient_base64`); F5 a null transcript delta is empty text (`a_null_transcript_delta_is_empty_text`); F7 the harness refuses a non-integer `after`/`close` and a `drop` other than true (AC-005 cases); F8 the unreachable URL is 127.0.0.1:1; R2-10 doc comment.
- **Tickets:**
  - Q8 (R2-4): a transcript delta that is a number, bool, list or object ends the Rust session; Python emits it as is (main.py's Sink then prints it). OpenAI sends strings; kept as a recorded decision.
  - R2-5: `json.loads` accepts NaN/Infinity, lone surrogates and BOM/UTF-16/32 binary frames that `serde_json` rejects (messages OpenAI does not send).
  - F6/R2-9: `py_str` writes a list or object `code`/`message` as JSON where Python writes its repr (shared with C11).
  - R2-3, R2-7: the boundary test does not read the root `Cargo.toml` (`[workspace.dependencies]`), mt-engine's `[target.*]` dependency tables, or sources outside `session`/`soniox`.
  - F9/R2-8: the self dev-dependency turns `openai` on in every workspace test and clippy build, so a feature-less build is not linted by the project's commands (they are in `.sdlc/config.json`, out of scope); C39 must declare `features = ["openai"]` in `apps/cli` itself.
  - R2-6: the harness does not range-check close codes, `reason` or `send`.
  - The 10 s close timeout after draining (server never answers the close) is not tested (a 10 s wait).
  - SEC-001 (C11) applies here too: `tungstenite` logs the handshake, key included, at trace level.
- **Drift and manual checks:** deviations: re-red of `tests/golden_test.py` after a SyntaxError in the first red run; `cargo fmt` of the three test files; `soniox::truthy` made `pub(crate)`; mock_test chunks 960 bytes (golden 42 KB, not 151 KB); review test changes in `openai_rt.rs`, `openai_rt_boundary.rs`, `golden_test.py`; new `openai_rt_review.rs`. Every changed test re-run red at Base. No manual AC. Manual check owed for F-59 (with C39, wave B): a real `--engine openai` run against OpenAI: chưa làm (needs a paid call).
- **Lessons filed:** None.

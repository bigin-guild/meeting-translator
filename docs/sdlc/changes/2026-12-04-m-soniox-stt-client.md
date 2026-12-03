# C11 · Soniox STT WebSocket client in `mt_engine::soniox::client`, with tier-3 protocol goldens

## Why

**Request (verbatim):** Dựng bộ parity tầng 3 (giao thức) và port client WebSocket Soniox STT của mt/soniox.py sang crates/mt-engine. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C11 và mục "Quy tắc chung"; architecture/parity.md tầng 3; mã F-02.
Phạm vi: `translate()` phần kết nối: tin nhắn cấu hình (model, ngôn ngữ, `language_hints`, thuật ngữ, dịch hay không, tách người nói, `ENDPOINT_DELAY_MS`), khung âm thanh PCM16 mono 16 kHz, dấu `FINALIZE`, kết thúc luồng, xử lý lỗi và mã lỗi (`_auth`, `_check`), báo lượng dùng (`_report_tokens`), nối vào máy trạng thái của C10.
Bộ kiểm: ghi lại chuỗi tin nhắn client Python gửi tới server giả của tests/mock_test.py cho các kịch bản hư cấu; test Rust chạy client với một server giả viết bằng Rust phát lại phía server và so tin nhắn client gửi: cùng nội dung, cùng thứ tự. Nếu Define chọn cách khác (chạy bản Rust với server giả Python từ một script trong lệnh `test`) thì nêu lý do; `cargo test` vẫn không gọi Python.
Dependency dự kiến: tokio, tokio-tungstenite, serde, serde_json, base64.
Bằng chứng: tin nhắn khớp cho các kịch bản: phiên thường, có thuật ngữ, key sai, server đóng giữa chừng, luồng kết thúc sạch.
Không bao giờ: log API key hay biến môi trường; gọi server thật trong test.
Ngoài phạm vi: TTS (C15), tự kết nối lại (giới hạn đã biết, không phải hành vi cần giữ).

Every caption and spoken sentence starts with the connection `translate()` keeps to Soniox STT (F-02, `meeting-translator-spec@5e57783:product/feature-inventory.md`). The Rust engine must send Soniox the same messages in the same order as `mt/soniox.py` at tag `python-baseline-2026-12-03` (unchanged since), handle the server's answers, errors and closes the same way, count the same usage, and feed C10's `Transcriber`. Evidence is parity tier 3, protocol (`meeting-translator-spec@5e57783:architecture/parity.md`); rules from `meeting-translator-spec@5e57783:handoff/loi-rust.md` "Quy tắc chung".

**The user's words:** None asked (unattended run). The handoff's rule 10 makes "where the API key is read or stored" a stop-and-ask item; this change takes the key as a parameter from its caller and leaves its source to C26/C35.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Recording: `tests/golden/soniox_client_golden.py` runs `mt.soniox.translate` unchanged against a fake Soniox STT server on 127.0.0.1 (the `websockets` server `tests/mock_test.py` uses) that plays a script from `tests/golden/soniox_client_cases.json`: after the client's n-th frame, send these messages and/or close with a code. Only `STT_URL`, `STT_MODEL`, `ENDPOINT_DELAY_MS`, `usage` and `time` are patched from outside. The Rust test plays the same scripts with a fake server written in Rust (tokio-tungstenite); `cargo test` never runs Python | Running the Rust client against the Python server from a script in `test` | The handoff's first choice; the golden file is the contract and the Rust side stays pure `cargo test` |
| A session's golden is one flat list: what the server received (`["auth", header]`, `["json", value]` for a text frame, `["text", ""]` for the end of audio, `["binary", hex]`, `["close", code]`), then what the client gave its caller (events as their C03 log line with `t` 0, token times, speech times, as C10's golden), then the usage meter's `["flush", counts, error]`, then `["error", message]` when `translate` failed | Separate lists per side | One step index for the drift report; server-side and client-side orders are each deterministic, their interleaving is not |
| A JSON text frame is compared by its parsed value, not its characters | Matching `json.dumps`' bytes (its `", "` separators, `ensure_ascii` escapes, key order) | Soniox reads JSON values; serde_json without `preserve_order` (which needs `indexmap`, not in Q5) cannot keep key order. Binary frames, frame types, their order and the empty end-of-audio frame are compared exactly |
| The scripts are made to replay the same way every time: a step that ends the session (close, `finished` or `error_code`) runs only after the client sent all its audio; an audio source can `hold` (go quiet without ending, as a microphone does); `soniox_client_golden.py` refuses a script that breaks this or never ends, and gives up a session after 10 s | Counting whatever audio got sent before the server answered | The audio counted (`audio_s`) and the frames received would depend on timing otherwise. Checked: 15 runs of the Python side give the same golden |
| API: `soniox::client::translate(server, api_key, options, audio, clock, meter, emit)`, async on tokio. `Server` is the URL, model and endpoint delay (`Server::default()` the Python defaults, `Server::from_env()` reads `SONIOX_STT_URL`, `SONIOX_STT_MODEL`, `SONIOX_ENDPOINT_DELAY_MS` as Python does at import); `Options` holds `src`, `dst`, `hints`, `terms`, `translate`, `translation_terms`, `diarize`, `t0` (`AtSend`, `Known`, `Ask`) and the mishear repair; `audio` is a stream of `Chunk::Audio(pcm)` / `Chunk::Finalize` that may fail; `clock` is `time.monotonic()` (rule 7); `meter` is the usage meter (`add`, `flush`); `emit` gets C10's `Output`s | A struct with methods; reading the key inside | One call like Python's; the key's source is the caller's (rule 10) |
| `Meter` is a trait with one implementation (the tests') | Returning the counts at the end | Python's `usage.Meter` records every 300 s and on flush, and C09 (`usage`, parked behind C06) will implement it; the client only adds and flushes, as Python does |
| Sending and receiving run as two futures in one task, as Python's sender task and receive loop; each message goes through `Transcriber::message` on tokio's blocking pool (`spawn_blocking`), so a mishear repair (up to 2 s) never holds up the audio | One `select!` loop; a thread per connection | Python awaits the repair with `to_thread` while its sender keeps sending |
| Python's behaviour is kept where it surprises (Q8, tickets below): an audio source that fails makes the client close the connection, and the error is lost once the server answers the close (Python's sender task is cancelled while it waits in `ws.close()`; measured: the golden records a clean end with `endpoint`). The Rust sender waits the close timeout (10 s, websockets' default) before reporting the error, which then only surfaces if the server never answers | Reporting the audio error | Rule 1 and Q8: port as is, ticket it |
| `_check` runs before the token handling and its message is Python's: `Soniox STT <error_code> <error_type or ''>: <error_message>`, each value as Python's `str()` (`None` for null, `True`, a float's repr); its tokens are not handled. A close with code 1000, 1001 or none ends the stream like `finished` (`endpoint`); another code, a lost connection or a malformed message is an error. Usage: `audio_s` per chunk sent, `output` per message with final tokens other than `<end>`/`<fin>`, flushed once with the error text (or none when the call is dropped, as for `CancelledError`) | Wording errors our own way for `_check` | The `_check` text reaches the user (error toast). Review round 1 added the close and lost-connection texts in `websockets`' words (AC-001); other transport errors keep tungstenite's wording (ticket) |
| Opening as Python's `websockets.connect` does: no Nagle delay (asyncio sets `TCP_NODELAY`), given up after 10 s (`open_timeout`, "timed out during opening handshake") | The library defaults (Nagle on, no limit) | Found in review round 1: frames could be held back by delayed ACKs, and a server that never answers the handshake hung the session. No test can see the socket option; the timeout has AC-008 |
| Transport: `tokio-tungstenite` with its `native-tls` feature (Windows SChannel, no C toolchain) for `wss://`; no message size limit (`max_size=None`) | rustls (needs a C or cmake toolchain for its crypto) | Q5 lists `tokio-tungstenite` and a TLS backend; real Soniox is `wss://`. Not tried against Soniox here (no real server in tests) |
| Dependencies of mt-engine: `tokio` (rt, net, time, macros, sync; `test-util` for tests, to run AC-008 on a paused clock), `tokio-tungstenite` (native-tls), `futures-util` (std, sink). No `base64`: STT audio is raw binary frames (base64 is TTS's, C15). `serde` derive not needed | | Q5 list; each named in the plan |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given each session of `tests/golden/soniox_client.json`, when `cargo test` runs `soniox::client::translate` against a Rust fake server playing that session's script, then the server receives the same Authorization header, configuration (model, `language_hints`, terms, translation terms, translation on or off, diarization, `max_endpoint_delay_ms`), PCM frames, `finalize` messages, end of audio and close code, in the same order, and the client gives its caller the same events, token times and speech times, the same usage flush and the same error as `mt/soniox.py` did, step by step. The sessions cover a normal session (the messages of `tests/mock_test.py`'s fake server), terms with diarization, a wrong key, the server closing mid-stream, a clean end after a `FINALIZE`, a failing audio source, a server error mid-stream, the server closing with an error code (1011 with a reason, 4001) and the connection lost without a close frame; errors from a close are in Python's `websockets` words.
- **AC-002** Given the corpus, when `python tests/golden_test.py` runs, then `tests/golden/soniox_client.json` matches what `mt/soniox.py` produces now, session by session.
- **AC-003** The corpus has a session for each scenario above, each `t0` form (none, known, asked, asked and 0, asked and none), Vietnamese terms, `translate` off, a `finalize` and an error message that also carries tokens, a close with an error code and a lost connection; the token texts of `tests/mock_test.py`'s fake STT server are in its session.
- **AC-004** A drifted golden output is reported by its session id and step; regenerating under the recorded label only adds sessions; a script with an unknown audio item, audio after a hold, a step that never runs or has an unknown field, no end, an end before the client sent its audio, a step at or after the frame where failing audio makes the client close, a `t0` that is an int, or a repeated id is refused.
- **AC-005** A session dropped by its caller still flushes the usage counted so far, with no error.
- **AC-006** When the connection fails (the server refuses the handshake, or nothing listens), the error and the usage flush do not contain the API key.
- **AC-008** An opening handshake the server never answers is given up after 10 s (Python's `open_timeout`), with an error and a usage flush.
- **AC-009** A message with a token that is not an object counts no output tokens before it fails the session, as in Python.
- **AC-010** When the client closed first (its audio source failed) and the server then drops the connection, the error is worded as Python's `websockets` words it (`sent 1000 (OK); no close frame received`).
- **AC-007** `Server::default()` and `Server::from_env()` give Python's URL, model and endpoint delay (`wss://stt-rt.soniox.com/transcribe-websocket`, `stt-rt-v6`, 1500), the env vars override them, and an endpoint delay Python's `int()` would refuse is an error whose text does not show the value.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/soniox_client.rs › sessions_match_python_golden | `cargo test -p mt-engine --test soniox_client` |
| AC-002 | tests/golden_test.py › test_soniox_client_golden_matches_python | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_soniox_client_corpus_covers_the_scenarios | `python tests/golden_test.py` |
| AC-004 | tests/golden_test.py › test_soniox_client_drift_names_the_case_and_step_and_regenerating_only_adds, test_soniox_client_bad_corpus_is_refused | `python tests/golden_test.py` |
| AC-005 | crates/mt-engine/tests/soniox_client.rs › a_dropped_session_still_flushes_its_usage | `cargo test -p mt-engine --test soniox_client` |
| AC-006 | crates/mt-engine/tests/soniox_client.rs › the_api_key_never_shows_in_errors | `cargo test -p mt-engine --test soniox_client` |
| AC-008 | crates/mt-engine/tests/soniox_client.rs › opening_gives_up_after_ten_seconds_as_python_does | `cargo test -p mt-engine --test soniox_client` |
| AC-009 | crates/mt-engine/tests/soniox_client.rs › a_message_with_a_token_that_is_not_an_object_counts_nothing | `cargo test -p mt-engine --test soniox_client` |
| AC-010 | crates/mt-engine/tests/soniox_client_close.rs › a_lost_connection_after_the_client_closed_is_worded_as_python | `cargo test -p mt-engine --test soniox_client_close` |
| AC-007 | crates/mt-engine/tests/soniox_client_env.rs › server_settings_follow_python | `cargo test -p mt-engine --test soniox_client_env` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crate is not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes (the new crates are in the Rust workspace only)
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing new is sent; the Rust client sends Soniox what the Python one does, and tests reach only 127.0.0.1

## Must never break

- `mt/soniox.py`, `app.py`, `main.py`, every other file under `mt/` and `tests/mock_test.py` stay as they are (handoff rule 1).
- The recorded outputs of every merged golden file (`text`, `fillers`, `events`, `pace`, `stretch`, `captions`, `transcript`, `soniox`) do not change.
- No test reaches anything but 127.0.0.1: no Soniox, no paid API.
- The API key is never logged, put in an error, a golden file or a record (the golden's keys are fictional `test-key` / `wrong-key`); no env var's value is logged.
- Event names and payloads stay C03's; no crate outside Q5.

## Failure modes

- Untrusted input: server messages, close codes and errors come from the network; a malformed one is an error, never a panic → AC-001 (server error), C10's AC-006.
- A connection lost or refused mid-session → AC-001 (server closes), AC-006.
- The caller drops the session (stop, language switch) → AC-005.
- Secrets in errors → AC-006.

## Out of scope

- TTS (C15), reconnecting (a known limit, not behaviour to keep), `_Relay`'s language switch (C17/C36), `speak()` (C16).
- Where the API key comes from (C26 keystore, C35 session; handoff rule 10).
- The usage file itself (`usage.Meter`'s recording, C09) and `mt.pitch`.
- websockets' keepalive pings (a library default, 20 s) and the wording of transport errors other than a close or a lost connection: tickets.

## Review

- **What fired and ran:** code review (`## Public Surface` lists the `mt_engine::soniox::client` exports, three env vars and three dependencies), built-in `code-review` at `high --max-findings all`, chosen without asking (low risk). Security did not fire by the table (risk low: the key is a caller's parameter put only in the `Authorization` header; no path in `areas.sensitive`; handoff marks C11 as M, not "nhạy cảm"), but was run anyway (`sdlc:code-reviewer`, security section) because the client carries the API key. UI did not fire.
- **Security round 1: PASS** (`.sdlc/.work/findings/2026-12-04-m-soniox-stt-client/security-r1.md`). Key only in the header (marked sensitive), never in errors, Debug, the usage flush or goldens (AC-006); env values not shown (AC-007); TLS by native-tls with certificate and host checks; untrusted messages and closes are errors, not panics; dependencies on Q5. Four non-blocking findings: SEC-001 (medium, not a bug) `tungstenite` logs the handshake, key included, and every frame at trace level once a logger exists: noted in `client.rs`'s module doc, ticket below; SEC-002, SEC-003, SEC-004 tickets.
- **Code round 1: FAIL** (`code-reviewer-r1.md`), nine findings; fixed test first:
  - F1 (medium, bug): Nagle left on, where asyncio sets `TCP_NODELAY`: now off (no test can see the socket option; recorded in Decisions).
  - F2 (medium, bug): the opening handshake had no limit, Python's is 10 s: now `timed out during opening handshake` after 10 s (AC-008, failed first).
  - F4 (low, bug): output tokens were counted for a message with a non-object token before it failed; Python counts nothing: fixed (AC-009, failed first).
  - F7 (medium, bug): no parity test for an error close or a lost connection: three sessions added (1011 with a reason, 4001, connection dropped); close errors now in `websockets`' words (`received 1011 (internal error) boom; then sent …`, `no close frame received or sent`).
  - F9 (medium, bug): the golden script accepted a server step racing the close failing audio makes: refused now (AC-004's test).
  - F3, F5, F6, F8 (low, not bugs): tickets.
- **Code round 2: PASS** (`code-reviewer-r2.md`): round 1's fixes hold. Low bugs fixed after it, test first, closed by verify: R2-F1 (close errors when the client closed first are worded `sent 1000 (OK); …`, AC-010, failed first), R2-F6 (a doc comment), R2-F7 (AC-008's test now pauses the clock only once the server has the upgrade request). R2-F2 to R2-F5: tickets.
- **Tickets:**
  - Q8, kept from Python: a failing audio source closes the connection and its error is lost once the server answers the close (Python's sender task is cancelled inside `ws.close()`); the session ends with `endpoint` and no error. Rust reports it only if the server does not answer within 10 s, and then a dropped connection's error may win (F6).
  - Before any logger lands (C35, C39): cap the `tungstenite` / `tokio_tungstenite` targets at info, or the API key and meeting text reach the log (SEC-001). Perhaps a recurring defect then.
  - `SONIOX_STT_URL` accepts `ws://` to any host, as Python does: the key would go in clear text (SEC-002); no limit on server message size and server error text goes unbounded into errors and the usage record (SEC-003); server text (close reason, `error_type`, `error_message`) is not stripped of control characters before it reaches a toast (SEC-004, same in Python).
  - websockets' keepalive pings (20 s / 20 s) are not ported: a silently dead connection is not detected (C35 owns connection health).
  - Transport errors other than a close or a lost connection keep tungstenite's words; an error with an empty message is flushed as `error` where Python writes the exception type (R2-F3); a panic through `translate` flushes with no error (F5, R2-F4); every failed send is taken as the connection closing (F3).
  - `"tokens": null` is accepted (C10's `Transcriber` reads it as no tokens) where Python's count raises (R2-F2).
  - `SONIOX_ENDPOINT_DELAY_MS`: values past i64 or in non-ASCII digits are refused where Python's `int()` takes them (F8, R2-F5).
  - JSON text frames are compared by value: key order and `json.dumps` spacing differ from Python's (a Decision; Soniox reads values).
  - Not tried against the real Soniox service (forbidden in tests): `wss://` with native-tls is unverified end to end.
- **Drift:** deviations in the state file: AC-007's test moved from a unit test to `tests/soniox_client_env.rs` (a unit test in a new module cannot fail at Base); `tokio` `test-util` dev feature for AC-008; AC-008, AC-009, AC-010 added from the reviews; each change to a locked test with a fresh red at Base.
- **Manual checks:** none required by an AC. Not done ("chưa làm"): a session against the real Soniox STT over `wss://` (needs a real key and spends money; handoff rule 4).
- **Golden:** `tests/golden/soniox_client.json` is new (label `python-baseline-2026-12-03`, 10 sessions, about 100 KB); no other golden file changed. 15 runs of the Python side gave the same output.
- **Lessons filed:** None (tier 3's layout is in `docs/parity/protocol.md`).

# C15 · Soniox TTS WebSocket client in `mt_engine::soniox::tts`, with tier-3 protocol goldens

## Why

**Request (verbatim):** Port client WebSocket Soniox TTS (`_TTS`) của mt/soniox.py sang crates/mt-engine, kiểm ở tầng 3. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C15 và mục "Quy tắc chung"; knowledge/gotchas/soniox-limits-and-latency.md; mã F-21.
Phạm vi: `_ensure`, `start`, `_keep` (`KEEPALIVE_S`), `say`, `close`; cấu hình (model, giọng, ngôn ngữ, tốc độ, 24 kHz); giữ kết nối ấm; báo ngay khi tên giọng sai; sự kiện `tts_start`, `tts_end`, dữ liệu âm thanh.
Bằng chứng: tin nhắn client gửi khớp bản Python theo cách của C11 cho: một câu, nhiều câu liên tiếp, kết nối để yên quá hạn giữ ấm, tên giọng sai, server đóng giữa câu.
Ngoài phạm vi: gom câu và chọn câu nào đọc (C16), hai giọng chồng (C18).

Every translated voice is read through `_TTS` in `mt/soniox.py` (F-21, `meeting-translator-spec@5e57783:product/feature-inventory.md`): one Soniox TTS connection opened ahead of the first sentence and kept warm with `keep_alive` (a cold one costs about 1.5 s, `knowledge/gotchas/soniox-limits-and-latency.md`), one short stream per sentence. The Rust engine must send the same messages in the same order as `mt/soniox.py` at tag `python-baseline-2026-12-03` (unchanged since), emit the same events, count the same usage and survive the same failures. Evidence is parity tier 3 the way C11 set it up (`docs/parity/protocol.md`); rules from `meeting-translator-spec@5e57783:handoff/loi-rust.md` "Quy tắc chung".

**The user's words:** None asked (unattended run). Rule 10 makes "where the API key is read or stored" a stop-and-ask item; as in C11, the key is a parameter from the caller and its source stays with C26/C35.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Recording: `tests/golden/soniox_tts_golden.py` drives `mt.soniox._TTS` unchanged through a case's steps (`start`, `tick`, `say`, `close`, each may set the clock) against a fake Soniox TTS server on 127.0.0.1 that plays a script per connection (`{"conn": c, "after": n, "send": [...], "close": code, "drop": true}`). From outside the module only `TTS_URL`, `TTS_MODEL`, `usage`, `time` and `asyncio` are patched: `asyncio.sleep` is parked until the next `tick`, so each tick is one keeper round. The Rust test plays the same scripts with a fake server in Rust; `cargo test` never runs Python | Driving time with real sleeps | One keeper round per tick makes "idle past `KEEPALIVE_S`" exact and repeatable |
| Golden layout: what the server received on each connection in turn (`["auth", c, header]`, `["json", c, value]`, `["close", c, code]`), then what the client gave its caller in order (`["event", kind, payload]` with audio as hex, `["said", bool]`, `["raised", message]`, `["flush", counts, null]`). JSON frames are compared by value, as in C11. A server message's `"audio": {"pcm": n, "seed": s}` is written as base64 by both fake servers | One list per side only | Same shape as C11's golden |
| A script may close or drop a connection only while the client waits for a stream's answer (right after a text frame), and never in the step that also answers the stream (`terminated`, `error_code`); the script refuses others | Scripts where the server closes an idle connection | `websockets` notices a close in the background, tungstenite only when it reads; between sentences the two would differ by timing, not behaviour. Ticket below |
| API: `Tts::new(server, api_key, language, voice, clock, meter, emit)`; `start()` spawns the keeper (one `keep()` round every 2 s, stopping when a round fails as Python's task does); `keep()` is that round, public; `say(text, voice, language, speed) -> Result<bool, TtsError>`; `close()`. `TtsServer { url, model }` with `default()` and `from_env()` (`SONIOX_TTS_URL`, `SONIOX_TTS_MODEL`). `clock` is `time.monotonic()` (rule 7); `meter` is C11's `Meter` with three new counts (`Chars`, `Input`, `AudioOutS`); `emit` gets `Event::TtsStart`, `Event::Audio`, `Event::TtsEnd` on track 0 and `Event::Error` | Reading `Live` inside; a private keeper round | Python reads `live.tts_speed` per sentence, so the caller passes the speed per sentence; the golden test drives `keep()` per tick without timing the 2 s sleep |
| Python's behaviour is kept: a connection lost before any audio of a sentence is retried once on a new connection (the sentence's characters are counted again), lost after audio or twice emits `error` `TTS connection lost while speaking: <repr(text)>` and returns false; a server `error_code` raises at once (no retry) with `Soniox TTS <code> <type>: <message>` and keeps the connection; messages of another stream are skipped, ones without `stream_id` are handled; `input` is `max(1, round(chars / 4))` rounding half to even; the speed is clamped to 0.7..1.3, rounded to 2 places and sent only when not 1.0; `tts_end` follows every `tts_start`, also when the sentence fails or is dropped | | Rule 1 and Q8 |
| Transport errors as Python's `except (ConnectionClosed, OSError)`: a refused, timed-out or TLS-failed opening and a lost connection are retried; a refused handshake (HTTP status) or a bad URL fails the sentence and stops the keeper | | `websockets`' `InvalidStatus` is neither of the two |
| `repr()` of the sentence in the error is ported for quotes, backslash, `\n` `\r` `\t` and the non-printable classes Cc, Cf, Co, Zl, Zp and Zs other than space; unassigned code points (Cn) are left printable | A Unicode category table crate | Not in Q5; Cn in a spoken sentence is very unlikely (ticket) |
| A dropped `Tts` stops its keeper; a second `start()` replaces the first keeper | Python's leaking task | No observable protocol difference; a keeper left running would hold a paid connection open |
| Soniox's base64 audio is decoded by hand as Python's default `b64decode` (binascii's non-strict `a2b_base64`): characters outside the alphabet are skipped, the data ends at the padding that completes a quad (`QUJD=` is `ABC`), trailing bits are dropped. `base64` (Q5) is only a dev-dependency, for the fake servers | The `base64` crate's decoder | Review round 1 (F1): its padding rules refuse strings Python reads |
| `close()` ends a sentence still waiting on the server (a close signal the stream waits on next to the socket), then takes the connection, flushes the usage and closes it. The close signal is watched while the sentence opens its connection and before it sends, and messages already received are still handled; the ended sentence returns false with the `error` event, as every false does, and is not retried. After `close()` a keeper round does nothing and the closed connection is dropped; the whole close is bounded by the 10 s close timeout | Waiting for the sentence (it never ends if the server stalls); Python's exact path (its close shuts the socket under the sentence, which then retries on a new connection left open) | Review rounds 1 (F2) and 2 (R2-F1 to R2-F4, R2-F7); Python's path leaks a paid connection, so this is a recorded difference (Q8 ticket) |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given each session of `tests/golden/soniox_tts.json`, when `cargo test` runs `mt_engine::soniox::tts::Tts` through its steps against a Rust fake server playing that session's script, then the server receives the same Authorization header, stream configurations (stream id, model, language, voice, `pcm_s16le`, 24000, speed), texts, `keep_alive` messages and close codes on the same connections in the same order, and the client gives its caller the same `tts_start` / `audio` / `tts_end` / `error` events, the same results and raised errors and the same usage flush as `mt/soniox.py` did, step by step. The sessions cover one sentence, several sentences on a warm connection, a connection left idle past `KEEPALIVE_S`, a wrong voice name, and the server closing or dropping the connection mid-sentence before and after audio.
- **AC-002** Given the corpus, when `python tests/golden_test.py` runs, then `tests/golden/soniox_tts.json` matches what `mt/soniox.py` produces now, session by session.
- **AC-003** The corpus has a session for each scenario above and for speed clamping and rounding, per-sentence voice and language (empty falls back), other streams' messages skipped and ones without a stream id handled, `input` rounding half to even, decomposed Vietnamese, both attempts lost, the keeper reconnecting, `repr` of quotes, escapes and non-printable characters, and closing an unused client; the texts `tests/mock_test.py`'s fake TTS server is asked to read are in it.
- **AC-004** A drifted golden output is reported by its session id and step; regenerating under the recorded label only adds sessions; a script with an unknown step or step field, an int speed or clock, a tick before start, two starts, no close or a step after it, an unknown server field, a server step that answers a stream and closes, a close while the client waits for nothing, a `drop` that is not true, a `close` that is not an int, a `reason` without `close`, or a repeated id is refused.
- **AC-005** `start()` opens the connection in the background before any sentence, sends `{"keep_alive": true}` within one keeper round once the clock is `KEEPALIVE_S` past the last use, and `close()` stops it: the server then gets the close and nothing more.
- **AC-006** When the handshake is refused or nothing listens, neither the error, its debug form nor any emitted event contains the API key; a refused handshake fails `say` and `keep`, nothing listening makes `say` emit `error` and return false.
- **AC-007** `TtsServer::default()` and `TtsServer::from_env()` give Python's URL and model (`wss://tts-rt.soniox.com/tts-websocket`, `tts-rt-v2`), and the env vars override them.
- **AC-008** A server message that is not JSON, not an object, or has audio that is not base64 fails that sentence with an error (no panic), and the next sentence is read on the same connection.
- **AC-009** A `say` dropped by its caller while waiting for the server still emits `tts_end` after its `tts_start`.
- **AC-010** `close()` while a sentence waits on a server that sent audio but never ends the stream returns at once: the sentence returns false with the `error` event and `tts_end`, the usage flushed includes that sentence, and the server gets the close.
- **AC-011** Audio is decoded as Python's `b64decode` decodes it: extra or inner padding ends the data (`QUJD=`, `QQ==QUJD`, `=QQ==`, `QUJ=D`), whitespace is skipped, trailing bits are dropped; `QQ`, `QUJ`, `Q`, `QUJDQ===` and `QQ=Q` fail the sentence.
- **AC-012** `close()` while a sentence is still opening its connection returns at once: nothing is sent or counted for that sentence, which returns false with the `error` event and `tts_end`.
- **AC-013** A sentence after `close()` is not read: it returns false with the `error` event, and the server gets nothing.
- **AC-014** After `close()`, a keeper round (or `start()`) opens no connection.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/soniox_tts.rs › sessions_match_python_golden | `cargo test -p mt-engine --test soniox_tts` |
| AC-002 | tests/golden_test.py › test_soniox_tts_golden_matches_python | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_soniox_tts_corpus_covers_the_scenarios | `python tests/golden_test.py` |
| AC-004 | tests/golden_test.py › test_soniox_tts_drift_names_the_case_and_step_and_regenerating_only_adds, test_soniox_tts_bad_corpus_is_refused | `python tests/golden_test.py` |
| AC-005 | crates/mt-engine/tests/soniox_tts.rs › start_opens_and_keeps_the_connection_warm | `cargo test -p mt-engine --test soniox_tts` |
| AC-006 | crates/mt-engine/tests/soniox_tts.rs › the_api_key_never_shows_in_errors | `cargo test -p mt-engine --test soniox_tts` |
| AC-007 | crates/mt-engine/tests/soniox_tts_env.rs › tts_server_settings_follow_python | `cargo test -p mt-engine --test soniox_tts_env` |
| AC-008 | crates/mt-engine/tests/soniox_tts.rs › a_malformed_message_fails_the_sentence_not_the_connection | `cargo test -p mt-engine --test soniox_tts` |
| AC-009 | crates/mt-engine/tests/soniox_tts.rs › a_dropped_sentence_still_ends | `cargo test -p mt-engine --test soniox_tts` |
| AC-010 | crates/mt-engine/tests/soniox_tts.rs › close_ends_a_sentence_still_waiting | `cargo test -p mt-engine --test soniox_tts` |
| AC-011 | crates/mt-engine/tests/soniox_tts.rs › audio_is_decoded_as_python_b64decode | `cargo test -p mt-engine --test soniox_tts` |
| AC-012 | crates/mt-engine/tests/soniox_tts.rs › close_ends_a_sentence_still_opening | `cargo test -p mt-engine --test soniox_tts` |
| AC-013 | crates/mt-engine/tests/soniox_tts.rs › a_sentence_after_close_says_it_was_not_read | `cargo test -p mt-engine --test soniox_tts` |
| AC-014 | crates/mt-engine/tests/soniox_tts.rs › the_keeper_opens_nothing_after_close | `cargo test -p mt-engine --test soniox_tts` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crate is not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes (base64 is a dev-dependency of the Rust workspace only)
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing new is sent; the Rust client sends Soniox what the Python one does, and tests reach only 127.0.0.1

## Must never break

- `mt/soniox.py`, `app.py`, `main.py`, every other file under `mt/` and `tests/mock_test.py` stay as they are (handoff rule 1).
- The recorded outputs of every merged golden file (`text`, `fillers`, `events`, `pace`, `stretch`, `resample`, `levels`, `player`, `captions`, `transcript`, `soniox`, `soniox_client`, `voices`) do not change.
- C11's STT client keeps its behaviour and its golden (the shared opening code and `Meter` move without change for it).
- No test reaches anything but 127.0.0.1: no Soniox, no paid API.
- The API key is never logged, put in an error, an event, a golden file or a record (the goldens' key is the fictional `test-key`); no env var's value is logged.
- Event names and payloads stay C03's; no crate outside Q5.

## Failure modes

- Untrusted input: server messages come from the network; a malformed one is an error, never a panic → AC-008.
- A connection refused, closed or lost mid-sentence → AC-001 (closes, drops), AC-006.
- The caller drops a sentence (stop, language switch) → AC-009.
- Secrets in errors and events → AC-006.

## Out of scope

- Grouping sentences and choosing which to read (C16, `speak()`), overlapping voices (C18, `_Tracks`), `_replay` and `replay_once` (C17).
- Where the API key comes from (C26 keystore, C35 session; handoff rule 10). The usage file itself (C09).
- The server closing an idle connection between sentences (timing-dependent between `websockets` and tungstenite: ticket) and websockets' own ping keepalive (as C11).

## Review

- **What fired and ran:** code review (`## Public Surface` lists the `mt_engine::soniox::tts` exports, new `Count` variants, two env vars and a dependency), built-in `code-review` at `high --max-findings all`, chosen without asking (low risk). Security did not fire by the table (risk low: the key is a caller's parameter put only in the `Authorization` header; no path in `areas.sensitive`) but was run anyway, as in C11, because the client carries the API key (`sdlc:code-reviewer`, security section). UI did not fire.
- **Security round 1: PASS** (`.sdlc/.work/findings/2026-12-04-m-soniox-tts-client/security-r1.md`). Key only in the sensitive header, never in errors, Debug, events or goldens (AC-006); untrusted messages never panic (AC-008); tests reach only 127.0.0.1; base64 is on Q5. Two low findings, tickets: SEC-T1 no message size limit (inherited from C11, matches Python), SEC-T2 `SONIOX_TTS_URL` accepts `ws://` (as Python and C11).
- **Code round 1: FAIL** (`code-reviewer-r1.md`), my ratings:
  - F1 (medium, bug): base64 audio decoded by the crate's strict padding, refusing strings Python's `b64decode` reads (`QUJD=`). Fixed: a decoder following binascii's non-strict rule; `base64` now a dev-dependency only (AC-011, failed first; AC-008's bad input now `QUJ`).
  - F2 (medium, bug): `close()` waited for a sentence stuck on the server. Fixed: a close signal the stream watches (AC-010, failed first).
  - F5 (low, bug): the golden script read any `drop` key as a drop. Fixed: a `drop` that is not true is refused (AC-004).
  - F3 (low): the keeper never reads between sentences; F4 (low): unassigned code points taken as printable in `repr`. Tickets.
- **Code round 2: PASS** (`code-reviewer-r2.md`, no high). Its bugs were fixed after it, test first, closed by verify: R2-F1 (close during the opening still sent and billed the sentence: the signal is watched while opening, AC-012 failed first), R2-F2 (false without the `error` event on the close path: every false emits it, AC-013 failed first), R2-F3 (the close frame's send unbounded: the whole close is inside the 10 s timeout; no test, it needs a peer with a full send buffer), R2-F4 (keeper rounds after close opened a new connection: they do nothing now and the closed connection is dropped, AC-014 failed first), R2-F6 (AC-010's test waited a fixed 100 ms: it waits for the audio event), R2-F7 (a `terminated` already received lost to the close signal: messages already received are handled first; no test, a race that cannot be held still), R2-F8 (golden script accepted a non-int `close` and a `reason` without `close`: refused, AC-004).
- **Tickets:**
  - Q8, a recorded difference: Python's `close()` shuts the socket under a running sentence, which then retries on a new connection left open; Rust ends the sentence (false, `error`) without retrying.
  - Between sentences the connection is not read, so a server close or ping is noticed only by the next sentence, which then reconnects (F3; `websockets` reads in the background). The golden script therefore lets the server close only while the client waits for a stream.
  - `repr` takes unassigned code points (Cn) as printable; Python escapes them (F4).
  - `tests/golden/soniox_client_golden.py` (C11) still reads any `drop` key as a drop (R2-F5, pre-existing; not changed here).
  - A refused, timed-out or TLS-failed opening is retried like Python's `OSError`; an opening that fails another way (a broken handshake response) is not, where Python's exact class may differ.
  - SEC-001 from C11 applies: cap the `tungstenite` log targets at info before any logger lands. SEC-T1, SEC-T2 above.
  - A second `start()` replaces the keeper and a dropped `Tts` stops it, where Python leaks a task (Decisions).
  - Not tried against the real Soniox TTS (forbidden in tests): `wss://` with native-tls unverified end to end.
- **Drift:** deviations in the state file: `cargo fmt` of the locked test; tests changed and added in both rounds, each with a fresh red at Base; AC-010 and AC-011 red runs taken with the round-1 fixes out of the code for the run (added after the code); `base64` moved to dev-dependencies.
- **Manual checks:** none required by an AC. Not done ("chưa làm"): speaking a sentence through the real Soniox TTS over `wss://`, and hearing it (needs a real key and spends money; handoff rule 4).
- **Golden:** `tests/golden/soniox_tts.json` is new (label `python-baseline-2026-12-03`, 10 sessions, about 39 KB); no other golden file changed. 6 runs of the Python side gave the same output.
- **Lessons filed:** None (the TTS layout is in `docs/parity/protocol.md`).

# Parity tier 3: protocol

Tier 3 of `meeting-translator-spec@5e57783:architecture/parity.md` runs a client against a fake server and compares what the server receives and what the client gives its caller, in order. The first client is Soniox STT: `mt.soniox.translate` against `mt_engine::soniox::client::translate`, which hands each server message to C10's `Transcriber` (tier 2, [replay.md](replay.md)).

| File | What it holds |
|---|---|
| `tests/golden/soniox_client_cases.json` | Fictional sessions: the key, model, endpoint delay, languages, hints, terms, translation terms, `translate`, `diarize`, `t0`, the audio items (`{"pcm": n, "seed": s}`, `"finalize"`, `"hold"`, `{"fail": message}`) and the server's script (`{"after": n, "send": [messages], "close": code}`: after the client's n-th frame) |
| `tests/golden/soniox_client_golden.py` | Runs each session through `mt.soniox.translate` unchanged against a `websockets` server on 127.0.0.1 that plays the script; `STT_URL`, `STT_MODEL`, `ENDPOINT_DELAY_MS`, `usage` and `time` are patched from outside |
| `tests/golden/soniox_client.json` | Per session one flat list: `["auth", header]`, each frame the server received (`["json", value]`, `["text", ""]` for the end of audio, `["binary", hex]`, `["close", code]`), then the client's outputs as in tier 2, `["flush", counts, error]` from the usage meter and `["error", message]` when `translate` failed |
| `crates/mt-engine/tests/soniox_client.rs` | Plays the same scripts with a fake server written in Rust and names the first differing step of each session |

A JSON text frame is compared by its parsed value (Soniox reads values; key order and `json.dumps`' spacing are not kept); binary frames, frame types and their order are compared exactly.

A script must replay the same way every time: a step that ends the session (a close, `finished` or `error_code`) runs only after the client sent all its audio, and `"hold"` keeps the audio source open without more audio, as a microphone does. `soniox_client_golden.py` refuses a script that breaks this or never ends, and gives up a session after 10 s. The bytes of a PCM item are `(seed + i) % 251`.

Kept from Python on purpose (tickets in `docs/sdlc/changes/2026-12-04-m-soniox-stt-client.md`): a failing audio source closes the connection and its error is lost once the server answers the close, so the session ends cleanly with `endpoint`.

`python tests/golden_test.py --write soniox_client <baseline>` regenerates the golden; under the recorded label it may only add sessions.

## Soniox TTS

The second client is Soniox TTS: `mt.soniox._TTS` against `mt_engine::soniox::tts::Tts`, driven through a session's steps.

| File | What it holds |
|---|---|
| `tests/golden/soniox_tts_cases.json` | Fictional sessions: the key, model, language and voice, the steps (`{"do": "start"}`, `{"do": "tick"}`, `{"do": "say", "text", "voice", "language", "speed"}`, `{"do": "close"}`, each may set `"clock"`) and the server's script per connection (`{"conn": c, "after": n, "send": [messages], "close": code, "reason": text, "drop": true}`); a message's `"audio": {"pcm": n, "seed": s}` is sent as base64 |
| `tests/golden/soniox_tts_golden.py` | Runs each session through `mt.soniox._TTS` unchanged against a `websockets` server on 127.0.0.1; `TTS_URL`, `TTS_MODEL`, `usage`, `time` and `asyncio` are patched, `asyncio.sleep` parked until the next `tick`, so a tick is one keeper round |
| `tests/golden/soniox_tts.json` | Per session one flat list: what the server received on each connection in turn (`["auth", c, header]`, `["json", c, value]`, `["close", c, code]`), then what the client gave its caller in order (`["event", kind, payload]` with audio as hex, `["said", bool]`, `["raised", message]`, `["flush", counts, null]`) |
| `crates/mt-engine/tests/soniox_tts.rs` | Plays the same scripts with a fake server written in Rust, a `tick` being one `Tts::keep` round, and names the first differing step |

The server closes or drops a connection only while the client waits for a stream's answer, and never in the step that also answers the stream: `websockets` notices a close in the background, tungstenite only when it reads, so a close between sentences would replay by timing. `soniox_tts_golden.py` refuses such a script, one that does not end with `close` and one whose step or field it does not know.

`python tests/golden_test.py --write soniox_tts <baseline>` regenerates the golden; under the recorded label it may only add sessions.

## `speak()`

The third is the Speak chain on one connection: `mt.soniox.speak` against `mt_engine::soniox::speak::speak`, which runs C11's STT client and C15's TTS client with the sentence grouping, the filler and repeat checks and the voice choice between them. It is tier 2 (the events of a replayed STT script) and tier 3 (what the fake TTS server is asked to read) at once.

| File | What it holds |
|---|---|
| `tests/golden/soniox_speak_cases.json` | Fictional sessions: languages, the voice, `diarize`, `translate`, the `Live` settings, the STT script (`{"after": n, "after_said": k, "send": [messages]}`: once the client sent n audio frames and the fake TTS server answered k streams), the TTS streams answered with an error (`tts_errors`), and the fake pitch source (`pitch`: each speaker's gender, hz per measured word and `settled`; each sentence's gender by the start of its span). Also `feeds` (`_Feed`: puts on a clock) and `gates` (`_Gate`: calls and releases) |
| `tests/golden/soniox_speak_golden.py` | Runs each session through `mt.soniox.speak` unchanged against two `websockets` servers on 127.0.0.1; `STT_URL`, `TTS_URL`, `usage` and `pitch` are patched from outside. The audio is 20 ms frames of silence until the script's last step, then 10 more |
| `tests/golden/soniox_speak.json` | Per session one flat list: `["stt", "config", value]`, what the TTS server received on each connection (`["tts", c, value]`), the STT side's events in order (`["event", kind, payload]`, `pitch` included), the voice's events in order (`["voice", kind, payload]` for `tts_start`, `audio` as its length, `tts_end`, `voice_pick`, `error`), then `["result", null or error]` |
| `crates/mt-engine/tests/soniox_speak.rs` | Plays the same scripts with fake servers and a fake gender source written in Rust, and names the first differing step |

The two event lists are kept apart because which side emits first depends on timing; the order within each does not. A step that must wait for a sentence to be read waits on `after_said`, never on time, so the flushes by silence (`idle`, `burst`, `end`) show in what is read, not in when. The fake pitch source's `flush` measures nothing, so every `pitch` event comes from the STT side.

`python tests/golden_test.py --write soniox_speak <baseline>` regenerates the golden; under the recorded label it may only add cases.

## Language switch and lines read again

The fourth is `speak()` across connections: `_Relay` (new languages move the audio to a new STT connection without a gap), `_replay` and `Live.replayers` (a transcript line read between sentences) and `replay_once`, against the same `mt_engine::soniox::speak` with `Live::langs`, `Replayers` and `replay_once`.

| File | What it holds |
|---|---|
| `tests/golden/soniox_relay_cases.json` | Fictional sessions as `soniox_speak`'s, but with one STT script per connection, in the order the connections open (a step may also wait for `finalized`, the client's finalize on that connection, then `wait_ms`); the language switches and the lines read again (`{"at": frame, "after_said": k, ...}`); the TTS streams answered with an error (`tts_errors`) or cut after their audio (`tts_drops`); and the `replay_once` calls made after `speak()` ended (`once`, each may change `Live` first) |
| `tests/golden/soniox_relay_golden.py` | Runs each session through `mt.soniox.speak` and `replay_once` unchanged against two `websockets` servers on 127.0.0.1, with `soniox_speak_golden`'s fake pitch source, which also logs each word it measures |
| `tests/golden/soniox_relay.json` | Per session one flat list: each STT connection's configuration and what it got (`["stt", c, "got", {"frames", "finalized"}]`), what the TTS server received per connection, the STT side's events with `["speech", speaker, start_ms, end_ms]`, the voice's events (`replayed` among them, then the `replay_once` calls'), and the result |
| `crates/mt-engine/tests/soniox_relay.rs` | Plays the same scripts with Rust fakes and names the first differing step |

A connection's audio frames are checked in both harnesses (every frame goes to exactly one connection, from its switch on), but recorded only when the script fixes both ends by frame number; a count that rests on timing (the end of the audio, or a switch that waits for `after_said`) is recorded as `"checked"`.

`python tests/golden_test.py --write soniox_relay <baseline>` regenerates the golden; under the recorded label it may only add sessions.

## `mt-cli` from a WAV file

The fifth is the command line: `main.py listen|speak --file` against `mt-cli listen|speak --file` (`apps/cli`), each run as a process, as `tests/mock_test.py` runs `main.py`, with `--engine soniox` or `--engine openai`. It covers what the engines above do not: the WAV read at real-time pace with its 2 s silent tail (`wav_source`), the `.env` and key lookup, `Sink`'s log filter and line, the saved WAV and `Display`'s permanent caption lines. `Display`'s live line, redrawn in place, has a golden of its own: `tests/golden/display_golden.py` records what `mt.text.Display` writes after each event of a fictional sequence at a fixed console width (`COLUMNS`) into `tests/golden/display.json`, and `apps/cli/src/display.rs` replays it.

| File | What it holds |
|---|---|
| `tests/golden/cli_cases.json` | Fictional sessions: the command, its arguments (the harness adds `--file`, `--log`, and for `speak` `--out none --save-wav`), the input WAV (rate, channels, length, one frame repeated) and the STT script (`{"after_bytes": n, "send": [messages]}`: once more than n bytes of audio came). A session with `"engine": "openai"` gives the OpenAI realtime server's script in the same form (bytes of decoded audio; a `delta` of `<pcm_200ms>` is sent as 200 ms of PCM). `tests/mock_test.py`'s two Soniox and two OpenAI runs are in it verbatim |
| `tests/golden/cli_golden.py` | Runs an unchanged copy of `main.py` in a temporary folder (so the repo's own `.env` beside `main.py` is never read; `PYTHONPATH` points at the repo) as a process against two `websockets` servers on 127.0.0.1 (`SONIOX_STT_URL`, `SONIOX_TTS_URL`, a test key, `MT_USAGE_PATH` in a temporary folder) and a third for OpenAI realtime (`OPENAI_RT_URL` with mock_test's path, `OPENAI_API_KEY`), which answers `session.close` with `session.closed`; the TTS server answers every stream with 200 ms of PCM |
| `tests/golden/cli.json` | Per session: the Authorization header, the STT configuration, the bytes of audio sent, each TTS stream's configuration and text (without the stream id) (for OpenAI: the request path, the `session.update` and the decoded audio bytes instead), the caption lines (each printed line as it stands after `Display`'s last wipe), the log as `[kind, text]` without `audio_start`, the number of `audio_start` lines, the saved WAV's format and frames, and the exit code |
| `apps/cli/tests/file_runs.rs` | Runs a copy of `mt-cli` in a temporary folder (away from any `.env` beside the built one) against fake servers written in Rust on the same scripts and compares every field; each log line must also read back through `mt_core::events::LogRecord::parse` (byte-exact with Python's writer) and the run must take real time |

`audio_start` lines are counted, not placed: where they fall among the STT events depends on timing in both versions. Audio bytes and WAV frames are compared exactly (both resample with libsoxr).

`python tests/golden_test.py --write cli <baseline>` regenerates the golden; under the recorded label it may only add sessions.

### `mt-cli` on devices

`mt-cli devices` prints what `main.py devices` (`audio.list_devices`) prints: `tests/golden/device_list_golden.py` records that text for the fictional machines of `tests/golden/device_list_cases.json` (PyAudio replaced by `devices_golden.py`'s fake) into `tests/golden/device_list.json`, and `apps/cli/tests/devices.rs` formats the same tables with `apps/cli/src/devices.rs`. The indexes are mt-platform's own (C24), the ones `--device`, `--mic` and `--out` take. `--write device_list <baseline>` regenerates it; under the recorded label it may only add tables.

`apps/cli/tests/live_runs.rs` runs `mt-cli` without `--file` on this machine's devices against fake Soniox servers on 127.0.0.1: the capture opens after the engine connected, a spec that matches no device ends the run with `mt/audio.py`'s message (its hint `Run: mt-cli devices`) and exit 1 even after the server answered the close (Python's `SystemExit` gets through asyncio), and `speak --out speakers` plays through the `Player` with a TTS server that answers silence. A test whose device is missing skips; none plays anything but silence, and the output test skips when the default output is a virtual cable.

## OpenAI realtime

The sixth is the command line's other engine: `mt.openai_rt.translate` against `mt_engine::openai_rt::translate`, compiled only under `mt-engine`'s `openai` feature (the desktop app never turns it on; `crates/mt-engine/tests/openai_rt_boundary.rs` checks that, as `grep -n openai_rt app.py mt/session.py` does for Python).

| File | What it holds |
|---|---|
| `tests/golden/openai_rt_cases.json` | Fictional sessions: the key, the transcription model, `dst`, `want_audio`, `near_field`, `drain_s`, the audio items (`{"pcm": n, "seed": s}`, `"hold"`, `{"fail": message}`) and the server's script (`{"after": n, "send": [messages], "close": code, "reason": text, "drop": true}`: after the client's n-th frame); a message's `"audio": {"pcm": n, "seed": s}` is sent as the base64 `delta`. `tests/mock_test.py`'s two OpenAI runs are in it |
| `tests/golden/openai_rt_golden.py` | Runs each session through `mt.openai_rt.translate` unchanged against a `websockets` server on 127.0.0.1; `URL` and `TRANSCRIBE_MODEL` are patched from outside |
| `tests/golden/openai_rt.json` | Per session one flat list: `["auth", header]`, `["path", request path]`, each frame the server received (`["json", value]`, `["close", code]`), then the client's events (`["event", kind, payload]`, audio as hex) and `["error", message]` when `translate` failed |
| `crates/mt-engine/tests/openai_rt.rs` | Plays the same scripts with a fake server written in Rust and names the first differing step of each session |

A JSON frame is compared by its parsed value. A step that ends the session (`session.closed`, a close or a drop) runs only after the client sent all its audio, or while the source holds; a session that ends by draining (no `session.closed`) keeps `drain_s` at most 1 s. As in C11, a failing audio source closes the connection and its error is lost once the server answers.

`python tests/golden_test.py --write openai_rt <baseline>` regenerates the golden; under the recorded label it may only add sessions.

## AI providers

The seventh is the HTTPS side of the AI helpers: `mt.llm.chat` (OpenAI, Gemini, DeepSeek, OpenRouter), `mt.llm.anthropic_chat` and the summary's streamed call (`summary._anthropic`, through the `anthropic` SDK 2.15) against `mt_engine::llm::{chat, anthropic_chat, anthropic_stream}`. The provider table and `glossary` are tier 1 in the same golden.

| File | What it holds |
|---|---|
| `tests/golden/llm_cases.json` | `providers` (names given to `get`), `glossary` (term lists) and `calls`: the function (`chat`, `anthropic_chat`, `summary`), provider, key, model, prompt, `fast`, `timeout`, the base (`fake`, `fake//`, `unreachable` = 127.0.0.1:1, `empty`) and the server's script, one step per request (`status`, `headers`, one body of `json`, `text`, `hex` or `sse` = `[[event, data], ...]`, `delay` seconds, `drop`, `location`) |
| `tests/golden/llm_golden.py` | Runs each call unchanged against a `ThreadingHTTPServer` on 127.0.0.1, with every key variable of the five providers removed from the environment, the base URL variables, `MT_USAGE_PATH` and usage's clock set from outside |
| `tests/golden/llm.json` | Per call: the requests (`["request", method, path, {the auth, content-type, anthropic-version and anthropic-beta headers}, parsed body]`), the requests a redirect sent to `/moved`, the result (`["ok", text]` or `["error", exception name, str]`), the usage lines, and for the summary what the stream gave (`["message", text, stop_reason, model]` or `["sdk-error", category, status, message]`) |
| `crates/mt-engine/tests/llm.rs` | Plays the same scripts with a fake HTTP/1.1 server written in Rust (`tests/llm_fake/mod.rs`, bodies sent in the golden's key order) and names the first difference of each call |

A step that never runs, or a request with no step, is refused: the harness counts the requests each call makes (a fast 400 asked again once; the SDK's retries). A redirect the Python client follows (urllib: 301, 302, 303; the SDK: 301, 302, 303, 307, 308) is tagged `departure`: the golden records that Python resends the key to the new address, and `redirects_are_not_followed` proves the port refuses it instead. The summary's prompt and its result are C32's: here only its request, its stream and its usage line are compared.

`python tests/golden_test.py --write llm <baseline>` regenerates the golden; under the recorded label it may only add cases.

## AI helpers

The summary (`mt/summary.py`), the line read again (`mt/linetrans.py`) and the misheard sentence (`mt/mishear.py`) against `mt_engine::{summary, linetrans, mishear}`. Their pure parts (`ready_text`, `source_text`, `reference`, `terms_in` with `str.casefold`, `pick`, the prompts and constants) are tier 1; each call is checked by what it sends and what it returns, with the HTTPS side already covered above.

| File | What it holds |
|---|---|
| `tests/golden/ai_cases.json` | `entries`, `terms`, `casefold`, `pick` (API key variables), and the `summary`, `line` and `mishear` calls with their keys and the provider's reply (`{blocks, stop_reason}` for the summary's stream) |
| `tests/golden/ai_golden.py` | Runs the modules unchanged with `llm.chat`, `llm.anthropic_chat` and the SDK client replaced in-process by recorders, the key variables set per case |
| `tests/golden/ai.json` | The outputs, and per call the function, provider, model, key, system and user prompt sent, and the result (`{"ok": text}` or `{"error": [kind, message]}`) |
| `crates/mt-engine/tests/golden_ai.rs` | Answers the same replies from the fake HTTP server (`tests/llm_fake/mod.rs`) and compares what the port sends and returns |

`crates/mt-engine/tests/ai_python.rs` ports `test_summary_request`, `test_summary_other_providers`, `test_linetrans`, `test_mishear`, `test_mishear_prompt` and `test_mishear_saved_only_when_asked`; `ai_key_not_logged.rs` checks that no key or meeting text reaches a log record. `python tests/golden_test.py --write ai <baseline>` regenerates the golden; under the recorded label it may only add cases.

## Proxy

The eighth is which proxy each client takes on Windows: urllib's `getproxies()`, `proxy_bypass()` and `ProxyHandler` (environment variables first, else `HKCU\…\Internet Settings`), `websockets` 17's `get_proxy` and `parse_proxy`, and the `anthropic` SDK's `get_environment_proxies` with httpx2's mount choice. The rules are tier 1 (`tests/golden/proxy_cases.json`, `proxy_golden.py`, `proxy.json` against `crates/mt-core/tests/golden_proxy.rs`); the clients are tested against fake proxies on 127.0.0.1 (`crates/mt-engine/tests/llm_proxy.rs`, `ws_proxy.rs`), and the registry reader against `reg.exe query` (`crates/mt-platform/tests/proxy_settings_windows.rs`).

## Lệch đã duyệt

Điểm bản Rust cố ý khác bản Python, mỗi dòng có change, người duyệt và ngày.

| Điểm lệch | Change | Người duyệt | Ngày |
|---|---|---|---|
| Không theo chuyển hướng (3xx là lỗi, không gửi gì tới địa chỉ mới) | C31 | Danh | 2026-12-06 |
| Lời lỗi giấu URL ghi đè (base URL override) thay vì trích nguyên văn | C31 R2-1 (E2) | Danh | 2026-12-09 |
| Lời lỗi trích URL proxy bỏ URL, giữ phần chữ của Python (`proxy URL with no authority`, `isn't a valid proxy: …`, `Unknown scheme for proxy URL`, `Invalid network`; port và host bị trích cũng bỏ: `Port could not be cast to integer value`, `Invalid port`, `does not appear to be an IPv4 or IPv6 address`) | U0 | Danh | 2026-12-09 |
| Proxy `https://` (TLS tới chính proxy) cho WebSocket báo lỗi `connecting through an https:// proxy is not supported`, không đi thẳng, không thêm dependency (Python chạy được) | U0 | Danh | 2026-12-09 |

U0, agent chốt theo hướng an toàn 2026-12-09, chờ Danh xác nhận (giữ hành vi hiện tại):

- `CONNECT` tới proxy cho WebSocket không gửi `User-Agent` (Python gửi `User-Agent` của `websockets`), như bắt tay WebSocket của bản Rust vốn không gửi.
- urllib, đích `http://` qua proxy có scheme khác `http` (Python mở lại theo scheme của proxy): bản Rust báo lỗi offline, không đi thẳng.

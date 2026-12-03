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

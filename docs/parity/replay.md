# Parity tier 2: event replay

Tier 2 of `meeting-translator-spec@5e57783:architecture/parity.md` feeds the same Soniox STT server messages to the Python engine and to the Rust one and compares the events they emit, one by one, ignoring time. The Rust side is `mt_engine::soniox::Transcriber`, a state machine with no socket: the client (C11) hands it each message and calls `finish` when the stream ends.

| File | What it holds |
|---|---|
| `tests/golden/soniox_cases.json` | Fictional streams: the server messages, `t0` (when the first audio sample was captured, or null), `translate`, the target language and the scripted answers of a fake repair (`text`, `error` or `timeout`); `_tail_span` and `language_hints` cases |
| `tests/golden/soniox_golden.py` | Runs each stream through `mt.soniox.translate` unchanged, with `soniox.connect` replaced by a socket that replays the messages once the audio has ended, `soniox.usage` by a meter that writes nothing and `soniox.time` by a fixed clock (no network at all) |
| `tests/golden/soniox.json` | Per stream one flat list: `["msg", n]` before message n, `["event", <log line>]` (the C03 line with `t` 0, so `600` and `600.0` differ), `["tokens", finals, heard]` (`on_tokens`), `["speech", speaker, start_ms, end_ms]` (`on_speech`), `["repair", before, head, rest, langs, dst]` |
| `crates/mt-engine/tests/golden_soniox.rs` | Replays the same messages through the Rust machine and names the first differing step of each stream |

"Ignoring time" is met by fixing the clock, not by dropping fields: the `mishear` payload's `ms` is 0 on both sides. A repair answer `timeout` raises `TimeoutError` inside Python's repair, which `_Mishear.resolve` reports as it reports `asyncio.wait_for` running out (`"quá 2 s"`); the Rust machine's real timeout is tested on its own (`crates/mt-engine/tests/soniox_machine.rs`).

`python tests/golden_test.py` checks the golden against the Python module, that the corpus has the hard cases and a case for each Python test mapped to C10 whose token texts come from that test; `python tests/golden_test.py --write soniox <baseline>` regenerates it (under the recorded label it may only add cases).

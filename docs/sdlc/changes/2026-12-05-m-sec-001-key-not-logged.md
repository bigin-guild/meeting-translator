# SEC-001: the API key never reaches a log (A2-3)

## Why

**Request (verbatim):** Chặn API key khỏi mọi log: giới hạn log của `tungstenite` ở bước bắt tay và kiểm bằng test, cho client Soniox STT, Soniox TTS và OpenAI realtime trong crates/mt-engine. Track đề xuất: M, có security review.
Spec: meeting-translator-spec handoff/dot-a2.md, change A2-3; handoff/loi-rust.md "Quy tắc chung"; .claude/rules/sensitive.md; constitution mục III; ticket SEC-001 (C11, C15, C38).
Phạm vi:
- Liệt kê mọi nơi key đi qua: URL, header bắt tay, thông điệp cấu hình đầu tiên, thông báo lỗi, `Debug` của các kiểu giữ key. Bảng: nơi, có thể vào log hay không, cách chặn.
- Kiểu giữ key không in ra giá trị qua `Debug`/`Display`.
- Chặn theo lớp lỗi, không chỉ `tungstenite`: mọi crate trong đường kết nối có log ở mức trace/debug (tokio-tungstenite, TLS, reqwest nếu có).
Bằng chứng: test bật log ở mức trace cho mọi target, chạy bắt tay và một phiên ngắn với server giả cho cả ba client, dùng key giả dễ nhận, rồi kiểm chuỗi key (và dạng base64 của nó) không có trong toàn bộ log thu được, trong thông báo lỗi khi server từ chối, và trong `--log` của mt-cli. Test thấy đỏ trước khi sửa.
Không bao giờ: dùng key thật; đọc `.env`.
Dừng và hỏi: nếu cần crate log ngoài Q5.
Ngoài phạm vi: logger thật của app; kho bí mật (C26).

Spec: `meeting-translator-spec@5e57783:handoff/dot-a2.md` (A2-3, D6, D7), `meeting-translator-spec@5e57783:handoff/loi-rust.md` (Q5, "Quy tắc chung" 9, 10, 16; C11, C15, C38). Constitution III: API keys MUST NOT be written to logs.

SEC-001 must close before the first run with a real key (M1, D6). Today no binary in the workspace installs a logger, so nothing is printed yet; but the three Rust clients put the key in the `Authorization` header, and `tungstenite` 0.30 traces the whole handshake request as text (`handshake/client.rs:197`, `trace!("Request: {:?}", …)`). The first logger anyone adds at debug or trace (the Tauri app's, a developer's `env_logger`) would write the key to disk. The same trace level also prints every WebSocket frame, so meeting audio and transcripts would land in that log too (constitution III, meeting content).

**The user's words:** None asked (unattended run; D1–D7 and Q1–Q8 are the product lead's answers).

### Where the key goes (read from the code at `6f80dfe` and the registry sources of `tungstenite` 0.30.0, `tokio-tungstenite` 0.30.0, `native-tls` 0.2.18, `schannel` 0.1.30)

| Place | Can it reach a log today? | How it is blocked |
|---|---|---|
| URL (`SONIOX_STT_URL`, `SONIOX_TTS_URL`, `OPENAI_RT_URL`) | No: the key is never put in a URL (`soniox/client.rs:581` `open`). `tungstenite` logs a URI at debug only in its blocking `connect` (`client.rs:98`, `:132`), which mt-engine does not call | Cap (AC-004) removes those debug lines anyway; the AC tests check the log of the whole connection |
| Handshake header `Authorization: Bearer <key>` (all three clients share `soniox::client::open`) | **Yes.** `HeaderValue::set_sensitive(true)` hides it only from `HeaderValue`'s `Debug`; `tungstenite` writes the request bytes and traces them whole (`handshake/client.rs:197`) | Compile-time cap of the `log` facade at info (AC-004): the trace call is compiled out of every crate. Proven by AC-001–003 |
| First configuration message (Soniox STT config, TTS config, OpenAI `session.update`) | Not the key: it carries no key (the key is only in the header). Its text, and every later frame (audio, transcripts, terms), is traced by `tungstenite` (`frame/mod.rs:229`, `:258` as hex; `protocol/mod.rs:475`, `:768` as text and `Debug`) | Same cap; the AC tests also check the hex form, so a key ever added to a frame is caught |
| Close frames and send/close errors | No key. `tungstenite` logs them at debug (`protocol/mod.rs:719`, `:736`), `tokio-tungstenite` at debug (`lib.rs:371`, `:406`) | Same cap |
| Error messages on rejection (`Opening`, `ClientError`, `TtsError`, `openai_rt::Error`, the `error` event, the usage meter's `flush(error)`, mt-cli's stderr) | No: `Opening::BadKey` names no value; a refused handshake shows the HTTP status only. Already guarded by `the_api_key_never_shows_in_errors` in `soniox_client.rs:322`, `soniox_tts.rs:359`, `openai_rt.rs:242` | Kept: must-never-break; the new tests check the errors again under a trace logger |
| `Debug`/`Display` of types holding the key: `soniox::speak::Speak`, `ReplayOnce`, `soniox::tts::Inner`, `session::run::Ctx`, mt-cli's `key` | No: none of them implements `Debug` or `Display` today. A later `#[derive(Debug)]` on any of them would print it | The key is held as `ApiKey`, whose `Debug` prints no part of it and which has no `Display` (AC-005) |
| TLS (`native-tls` → `schannel` on Windows) | No: `schannel` has no log calls; `native-tls` logs only in its OpenSSL backend (not built on Windows) | Same cap covers any backend that adds them |
| `reqwest` | Not in the tree yet (C31 may add it; it logs through `log`) | Same cap covers it when it comes |
| mt-cli `--log` (JSONL of engine events) | No: it writes events only (`apps/cli/src/sink.rs`) | Kept: must-never-break, with a test |
| `tracing`-based crates | None in `Cargo.lock` today; the `log` cap does not reach them | Out of scope; proposal below |

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Block at the `log` facade: mt-engine depends on `log` 0.4 with features `max_level_info` and `release_max_level_info`, no code using it. Every `trace!`/`debug!` of every crate in any binary that links mt-engine is compiled out | (a) A per-target filter in a logger: there is no logger yet, and the app's logger is out of scope; it would also depend on every future logger being configured right. (b) Doing the HTTP upgrade ourselves and handing the socket to `WebSocketStream::from_raw_socket`: needs `tokio-native-tls` (outside Q5), blocks only the handshake line, and leaves every frame (meeting content) traced. (c) Only `release_max_level_*`: tests and debug builds would still leak | Class-level (the request's "theo lớp lỗi"): one switch covers `tungstenite`, `tokio-tungstenite`, TLS, a later `reqwest`, and the key in any form. A second, conflicting `max_level_*` feature anywhere in the graph is a compile error in `log`, so it fails closed. Cost: no crate's debug or trace output in mt-engine binaries |
| **The product lead (Danh) allowed `log` 0.4 as an exception to Q5** (answer to the Dừng và hỏi below): a direct dependency of mt-engine and its dev-dependency for the capture logger | Leaving the evidence untested | Recorded answer, 2026-12-05 |
| **The product lead (Danh) accepted the compile-time cap at info (`max_level_info`, `release_max_level_info`) in mt-engine**: no crate's debug or trace output in any binary linking mt-engine | A runtime filter in a logger | Recorded answer, 2026-12-05 |
| **Needs `log`, which is not in Q5 → Dừng và hỏi (D7, Quy tắc chung 16).** `log` 0.4.35 is already in `Cargo.lock` (through `tungstenite` and `native-tls`): no new code is downloaded, it only becomes a direct dependency of mt-engine and the dev-dependency the tests need to install a capturing logger | Proceeding without it | No test can observe log records without calling `log::set_logger`; the evidence the request asks for cannot be built from Q5 crates alone |
| Hold the key as `mt_engine::ApiKey` (new `crates/mt-engine/src/api_key.rs`): `From<&str>`, `From<String>`, `expose(&self) -> &str` used only where the header is built, `Debug` printing `ApiKey(<redacted>)`, no `Display`. Fields `Speak::api_key`, `ReplayOnce::api_key`, `tts::Inner::api_key`, `run::Ctx::api_key` change to it; functions keep `api_key: &str` | Keep `String` (true today only because no holder derives `Debug`); a `Debug` that shows a prefix or length | The request asks that types holding the key never print it; a newtype keeps that true when a holder later derives `Debug`. Test sites already write `api_key: "test-key".into()`, so they keep compiling |
| Guards that already pass (errors on rejection, mt-cli `--log`, stdout and stderr) are must-never-break lines with tests, not ACs | Making them ACs | `verify.py red` refuses an AC whose test passes before the change; these hold today (no logger is installed in mt-cli), so a red step is impossible for them. The request's "Test thấy đỏ trước khi sửa" holds for AC-001–005 |
| One test binary, `crates/mt-engine/tests/key_not_logged.rs`, installs one capturing logger (`log::set_logger` once, `set_max_level(Trace)`, every target) shared by its tests | A logger per test | `log` allows one global logger per process; the tests all use the same fake key, so mixed records do not weaken the check |
| The fake key is `mt-fake-key-A2-3-canary-5b7e`; a leak is any of: the key, `Bearer <key>`, its base64 (standard and URL-safe, at each of the three byte offsets inside a longer base64 string), its lowercase and uppercase hex | Only the key and one base64 | `tungstenite` prints frames as hex; a key inside a longer encoded payload changes its base64 by offset |

**Proposals not asked for:** (1) A test that fails when `tracing` appears in `Cargo.lock`, since the `log` cap does not cover it. (2) Updating the module comments in `soniox/client.rs`, `soniox/tts.rs` and `openai_rt.rs` that say "a logger must keep its targets at info or above" to name the cap instead: this one is in the plan, since the comments would be wrong after the change. Drop (1) unless kept.

## Acceptance criteria

- **AC-001** Given a logger that records every target at trace, when the Soniox STT client (`soniox::client::translate`) runs a handshake and a short session (configuration, audio, end of stream, tokens back) against a fake server with the fake key, and once more against a fake server that refuses the handshake (401), then no recorded log line contains the key in any of its forms.
- **AC-002** The same for the Soniox TTS client (`soniox::tts::Tts`): `start`, one `say`, `close`, and a refused handshake.
- **AC-003** The same for the OpenAI realtime client (`openai_rt::translate`): a short session and a refused handshake.
- **AC-004** In a build that links mt-engine, a `debug!` or `trace!` record from any target never reaches an installed logger set to trace, while an `info!` record does (the logger is shown to work); `log::STATIC_MAX_LEVEL` is at most `Info` in debug and release builds.
- **AC-005** `format!("{:?}", ApiKey::from(KEY))` contains no form of the key.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | `crates/mt-engine/tests/key_not_logged.rs` › `soniox_stt_key_is_not_in_trace_logs` | `cargo test -p mt-engine --test key_not_logged soniox_stt_key_is_not_in_trace_logs` |
| AC-002 | `crates/mt-engine/tests/key_not_logged.rs` › `soniox_tts_key_is_not_in_trace_logs` | `cargo test -p mt-engine --test key_not_logged soniox_tts_key_is_not_in_trace_logs` |
| AC-003 | `crates/mt-engine/tests/key_not_logged.rs` › `openai_rt_key_is_not_in_trace_logs` | `cargo test -p mt-engine --test key_not_logged openai_rt_key_is_not_in_trace_logs` |
| AC-004 | `crates/mt-engine/tests/key_not_logged.rs` › `debug_and_trace_records_never_reach_a_logger` | `cargo test -p mt-engine --test key_not_logged debug_and_trace_records_never_reach_a_logger` |
| AC-005 | `crates/mt-engine/tests/api_key.rs` › `api_key_debug_shows_no_part_of_the_key` | `cargo test -p mt-engine --test api_key api_key_debug_shows_no_part_of_the_key` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: no user-visible behaviour changes (no logger is installed by any shipped program)
- [x] Screenshots of every window a UI change touches — n/a: no UI change
- [x] build.bat still builds when dependencies, imports or assets change — n/a: build.bat builds the Python app only (PyInstaller), no Rust crate; the Rust dependency change is built by `cargo test --workspace` and `cargo clippy` in verify
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing new is sent

## Must never break

- No error a client returns or emits on a refused handshake or a server error (`Display` and `Debug` of `Opening`, `ClientError`, `TtsError`, `openai_rt::Error`, the `error` event, the meter's flushed error) contains the key: `soniox_client.rs` › `the_api_key_never_shows_in_errors`, `soniox_tts.rs` › `the_api_key_never_shows_in_errors`, `openai_rt.rs` › `the_api_key_never_shows_in_errors`, and the AC-001–003 tests, which check the errors of the refused runs too.
- mt-cli `listen` and `speak` with `--engine soniox` and `--engine openai`, run from a scratch folder with no `.env` against fake servers (one session, one refused handshake), never write the key in any form to the `--log` file, stdout or stderr: `apps/cli/tests/key_not_logged.rs` › `mt_cli_never_prints_or_logs_the_key`.
- The messages each client sends are unchanged: the tier-3 goldens (`soniox_client.rs`, `soniox_tts.rs`, `openai_rt.rs`, `file_runs.rs`) pass with no golden file changed.
- The `Authorization: Bearer <key>` header still reaches the server exactly as before (the goldens' fake servers check it).
- No test uses a real key or reads `.env`.

## Failure modes

- Untrusted input: a server's error text is shown as it comes; a hostile server could echo the key back, but it already holds the key, so this is out of scope.
- Another crate in a future build enabling a different `log` `max_level_*` feature → `log` fails to compile (fail closed); AC-004 catches a raised cap.
- A crate logging through `tracing` instead of `log` → not covered; proposal (1).
- Concurrency in the tests: one global logger shared by parallel tests in one binary; each check reads the whole capture, so a leak from any test fails every test that checks after it (acceptable: the assertion is "never").

## Out of scope

- The app's real logger and its per-target configuration (request).
- Where the key is stored and read (C26).
- `tracing` coverage (proposal (1), dropped unless kept).
- Python `mt/**` (Quy tắc chung 1).

## Review

**What fired:** Security (`Risk: high`, secrets) and Code (`## Public Surface` not `- none`, `Risk: high`). Unattended run: the recommendation (both) was taken without a question and logged (`state.py log`). UI did not fire.

**Round 1**
- Code (built-in `code-review high --max-findings all`): no correctness bug; six nits, rated low, not bugs: C1 `ApiKey` derived unused `PartialEq, Eq`; C2 redundant `log` dev-dependency; C3 the mt-cli test left scratch folders in %TEMP%; C4 test helpers duplicated from `file_runs.rs`; C5 Cargo.toml comment read as if `log` itself were compiled out; C6 a duplicated deviation line in the state file. `VERDICT: PASS`.
- Security (`sdlc:code-reviewer`, opus): no path left for the key into a log, error or `Debug`; the cap reaches every crate (one `log` in `Cargo.lock`, features unified, mt-cli the only Rust binary). S1 medium bug: the release half of AC-004 had no check (a later `release_max_level_debug` would stay green). S2 low: `Dial::api_key` and mt-cli's `key` still plain strings. S3 low: same as C2. `VERDICT: FAIL — S1`.
- Fixed: S1 by a compile-time assertion in `crates/mt-engine/src/lib.rs` (`STATIC_MAX_LEVEL <= Info`), shown failing first (`release_max_level_debug` → `cargo check --release` E0080) and passing after; S2 (`&ApiKey` in `Dial`, `ApiKey` in mt-cli's `engine`); C1, C2/S3, C3, C5. C6: `state.py` only appends, so the combined line stays, superseded by the two per-file lines.
- No dependency audit ran: neither `cargo audit` nor `cargo deny` is installed on this machine. `log` 0.4.35 was already in `Cargo.lock`; nothing new was downloaded.

**Round 2** (Security closing check, opus): every round-1 fix in place in every instance, none added a bug. `VERDICT: PASS`. F1 (fix in passing): Decisions and the plan still name a `log` dev-dependency, removed in round 1; the integration tests use mt-engine's normal `log` dependency. Left as written above (Define's record), noted here.

**High findings:** none.

**Tickets:** C4, shared helpers for the fake servers and key forms across `apps/cli/tests/` and `crates/mt-engine/tests/` (a leak form added to one copy misses the other); proposal (1), a guard against `tracing` entering `Cargo.lock`, still dropped unless kept.

**Drift:** Base moved 6f80dfe → cfcb46c after `origin/main` was merged into the branch; the two locked test files were re-wrapped by `cargo fmt` and re-shown red at Base (`verify.py red --at cfcb46c`). Golden files unchanged. Manual checks: none (no `manual` AC).

**Lessons filed:** None.


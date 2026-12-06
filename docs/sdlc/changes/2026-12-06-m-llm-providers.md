# C31 · Port the AI providers of `mt/llm.py` to `mt_engine::llm`: provider table, HTTPS chat calls, usage metering

## Why

**Request (verbatim):** Port mt/llm.py sang crates/mt-engine: bảng nhà cung cấp và lời gọi chat qua HTTPS, có đo lượng dùng. Vùng nhạy cảm (đọc API key): plan cần product lead duyệt. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C31 và mục "Quy tắc chung"; constitution mục III và V; .claude/rules/sensitive.md; mã F-45 (phần gọi).
Phạm vi: `Provider` và bảng (Anthropic, OpenAI, Gemini, DeepSeek, OpenRouter), `get`, `api_key`, `chat`, `_retry`, lỗi yêu cầu sai, ghi đè địa chỉ gốc bằng biến môi trường, `glossary`, `anthropic_chat`, `anthropic_error`, đo qua `usage` (C09).
Lưu ý: bản Python gọi Anthropic bằng SDK; bản Rust gọi thẳng HTTP. Thân yêu cầu phải mang cùng model, system, messages và giới hạn token; ghi khác biệt về header vào Decisions.
Bằng chứng: server HTTP giả so thân yêu cầu của bản Rust với bản ghi từ bản Python cho từng nhà cung cấp; ca lỗi 4xx, 5xx, hết giờ và thử lại; `test_llm_deepseek_openrouter`, `test_summary_request`, `test_summary_other_providers` (phần gọi) có mặt.
Dependency dự kiến: reqwest.
Không bao giờ: log key, header xác thực hay biến môi trường; gọi nhà cung cấp thật trong test.
Dừng và hỏi: nhà cung cấp hay model nào không có trong bản Python.

F-45 (`meeting-translator-spec@5e57783:product/feature-inventory.md`, the call part): the meeting summary and the meeting's short AI translations (C32: summary, line translation, misheard-sentence fix) all go through `mt/llm.py`, and constitution V says every LLM provider is reached through that one module. The Rust core needs the same single door before C32 can port its callers. Behaviour comes from `mt/llm.py` at tag `python-baseline-2026-12-03` (unchanged on `main`), plus the Anthropic SDK calls it and `mt/summary.py` make (`anthropic` 2.15.0, the version installed here). Evidence is tier 3 (`meeting-translator-spec@5e57783:architecture/parity.md`), the way C11 and C38 did it: a Python harness records the unchanged Python calls against a fake HTTP server on 127.0.0.1, and a Rust test plays the same scripts against the port. `docs/parity/python-tests.md` already names C31 as the owner of the call part of `test_summary_request`, `test_summary_other_providers` and `test_llm_deepseek_openrouter`.

This change reads API keys (from the environment the caller hands it) and puts them in HTTP headers, so it is **high risk** (secrets) and the plan waits for the product lead's approval (handoff D5: this run stops here). Track M: one module and its tests, about 17 files.

**The user's words:** None asked (unattended run under `handoff/dot-a2.md`, D5: Define to the plan, then stop for the go-ahead). No provider or model outside the Python table is added, so the request's "Dừng và hỏi" does not fire.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| New module `mt_engine::llm` (`src/llm.rs`, the Anthropic part in `src/llm/anthropic.rs`): `Provider`, `PROVIDERS` (the five, in Python's order), `get`, `api_key`, `chat`, `glossary`, `anthropic_chat`, `anthropic_stream` (the summary's call), `Error` | A crate of its own; one file | Same home as the other network clients; the Anthropic wire format is big enough for its own file |
| **Anthropic is called with plain HTTPS, not an SDK.** Body: the same JSON fields the SDK sends (`model`, `max_tokens`, `system`, `messages`, and per call `thinking`, `output_config`, `stream`, `fallbacks`), compared as parsed JSON with what the SDK sent in the golden. Headers sent: `x-api-key`, `anthropic-version: 2023-06-01`, `content-type: application/json`, `accept: application/json`, and `anthropic-beta` when the call has betas (the summary's `server-side-fallback-2026-07-01`) | Sending the SDK's own headers too | **Header differences from the SDK:** the port does not send `user-agent: Anthropic/Python 2.15.0`, the `x-stainless-*` telemetry headers (`-lang`, `-package-version`, `-os`, `-arch`, `-runtime`, `-runtime-version`, `-retry-count`, `-timeout`, `-read-timeout`) or `anthropic-dangerous-direct-browser-access`. None changes what the API does with the request; they describe the Python client. The golden records only the headers the port must send |
| `anthropic_chat` keeps the SDK's retry: `max_retries=1`, retrying once on a timeout, a connection error, 408, 409, 429 and 5xx (and when the response says `x-should-retry: true`, never when it says `false`), waiting `retry-after-ms` or `retry-after` when given and at most 60 s, else 0.5 s times a jitter in [0.75, 1]. The summary call keeps the SDK default, `max_retries=2` (0.5 s, then 1 s, same jitter) | No retry; a fixed delay | The request lists retries as evidence; the SDK's behaviour is what Python users get. The golden compares how many requests the server got and their bodies, not the wait |
| Anthropic errors in the user's words as `anthropic_error` maps them: 401 → the key message, 429 → rate limit, timeout → "trả lời quá lâu", other status → `Anthropic API lỗi {status}: {message}` where `message` is the SDK's `Error code: {status} - {body}` with the body as Python's `repr` of the parsed JSON (or the raw text when it is not JSON), connection → network message | Python's message with Rust's JSON printing | The users see that text today; the golden holds each form |
| OpenAI, Gemini, DeepSeek and OpenRouter: the request, the error messages, `_retry` (a 400 with the fast fields is asked again once without them; a 400 without them, or twice, is the error) and the reply parsing are Python's, read with `mt_core::pyjson` (C06) so a body Python's `json.loads` takes is taken; `.rstrip(": ")` strips the whole trailing run of `:` and spaces as Python does | serde_json alone | `pyjson` already matches `json.loads` (NaN, surrogates, big numbers); serde_json refuses some of them, and a refused body turns a reply into "không trả về nội dung" |
| **Redirects are not followed**: a 3xx answer is an error, `{name} lỗi {code}` (Anthropic: `Anthropic API lỗi {code}: …`) and nothing is sent to the new address | Following them as `urllib` does | **A departure from Python, approved by the product lead (Danh, 2026-12-06).** `urllib` follows 301/302/303 of a POST as a GET and sends every header again, the key included, to whatever host the `Location` names; reqwest would strip `Authorization` on a cross-host redirect but not `x-goog-api-key` or `x-api-key`. The real endpoints never redirect, so users see no change; a hijacked or misconfigured base URL can no longer carry the key elsewhere |
| Timeouts as Python's: `timeout` is a connect and a per-read limit (reqwest `connect_timeout` and `read_timeout`), not a limit on the whole call; defaults 300 s for `chat`, 30 s for `anthropic_chat`, 600 s for the summary call (the SDK default) | reqwest's total `timeout` | `urllib`'s timeout is the socket's, per blocking operation; httpx's (the SDK's) is per phase. A total limit would cut a slow summary that Python finishes |
| API keys: `api_key(provider, env)` reads the provider's variable through the caller's `Env` (`&dyn Fn(&str) -> Option<OsString>`, C06), `""` when unset; every key is a `mt_engine::ApiKey` (A2-3) from there on, `expose()` called only where the header is built, and the header marked sensitive (`HeaderValue::set_sensitive`). `anthropic_chat` and `anthropic_stream` take `Option<&ApiKey>` and fall back to `ANTHROPIC_API_KEY` through the same `Env`, as the SDK does | `std::env::var` inside the module; `String` keys | Where keys are read is the sensitive part (rule 10): one function, injected environment, so tests never touch the process environment and no key or variable is printed. A value that is not Unicode counts as unset |
| Keys stay out of reqwest's logs: reqwest is built with `default-features = false` and only `native-tls` (the TLS backend tokio-tungstenite already uses), so no `http2`, no `h2`; `log`'s compile-time cap at info (A2-3, `src/lib.rs`) compiles out every `debug!`/`trace!` of reqwest, hyper and native-tls; a test fails if `tracing` or `h2` ever enters `Cargo.lock` (the cap does not reach `tracing`) | A runtime log filter; trusting reqwest to never log headers | A2-3 chose the class-level switch for tungstenite; reqwest logs through the same facade. `h2` logs frames through `tracing`, which the cap does not cover, so it is kept out of the graph |
| Base URL overrides as Python: `OPENAI_BASE_URL`, `GEMINI_BASE_URL`, `DEEPSEEK_BASE_URL`, `OPENROUTER_BASE_URL` (read per call, trailing `/` stripped), and `ANTHROPIC_BASE_URL` (as the SDK reads it, default `https://api.anthropic.com`) | New names | Rule 5: environment names are copied, not improved |
| Usage: every attempt is one `mt_core::usage::Call` (C09): `start` before the request, `tokens` from `from_openai`, `from_gemini` or `from_anthropic` (with the answering model for Anthropic), `finish` with the error text when it failed, as Python's `with usage.Call(...)`; the clock and `Env` (for `MT_USAGE_PATH`) are parameters | Metering once per `chat` | Python meters each try (`_retry` wraps `_metered`); C09's golden fixed the line format |
| The calls are `async` on mt-engine's tokio runtime (features `rt`, current thread); `usage::feature` and `usage::retry` are thread-local in C09, so the meter reads them on the thread that polls the call | Blocking reqwest | The session and its helpers are async already; reqwest's blocking client panics inside a runtime. The thread-local rule goes in the module doc for C32 |
| Python exceptions that `mt/llm.py` lets through (a `KeyError` when `choices` is an object, an `AttributeError` when `content` is a list, `ValueError: unknown url type` for an empty base URL override) become `Error::Unexpected { kind, message }` carrying Python's exception name and `str()`, recorded in the golden; tickets per Q8 | Mapping them to friendly messages | Q8: keep Python, ticket the oddity. The caller (C32) can tell them apart from the user-facing `Error::User` |
| Dependency: `reqwest` (Q5, "kèm backend TLS"), `default-features = false`, `features = ["native-tls"]`, the newest release Cargo resolves; dev-dependencies none new (the fake server is a `tokio::net::TcpListener` writing HTTP/1.1 by hand) | `hyper` or `axum` for the fake server; rustls | Q5 lists reqwest only; native-tls is already in the graph (tokio-tungstenite), so no second TLS stack |

| **Product lead's answers to the plan's three open points (Danh, 2026-12-06, plan approved):** (1) redirects are not followed (AC-009); (2) C31 ports only the summary's streamed Anthropic call at the call level, its prompt and fallback stay in C32; (3) Python exceptions that escape `mt/llm.py` become `Error::Unexpected` carrying Python's exception name and text, each with a Q8 ticket | Following redirects; porting the summary prompt here; friendly messages for escaped exceptions | The three recommendations of the plan, accepted as written |
| **Build parked on the dependency (2026-12-06):** every `reqwest` release reaches the network through `hyper-util`'s `client` feature, which turns on `dep:tracing` unconditionally (hyper-util 0.1.21 `Cargo.toml`: `client = ["hyper/client", "dep:tracing", …]`). With `default-features = false` and `native-tls`, `Cargo.lock` gains `tracing` 0.1.44 and `tracing-core` (no `h2`, no `tracing/log` feature). The plan says stop and ask instead of adding an exception | Adding an exception on our own | Product lead to choose; see the state file's open question |
| **Product lead's decision on `tracing` (Danh, 2026-12-06, option a):** `tracing` (beside Q5) is a direct dependency of mt-engine with features `max_level_off` and `release_max_level_off`, so every `tracing` event in the graph (hyper-util's included) is compiled out, as the `log` cap does for `log`; a test fails if `tracing-subscriber` or `tracing`'s `log` feature ever enters `Cargo.lock` or the feature graph. `reqwest` stays as planned (`default-features = false`, `native-tls`) and `h2` must stay absent. AC-010 reads accordingly: no `h2`, no `tracing-subscriber`, no `tracing/log`, `tracing` capped off | Allowing `tracing` uncapped; a hand-written HTTP client | The product lead's answer; the cap is the same class-level switch A2-3 chose for `log` |
| **Product lead's decision on the trust anchor (Danh, 2026-12-06):** the new Base is `b0c9578` (the `origin/main` merged into this branch) | Keeping Base 9019272 | Diffs against Base then show only this change |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** `mt_engine::llm::PROVIDERS` holds `anthropic`, `openai`, `gemini`, `deepseek`, `openrouter` in that order, each with Python's name, key variable, summary model, kind, base URL variable, base URL and fast fields (`no_think`); `get` of any other name fails with `Nhà cung cấp không hỗ trợ: <name>`. Checked against `tests/golden/llm.json`.
- **AC-002** Given the corpus, when `python tests/golden_test.py` runs, then `tests/golden/llm.json` matches what `mt/llm.py` (and the Anthropic SDK calls of `llm.anthropic_chat` and `summary._anthropic`) produce now, case by case; a drifted case is named, and regenerating under the recorded baseline only adds cases.
- **AC-003** The corpus holds, for each of OpenAI, Gemini, DeepSeek and OpenRouter: a normal reply, a fast call, a 400 on the fast fields answered on the second try, a 400 twice, a 400 without fast fields, 401, 402, 403, 404, 429, 500 and 503 (with an error object, an error string, a non-JSON and an empty body), a 200 carrying an `error` object, a body that is not JSON or not UTF-8, an empty reply, Gemini thought parts, replies with and without usage, a read timeout, nothing listening, an override with trailing slashes, a redirect, Vietnamese and emoji text; and for Anthropic (`anthropic_chat` and the summary's streamed call): a reply, a refusal, `max_tokens`, 401, 403, 429, 500 and 529 retried, a timeout retried, nothing listening, `retry-after` given, `x-should-retry: false`, an SSE stream with text deltas and usage. A corpus with an unknown field, a repeated id or a step that never runs is refused.
- **AC-004** Given `tests/golden/llm.json`, when `cargo test` runs, then for every OpenAI, Gemini, DeepSeek and OpenRouter case (except the redirect cases, tagged `departure` in the corpus: they record what Python does and AC-009 proves the port's answer) the requests the fake server received (method, path, the key header, `content-type`, the body as parsed JSON, in order), the result (`chat`'s text, or its error kind and message) and the usage lines written equal what Python did.
- **AC-005** Given the same golden, for every Anthropic case (redirects excepted, as in AC-004) the requests (path, `x-api-key`, `anthropic-version`, `anthropic-beta`, the body as parsed JSON, how many tries), the result (text or the `anthropic_error` message) and the usage lines (with the answering model) equal what the SDK did.
- **AC-006** Each base URL variable overrides its provider's address, read at the call, with trailing slashes stripped; unset, the Python default is used; `api_key(provider, env)` returns the provider's variable from the given environment and an empty key when it is unset or not Unicode.
- **AC-007** `glossary` returns Python's text for no terms, a term kept as is, a translated term, several terms, and Vietnamese and symbol terms (tier 1, `llm.json`).
- **AC-008** With a canary key and a logger capturing every target at `Trace`, across a reply, each error class, a timeout, a retry and a redirect: no log record, error message, `Debug` output of a public type or usage line holds the key in any form (plain, `Bearer <key>`, base64, hex) or the value of any environment variable read.
- **AC-009** A redirect (301, 302, 307, 308) from a provider is not followed: the call fails with `{name} lỗi {code}` (Anthropic: `Anthropic API lỗi {code}: …`) and the redirect target receives no request.
- **AC-010** `Cargo.lock` holds no `h2` and no `tracing-subscriber` package, `tracing`'s `log` feature is never on, mt-engine depends on `tracing` with `max_level_off` and `release_max_level_off`, and mt-engine's `reqwest` dependency turns default features off (product lead's decision on `tracing`, option a).
- **AC-011** Rust tests named after `test_llm_deepseek_openrouter`, `test_summary_request` and `test_summary_other_providers` check the call part of each against fake servers: DeepSeek's `thinking` and OpenRouter's `reasoning` off on a fast call, asked again without them on a 400, the summary model kept when not fast, the 402 and 200-with-error messages; the summary call's `model`, `stream`, `fallbacks`, beta header and assembled text; OpenAI's and Gemini's bodies, auth headers, joined Gemini parts and the 401 message `Khoá Google …`.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/llm_table.rs › provider_table_matches_python | `cargo test -p mt-engine --test llm_table` |
| AC-002 | tests/golden_test.py › test_llm_golden_matches_python_and_only_adds | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_llm_corpus_covers_the_scenarios_and_refuses_bad_ones | `python tests/golden_test.py` |
| AC-004 | crates/mt-engine/tests/llm.rs › http_providers_match_python_golden | `cargo test -p mt-engine --test llm` |
| AC-005 | crates/mt-engine/tests/llm.rs › anthropic_matches_sdk_golden | `cargo test -p mt-engine --test llm` |
| AC-006 | crates/mt-engine/tests/llm_table.rs › base_urls_and_keys_follow_the_environment | `cargo test -p mt-engine --test llm_table` |
| AC-007 | crates/mt-engine/tests/llm_table.rs › glossary_matches_python_golden | `cargo test -p mt-engine --test llm_table` |
| AC-008 | crates/mt-engine/tests/llm_key_not_logged.rs › the_key_and_env_never_show | `cargo test -p mt-engine --test llm_key_not_logged` |
| AC-009 | crates/mt-engine/tests/llm.rs › redirects_are_not_followed | `cargo test -p mt-engine --test llm` |
| AC-010 | crates/mt-engine/tests/llm_key_not_logged.rs › no_h2_and_tracing_compiled_out | `cargo test -p mt-engine --test llm_key_not_logged` |
| AC-011 | crates/mt-engine/tests/llm_python.rs › test_llm_deepseek_openrouter, test_summary_request, test_summary_other_providers | `cargo test -p mt-engine --test llm_python` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the app does not call the Rust module yet (C32); docs/parity/protocol.md gained "AI providers"
- [x] Screenshots of every window a UI change touches — n/a: no UI
- [x] build.bat still builds when dependencies, imports or assets change — n/a: build.bat packages the Python app, which is unchanged; the Rust workspace builds in verify (PASS)
- [x] User guide notes any new meeting data sent to a third party — n/a: the same providers and fields as Python, nothing new sent

## Must never break

- No test calls a real provider: every Rust and Python test points each base URL variable at a fake server on 127.0.0.1 and passes its environment explicitly; no test reads the process's real key variables.
- The key, the `Authorization`/`x-api-key`/`x-goog-api-key` header and environment values are never logged, printed, put in an error or a usage line, or serialised.
- `usage.jsonl` gets numbers and names only, never the system prompt, the user text or the reply.
- The Python app is unchanged: no file under `mt/`, `app.py`, `main.py`, `requirements*.txt` changes; merged golden files keep every recorded output.
- mt-engine's compile-time `log` cap at info stays (the `src/lib.rs` assertion).

## Failure modes

- Untrusted input: a provider's reply (or a hijacked base URL's) that is not JSON, not UTF-8, the wrong shape, or a 200 with an error → AC-003, AC-004, AC-005 (Python's message or Python's exception, never a panic).
- I/O errors: nothing listening, a read timeout, a connection cut mid-body → AC-003, AC-004, AC-005.
- A key reaching another host through a redirect → AC-009.
- A key reaching a log through a dependency (reqwest, hyper, native-tls, h2) → AC-008, AC-010.
- Concurrent use: `usage::feature` is per thread; a call polled on another thread would be counted under the wrong feature → the module doc and the `async` decision (current-thread runtime); C32 sets the feature on the polling thread.
- Persisted data: only `usage.jsonl` is written, through C09's `record_in` → AC-004, AC-005 (usage lines compared).

## Out of scope

- The summary prompt, its fallback to another provider and its texts, line translation, the misheard-sentence fix and the provider choice (`FAST_ORDER`): C32.
- Reading keys from Windows Credential Manager (C26): this change reads only the environment the caller hands it.
- Streaming for OpenAI, Gemini, DeepSeek or OpenRouter (Python does not stream them).
- Any provider or model not in `mt/llm.py` (none added).
- Any UI, setting or toggle: no new data goes to a new third party.

## Review

<!-- Written once, in Review (S: at its review step). Keep it last: what's above it is fixed once Review starts. -->

**What fired:** Security (`Risk: high`, secrets) and Code (`## Public Surface` not none, `Risk: high`). UI did not fire. Dependency audit: `cargo audit` and `cargo deny` are not installed on this machine, so it **did not run** (not a pass); the new crates are reqwest 0.13.5 (Q5) and tracing 0.1.44 (Danh's decision a), checked by hand for `h2`, `tracing-subscriber`, `tracing/log` (AC-010).

**Round 1.**
- Security (`sdlc:code-reviewer`, opus): FAIL on S1. S1 **high** (`url_type_known` quoted the whole URL, a base URL override included, in the `ValueError` that reaches the error and `usage.jsonl`; AC-008 checked only the key canaries), S2 medium (the golden harness could let the SDK read a real profile credential from the user's folders), S3 medium unconfirmed, S4–S6 low.
- Code (built-in code review, my ratings, `code-reviewer-r1.md`): C1 rated high in the report, **re-rated medium** here (see Tickets), C2 medium bug (a non-streamed Anthropic body was read outside the retry loop: a stall became "Connection" and was not retried), C3 medium bug (no usage line when the key is missing: the SDK raises inside `with usage.Call`, checked by hand against SDK 2.15 with the home folders emptied), C4–C6 low bugs, C7 low, C8/C9 low (a doc line; doc comments on private items).
- Fixed, test first: S1 (a non-empty override is never quoted; Python's text kept for an empty one, the golden's case; a scheme-less canary added to AC-008's secrets), S2 (the harness points HOME, USERPROFILE, APPDATA, LOCALAPPDATA, XDG_CONFIG_HOME at its temp folder; every `ANTHROPIC_*` was already deleted), C2 (`send` reads a buffered body inside the loop; `anthropic_chat_retries_a_stalled_body_as_a_timeout`), C3 (`auth()` inside the call; `anthropic_without_a_key_writes_its_usage_line`), C8, C9. Verify PASS (676 s).

**Round 2 (closing check).** Security PASS (S1 and S2 closed, no new finding; `security-r2.md`). Code PASS (`code-reviewer-r2.md`): R2-1 medium not a bug, R2-2 medium and R2-4 medium unconfirmed, R2-3 low unconfirmed. R2-4 is **rejected**: SDK 2.15's `_calculate_retry_timeout` honours any positive `retry-after` up to 4294967 s (read in the installed `_base_client.py`), as the port does; the reviewer's 60 s cap is an older Stainless client. The Decisions row "at most 60 s" is stale on that point (the state's deviation on the SDK retry records the measured rule).

**Tickets.**
- C1: no proxy from Windows settings (urllib and httpx read the registry; reqwest's `system-proxy` feature would pull `windows-registry`, outside Q5). Re-rated medium because nothing calls `mt_engine::llm` until C32, and the merged Rust Soniox WebSocket ignores every proxy too: one cross-cutting proxy-parity gap. **Product lead decision needed before C32**: allow `windows-registry` through `system-proxy`, or read the registry through `windows` (Q5).
- S3: reqwest reads `HTTP(S)_PROXY`/`NO_PROXY` from the process environment, outside the injected `Env` (Python does the same).
- S4: no size cap on a reply body or the SSE stream (Python has none).
- S5: a `retry-after` is honoured up to 49.7 days, as the SDK; C32 should give the summary a deadline.
- S6 (+ round-2 note): a provider's error body is copied into the error and `usage.jsonl`; a hostile base URL could echo the key back (Python the same). C32 sanitises before showing.
- C4: `error_detail` drops a `RecursionError` (deep JSON) to an empty detail; Python lets it through.
- C5: an HTTP-date `retry-after` is ignored (the SDK waits until that date).
- C6: SSE lines ending in a bare CR are not split (the SDK's decoder splits on CR too).
- C7: `usage::feature`/`retry` are thread-local and read after awaits: C32 must poll on one thread (C09's design).
- R2-1: the redacted `unknown url type` text for a non-empty override is a departure from Python's message (security over parity, S1); needs the product lead's approval row, no golden case covers it.
- R2-2: a key with CR/LF gives `ValueError "Invalid header value"`; the SDK would retry and say "Connection error." (unconfirmed).
- R2-3: a stalled error-status body on the last try gives `Error code: N`, where httpx would time out (unconfirmed).

**Drift.** All in `## Deviations` of the state: Anthropic auth is `authorization: Bearer` and `anthropic-version: 2026-10-21` as SDK 2.15 sends them (the plan said `x-api-key`, `2023-06-01`); the SDK's retry wait has no 60 s cap; httpx also follows 307/308, tagged departure; `Error::Anthropic`, `ApiError`, `Message`, `anthropic_error`, `ANTHROPIC_CHAT_TIMEOUT` added to the public surface; `tracing` as a direct dependency (Danh's decision a); Base b0c9578.

**Manual checks.** None owed by this change: no test or agent called a real provider; nothing in the app calls the module yet (C32).

**Lessons filed:** a line in `docs/sdlc/recurring-defects.md` (a ported error text that quotes a configured value).

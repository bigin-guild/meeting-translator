# 2026-12-06-m-llm-providers
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-06-m-llm-providers.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 17 files)
Risk: high   (secrets: reads API keys and puts them in HTTP headers (areas.sensitive mt/llm.py, rule 10))
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-06
Base: b0c9578
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 4849268 tree 7c1a1683698dfaf907abd0ef237ec1dbc63731c6
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part (after the product lead approves the plan)

## Handoff
- Python source: mt/llm.py (228 lines, unchanged since tag python-baseline-2026-12-03); summary.py:45-74 is the streamed Anthropic call (beta server-side-fallback-2026-07-01, fallbacks default, max_tokens 16000, effort medium); callers mishear.py:67-74, linetrans.py:89-94 (C32)
- Anthropic SDK 2.15.0 installed (python -c 'import anthropic'); the harness records it in llm.json's meta so a changed SDK shows as drift
- Keys: ApiKey (crates/mt-engine/src/api_key.rs) everywhere; expose() only where the header is built, HeaderValue::set_sensitive(true); never std::env inside llm, Env from mt_core::settings::Env (settings.rs:578)
- Log cap: crates/mt-engine/Cargo.toml log max_level_info + src/lib.rs assert; reqwest default-features=false, features=[native-tls]; if cargo pulls tracing or h2 anyway, stop and ask (do not add exceptions)
- Usage: mt_core::usage::Call::start/tokens/finish (usage.rs:176-215); from_openai/from_gemini/from_anthropic return Result (Python raises there: an uncaught exception after the text, recorded as the call's error); one Call per attempt
- Python parity traps: rstrip(': ') strips the whole run; error detail str() of non-str values (Python repr, see soniox::client::py_str and mt_core::pyval::str_of); json.loads via mt_core::pyjson; UTF-8 decode failure and BOM give {} (ValueError); choices as object -> KeyError uncaught; content as list -> AttributeError uncaught; empty base override -> ValueError unknown url type
- SDK status error message: 'Error code: {status} - {body}' with body = repr of the parsed JSON dict (else raw text); APITimeoutError and connection errors retried max_retries times before the error
- Golden harness: copy the shape of tests/golden/openai_rt_golden.py (cases.json, golden.py, .json, common.diff); ThreadingHTTPServer on 127.0.0.1; patch base URL env vars, MT_USAGE_PATH and usage's time from outside; tag redirect cases departure
- Fake HTTP server in Rust: tokio TcpListener, HTTP/1.1 by hand (content-length bodies, SSE for the stream case); unreachable address 127.0.0.1:1 (C38 review F8)

## Tasks
1. **Golden corpus, harness and Python checks** — AC-001 AC-002 AC-003 AC-007
   - Files: `tests/golden/llm_cases.json`, `tests/golden/llm_golden.py`, `tests/golden/llm.json`, `tests/golden_test.py`
2. **reqwest dependency and the llm module (table, get, api_key, chat, _retry, errors, glossary, usage)** — AC-001 AC-004 AC-006 AC-007 AC-009 AC-010
   - Files: `crates/mt-engine/Cargo.toml`, `Cargo.lock`, `crates/mt-engine/src/lib.rs`, `crates/mt-engine/src/llm.rs`
3. **Anthropic over HTTPS: anthropic_chat, anthropic_stream (SSE), anthropic_error, SDK retry** — AC-005 AC-009
   - Files: `crates/mt-engine/src/llm/anthropic.rs`
4. **Rust tests against a fake HTTP server** — AC-001 AC-004 AC-005 AC-006 AC-007 AC-008 AC-009 AC-010 AC-011
   - Files: `crates/mt-engine/tests/llm.rs`, `crates/mt-engine/tests/llm_table.rs`, `crates/mt-engine/tests/llm_key_not_logged.rs`, `crates/mt-engine/tests/llm_python.rs`, `crates/mt-engine/tests/llm_fake/mod.rs`
5. **Docs: parity protocol and Python test map** — AC-002 AC-011
   - Files: `docs/parity/protocol.md`, `docs/parity/python-tests.md`

## Public Surface
- export `mt_engine::llm::{Provider, PROVIDERS, get, api_key, chat, glossary, Term, Error}` — AC-001
- export `mt_engine::llm::{anthropic_chat, anthropic_stream, anthropic_error}` — AC-005
- env `OPENAI_BASE_URL, GEMINI_BASE_URL, DEEPSEEK_BASE_URL, OPENROUTER_BASE_URL, ANTHROPIC_BASE_URL` — AC-006
- env `ANTHROPIC_API_KEY, OPENAI_API_KEY, GEMINI_API_KEY, DEEPSEEK_API_KEY, OPENROUTER_API_KEY (read through the caller's Env)` — AC-006
- dependency `reqwest (mt-engine, default-features off, native-tls)` — AC-010

## Test lock
- `crates/mt-engine/tests/llm.rs` sha256:c062161695cfad039ad3f4969cab591d7a3773a3e443d380389e5c182b2c3f76
- `crates/mt-engine/tests/llm_key_not_logged.rs` sha256:edf0464b922e62e1d7df323a8ec92ceb6cc1ce4f2735484d92ae2344cada953f
- `crates/mt-engine/tests/llm_python.rs` sha256:fe669334ea0eb892f3edacf2243ab671d7ea72b3c5725fb73fa9f736b985623b
- `crates/mt-engine/tests/llm_table.rs` sha256:c1e8d7aaf3000127f7dd6a972f135823b3fe890a2a167c3b563f6df85c8204c9
- `tests/golden_test.py` sha256:3ed701ee04989d2c1c008bd7a21c61b554c817e0112964618806a588df2e2c50

## Gate log
- 2026-12-06 Define: stopped at go-ahead per dot-a2 D5; no test or code written
- 2026-12-06 plan approved by the product lead (Danh, approvals.json 2026-12-06T07:44:58Z); open points (1) no redirects (2) summary stream call only, prompt/fallback C32 (3) Error::Unexpected with Q8 tickets: all accepted, recorded in Decisions
- 2026-12-06 Build: parked before the red step: reqwest pulls tracing into Cargo.lock (hyper-util client feature); plan's stop-and-ask fired, no test or code written
- 2026-12-06 Stage 1: pass — plan approved by Danh; build parked at once on the tracing dependency (open question)
- 2026-12-06 Danh (via coordinator, 2026-12-06): tracing option (a) approved beside Q5, capped off at compile time; new Base b0c9578 accepted (trust anchor); recorded in Decisions, AC-010 reworded
- 2026-12-06 Stage 2: pass
- 2026-12-06 review: ran security (Risk high; areas.sensitive mt/llm.py port, API keys) and code (Public Surface, large diff, Risk high); recommendation taken without asking: unattended run (a2-rules), no AskUserQuestion
- 2026-12-06 Stage 2: pass
- 2026-12-06 Stage 3: pass

## Deviations
- 2026-12-06 Base What: branch merged origin/main (b0c9578) after Define, so Base 9019272 no longer is the merge base. Why: keep the PR mergeable (coordinator's instruction, no rebase). Effect: diffs against Base include main's C28 changes; coordinator asks Danh
- 2026-12-06 red step What: AC-002/AC-003 recorded red with tests/golden/llm_golden.py held aside (ImportError), AC-008/AC-010 with the tracing dependency line held aside (compile error); both restored right after. Why: the harness and the dependency were written before the red step, and parity tests pass as soon as the harness exists. Effect: none on the tests; each failed for the missing piece they check
- 2026-12-06 test-change crates/mt-engine/tests/llm.rs crates/mt-engine/tests/llm_fake/mod.rs crates/mt-engine/tests/llm_table.rs crates/mt-engine/tests/llm_python.rs crates/mt-engine/tests/llm_key_not_logged.rs What: the fake serves the golden's JSON and SSE bodies in their recorded key order (pyjson), cargo fmt, a type alias for clippy. Why: serde_json sorts keys and the SDK's error text is the reply's repr in order, so the test compared a reordered body, not the port. Effect: assertions unchanged
- 2026-12-06 Decisions (Anthropic headers) What: the SDK 2.15 sends the key as authorization: Bearer <key> and anthropic-version: 2026-10-21 (recorded in llm.json), not x-api-key / 2023-06-01 as the plan wrote; the port sends what the golden holds. Why: the golden is the source. Effect: AC-005 compares those headers
- 2026-12-06 Decisions (SDK retry) What: retry-after is honoured up to 4294967 s as the SDK 2.15 does (min(retry_after, 4_294_967.0)), not 60 s; anthropic_chat and the summary's call write one usage line per call (the SDK retries inside one usage.Call), chat one per try. Why: SDK source and golden. Effect: none for users
- 2026-12-06 Decisions (redirects) What: the SDK's httpx also follows 307 and 308 (urllib does not), so those Anthropic cases are tagged departure too. Why: llm.json shows the key resent to /moved. Effect: AC-009 covers 301, 302, 307, 308 for every provider
- 2026-12-06 Public Surface What: also exports Ctx (env + clock), Kind, Message, ApiError, Error::{kind,message}, CHAT_TIMEOUT, ANTHROPIC_CHAT_TIMEOUT, Provider::base; dependency tracing (mt-engine, max_level_off, release_max_level_off, Danh's decision). Why: the calls take the environment and clock as parameters; the summary's errors go to C32 unworded. Effect: C32 builds on these
- 2026-12-06 .claude/rules/tests-tools.md What: llm added to the --write module list. Why: the rule restates GOLDEN_MODULES. Effect: docs only
- 2026-12-06 docs/parity/python-tests.md What: no change: its rows already name C31 for the call part of the three tests. Why: nothing moved. Effect: none
- 2026-12-06 Unexpected messages What: a key that is not a valid header value fails as ValueError 'Invalid header value' without the key (Python's message holds it); a body nested past Python's depth gives a generic RecursionError text; with no key at all the port raises the SDK's TypeError text without searching profile files. Why: never echo a key; the rest are unreachable in practice. Effect: tickets in Review
- 2026-12-06 test-change crates/mt-engine/tests/llm_key_not_logged.rs What: cargo fmt, and the shared fake's env type alias. Why: lint. Effect: assertions unchanged
- 2026-12-06 test-change crates/mt-engine/tests/llm_python.rs What: cargo fmt, and the shared fake's env type alias. Why: lint. Effect: assertions unchanged
- 2026-12-06 test-change crates/mt-engine/tests/llm_table.rs What: cargo fmt, and the shared fake's env type alias. Why: lint. Effect: assertions unchanged
- 2026-12-06 test-change crates/mt-engine/tests/llm_key_not_logged.rs What: adds a scheme-less base URL override canary (BASE) to the calls and to the secrets every error, usage line and log is checked against. Why: review round 1, security S1 (the override reached the ValueError). Effect: assertions added, none weakened
- 2026-12-06 test-change crates/mt-engine/tests/llm.rs What: adds anthropic_without_a_key_writes_its_usage_line and anthropic_chat_retries_a_stalled_body_as_a_timeout. Why: review round 1, code review C3 and C2 (checked against SDK 2.15 by hand). Effect: assertions added
- 2026-12-06 test-change crates/mt-engine/tests/llm_fake/mod.rs What: a step may hold its body back (body_delay) after the head. Why: the C2 test needs a body that stalls. Effect: no assertion changed
- 2026-12-06 test-change tests/golden/llm_golden.py What: the harness points HOME, USERPROFILE, APPDATA, LOCALAPPDATA and XDG_CONFIG_HOME at its temp folder. Why: review round 1, security S2 (the SDK could read a real profile credential). Effect: golden outputs unchanged

## Open questions

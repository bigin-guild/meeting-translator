# 2026-12-06-m-llm-providers
Status: active
Process: 3
Change: docs/sdlc/changes/2026-12-06-m-llm-providers.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 17 files)
Risk: high   (secrets: reads API keys and puts them in HTTP headers (areas.sensitive mt/llm.py, rule 10))
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-06
Base: 9019272
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Current: Stage 1 – Define

## Stages
- [ ] 1 Define   — the change file, the plan sections below
- [ ] 2 Build
- [ ] 3 Review   — the change file's ## Review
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

## Gate log
- 2026-12-06 Define: stopped at go-ahead per dot-a2 D5; no test or code written

## Deviations
-

## Open questions
- Plan waits for the product lead's approval (high-risk M, secrets; handoff dot-a2 D5). Open: (1) redirects not followed, a departure from urllib (recommend: approve); (2) the summary's streamed Anthropic call is ported here as transport, prompt stays C32 (recommend: approve, python-tests.md already names C31 for the call part); (3) Python exceptions that escape mt/llm.py become Error::Unexpected with Python's name and text, tickets per Q8 (recommend: approve)

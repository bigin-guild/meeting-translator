# 2026-12-04-m-cli-file-runs
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-cli-file-runs.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 12 files)
Risk: low   (reads SONIOX_API_KEY from env/.env exactly as main.py, named in the handoff's scope; handoff marks C19 M, wave A, not sensitive; security review runs anyway)
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: ecff9ea
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: ecff9ea tree d3716de8e84a03a0cbe6297e7e9c4653d088b6a2
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- main.py at tag: load_env/need/Sink/run/main; mt/audio.py wav_source:237 (chunk 100 ms, tail 2 s)
- Golden recorded: python tests/golden_test.py --write cli python-baseline-2026-12-03 (main.py as a process, fake servers, PYTHONUTF8)
- C11 keeps Python's lost audio-source error: WAV checked before connecting

## Tasks
1. **Python golden of main.py file runs** — AC-001 AC-002
   - Files: `tests/golden/cli_golden.py`, `tests/golden/cli_cases.json`, `tests/golden/cli.json`, `tests/golden_test.py`
2. **mt-cli listen/speak from a WAV: args, .env, Sink, Display lines, wav source** — AC-003 AC-004 AC-005 AC-006 AC-007 AC-008 AC-009
   - Files: `apps/cli/Cargo.toml`, `apps/cli/src/main.rs`, `apps/cli/src/env.rs`, `apps/cli/src/sink.rs`, `apps/cli/src/wav.rs`, `Cargo.lock`
3. **Rust tests against fake servers** — AC-003 AC-004 AC-005 AC-006 AC-007 AC-008
   - Files: `apps/cli/tests/file_runs.rs`, `apps/cli/tests/args.rs`, `apps/cli/tests/smoke.rs`
4. **Docs** — AC-001
   - Files: `docs/parity/protocol.md`, `.claude/rules/tests-tools.md`, `docs/sdlc/changes/2026-12-04-m-cli-file-runs.md`

## Public Surface
- command `mt-cli listen` — AC-003
- command `mt-cli speak` — AC-004
- env `SONIOX_API_KEY` — AC-005
- dependency `clap` — AC-008
- dependency `hound` — AC-004
- dependency `tokio` — AC-003
- dependency `futures-util` — AC-003
- dependency `serde_json` — AC-003

## Test lock
- `apps/cli/tests/args.rs` sha256:4feddd83fc7d8456d394f87d4f71ac13eba3e7010b74d37e34e1923f99dd6efb
- `apps/cli/tests/file_runs.rs` sha256:a9025a2f6a0467d6ba203296ab641987367ffd055a55d4a683f26a7150e51ebc
- `tests/golden_test.py` sha256:9070dc67ede89753b1fcf85bcb292c4f99197db79ab06ae4430e2509ca691bc1

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface not none, >300 added lines) and security (self-chosen: the CLI reads the API key from env/.env), not asked: low risk
- 2026-12-04 Stage 3: fail — round 1: security SEC-1, SEC-2 high; code-review bugs CR-1, CR-3, CR-4, CR-7, CR-8, CR-10; SEC-3
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass — round 2: security PASS; code-review R2-1 (escape codes on a legacy console) rated medium bug, fixed now as round 2 allows
- 2026-12-04 verify after round 2: three runs failed only on Python app_test timing tests unrelated to this change (test_echo_cancel once, test_passthrough twice, the known flaky one; no Python code changed); fourth run passed
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 tests/golden/cli_golden.py What: the golden module and its recording were written before the red step. Why: the recording is the Python side the Rust tests compare with, made first to design the corpus. Effect: red for AC-001/AC-002 was recorded with the module moved aside (tests failed on its absence), then restored unchanged.
- 2026-12-04 .claude/rules/cli.md What: one line names apps/cli/src/env.rs as a port of main.py's .env parser to keep in sync. Why: the rule already says to keep main.py's and app.py's parsers in sync. Effect: docs only.
- 2026-12-04 test-change apps/cli/tests/args.rs apps/cli/tests/file_runs.rs What: cargo fmt rewrapped lines. Why: lint runs cargo fmt --check. Effect: layout only, no assertion changed.
- 2026-12-04 test-change apps/cli/tests/file_runs.rs What: cargo fmt rewrapped lines. Why: lint runs cargo fmt --check. Effect: layout only, no assertion changed.
- 2026-12-04 test-change apps/cli/tests/file_runs.rs What: every test runs a copy of mt-cli in a scratch folder; two tests added (a .env never changes the Soniox servers; a WAV cut short is sent to its end). Why: review round 1 (SEC-2, CR-10, CR-3, CR-4). Effect: no assertion weakened.
- 2026-12-04 test-change apps/cli/tests/args.rs What: runs a copy of mt-cli in a scratch folder. Why: review round 1 SEC-2 (a .env beside the built binary must never reach a test). Effect: no assertion changed.
- 2026-12-04 test-change apps/cli/src/env.rs What: test added for names and values past Windows' 32 767-unit limit. Why: review round 1 SEC-3 (set_var would panic with the value in its message). Effect: no assertion changed.

## Open questions
-

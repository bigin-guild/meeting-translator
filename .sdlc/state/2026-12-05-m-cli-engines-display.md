# 2026-12-05-m-cli-engines-display
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-05-m-cli-engines-display.md   (this feature's record for people)
Track: M   (sized up because: C39 split: C39a file-run half (engine, Display, --log auto); C39b devices and real-device runs remain; footprint: 14 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-05
Base: 38874f1
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 38874f1 tree 9ecea800fdc5a1a118a2e99b05696cd4fca080e9
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Python order: main.run warns for --terms then --max-speed/--max-lag, then need(OPENAI_API_KEY) (main.py:105-112)
- mt.openai_rt reads OPENAI_RT_URL/OPENAI_RT_TRANSCRIBE_MODEL at import, before load_env: read Server::from_env() before env::load (apps/cli/src/main.rs main())
- C38 F9/R2-8: apps/cli must declare features = ["openai"] on mt-engine
- Display width: shutil.get_terminal_size((100,20)).columns per redraw (mt/text.py:104)

## Tasks
1. **Python goldens: cli openai sessions, display module, golden_test checks** — AC-001 AC-002 AC-005
   - Files: `tests/golden/cli_golden.py`, `tests/golden/cli_cases.json`, `tests/golden/cli.json`, `tests/golden/display_golden.py`, `tests/golden/display_cases.json`, `tests/golden/display.json`, `tests/golden_test.py`
2. **Display with live line and console width** — AC-005 AC-006
   - Files: `apps/cli/src/display.rs`, `apps/cli/src/sink.rs`
3. **--engine openai, warnings, key, --log auto** — AC-001 AC-002 AC-003 AC-004 AC-007
   - Files: `apps/cli/src/main.rs`, `apps/cli/Cargo.toml`, `Cargo.lock`
4. **Rust tests** — AC-001 AC-002 AC-003 AC-004 AC-007
   - Files: `apps/cli/tests/file_runs.rs`, `apps/cli/tests/args.rs`
5. **Docs** — AC-001 AC-005
   - Files: `docs/parity/protocol.md`, `.claude/rules/tests-tools.md`

## Public Surface
- command `mt-cli --engine soniox|openai` — AC-003
- command `mt-cli --log [FILE]` — AC-007
- env `COLUMNS` — AC-006
- env `OPENAI_API_KEY` — AC-004
- env `OPENAI_RT_URL` — AC-001
- dependency `windows (apps/cli, features Win32_System_Console, Win32_System_SystemInformation)` — AC-006

## Test lock
- `apps/cli/src/display.rs` sha256:8355a5b880b27a35acc2892ae2768ba4f62b3647a62c581d82bb0a30178ed8fe
- `apps/cli/tests/args.rs` sha256:8169ebed452ca76bf9cee1072997219c988f718b5a7335c96c5d88cb8429de72
- `apps/cli/tests/file_runs.rs` sha256:a0c23bece924289365ecc80b324ecd928b65f61a65f74206f85e08fdcfb64cf6

## Gate log
- 2026-12-05 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-05 Stage 2: pass
- 2026-12-05 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-05 Stage 3: fail — round 1: F1 F2 F3 bugs to fix
- 2026-12-05 Stage 2: pass
- 2026-12-05 Stage 3: pass — round 2 passed; fixing low bug R2-6 test first
- 2026-12-05 Stage 2: pass
- 2026-12-05 Stage 3: pass

## Deviations
- 2026-12-05 test-change apps/cli/src/display.rs What: the AC-005/AC-006 tests left display.rs for apps/cli/tests/display.rs, which compiles src/display.rs as a module (#[path]) and reads output through a shared writer; columns_from made pub. Why: the tests sat in the file the feature writes, so the red run at Base could not tell them from the code; AC rows now name tests/display.rs. Effect: same assertions.
- 2026-12-05 test-change apps/cli/tests/file_runs.rs What: cargo fmt layout only (and the test-only caption_lines helper made a fn for lifetimes before the red run). Why: lint. Effect: none on assertions.
- 2026-12-05 apps/cli/tests/display.rs What: new test file for AC-005, AC-006. Why: see the display.rs test-change. Effect: none.
- 2026-12-05 test-change apps/cli/tests/display.rs What: the huge-COLUMNS bound is u32::MAX instead of 1 << 40. Why: review F3, the literal does not compile for a 32-bit usize. Effect: same check on 64-bit.
- 2026-12-05 apps/cli/tests/display_review.rs apps/cli/tests/log_review.rs What: new tests for review round 1 F1 (wipe flushed at once), F3 (huge COLUMNS saturates) and F2 (only the exact text auto names the log). Why: fixes are test-first. Effect: none on the plan.

## Open questions
-

# 2026-12-04-m-settings-port
Status: active
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-settings-port.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 10 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: 78c881e
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 78c881e tree 44e9c4c8e04772b0acf6a3dbcfe9cbc534810649
Current: Stage 3 – Review

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [ ] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Behaviour source: mt/settings.py at tag python-baseline-2026-12-03 (_fill quirks: nested objects filled from class defaults, bool into int/float, int(NaN) ValueError caught by load, int(inf) OverflowError raised, rows recompute divides by font_size*1.77)
- Python write_text is text mode: CRLF on Windows
- py_float_repr in crates/mt-core/src/events.rs:529 writes Python float repr

## Tasks
1. **JSON reader/writer like Python json** — AC-001 AC-002 AC-003
   - Files: `crates/mt-core/src/pyjson.rs`, `crates/mt-core/src/lib.rs`
2. **settings module** — AC-001 AC-002 AC-003 AC-004
   - Files: `crates/mt-core/src/settings.rs`, `crates/mt-core/tests/golden_settings.rs`
3. **Python golden harness and corpus** — AC-005 AC-006 AC-007 AC-008
   - Files: `tests/golden/settings_golden.py`, `tests/golden/settings_cases.json`, `tests/golden/settings.json`, `tests/golden_test.py`, `.claude/rules/tests-tools.md`, `docs/sdlc/changes/2026-12-04-m-settings-port.md`

## Public Surface
- export `mt_core::settings (Direction, Overlay, Settings, load, save, dumps, fill, snapshot, apply_profile, APP_WIDE, path, path_in, notes_path, notes_path_in, transcript_dir, transcript_dir_in, PyError)` — AC-001
- export `mt_core::pyjson (Json, loads, dumps)` — AC-002

## Test lock
- `crates/mt-core/tests/golden_settings.rs` sha256:c276e969d37c53a3c03baaeed16ed8f2755ea8eb74690b1fddee14c0f9339427
- `tests/golden_test.py` sha256:4fe4b7cb64e3d9cce8ec2831a58d77ddc6700c5882d875350698daed2f295eb7

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-04 Stage 3: fail — code review r1: F1 high, F4-F7 bugs to fix; F2, F3 tickets
- 2026-12-04 Stage 2: pass

## Deviations
- 2026-12-04 test-change crates/mt-core/tests/golden_settings.rs What: cargo fmt reformatted the file after the red step. Why: lint runs cargo fmt --check; no assertion changed.
- 2026-12-04 test-change crates/mt-core/tests/golden_settings.rs What: the path test passes the environment as OsString. Why: review r1 F5, the environment lookup takes OsString so non-Unicode values survive.

## Open questions
-

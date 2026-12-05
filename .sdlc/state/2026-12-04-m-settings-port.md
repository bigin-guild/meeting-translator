# 2026-12-04-m-settings-port
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-settings-port.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 10 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: 5438843
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 89a5123 tree bb85be2ba9caf977172b51f34a80f252d1601cd6
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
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
- `crates/mt-core/tests/settings_load_save.rs` sha256:6dd0c54ca5551bbc11b0972052cef294e5772592bce3eaa9177031c84f2d6f63
- `tests/golden_test.py` sha256:4fe4b7cb64e3d9cce8ec2831a58d77ddc6700c5882d875350698daed2f295eb7

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-04 Stage 3: fail — code review r1: F1 high, F4-F7 bugs to fix; F2, F3 tickets
- 2026-12-04 Stage 2: pass
- 2026-12-05 Stage 3: fail — review r2: F1 high; extra fix round allowed by Danh (D2, dot-a2 A2-4)
- 2026-12-05 red for the right reason: with the tests and golden of this round and pyjson.rs/settings.rs as at 89a5123, load_matches_python_golden fails (lone-low-in-field: Rust gave the default voice_name) and paths_match_python_golden fails (forward-slashes path string); verify red --at Base 5438843 recorded AC-001..AC-010 (Base has no settings module)
- 2026-12-05 Stage 2: pass
- 2026-12-05 Stage 3: pass — review r3 PASS; fixing low bug R3-4 (py_path '.' parts) test first: 3 path cases added, paths_match_python_golden failed on dot-parts, then passed
- 2026-12-05 Stage 2: pass
- 2026-12-05 Stage 3: pass

## Deviations
- 2026-12-04 test-change crates/mt-core/tests/golden_settings.rs What: cargo fmt reformatted the file after the red step. Why: lint runs cargo fmt --check; no assertion changed.
- 2026-12-04 test-change crates/mt-core/tests/golden_settings.rs What: the path test passes the environment as OsString. Why: review r1 F5, the environment lookup takes OsString so non-Unicode values survive.
- 2026-12-05 Base What: merged origin/main (5438843) into the branch (89a5123, conflicts in .claude/rules/tests-tools.md and tests/golden_test.py resolved by keeping both sides) and moved Base from 78c881e to 5438843. Why: PR #13 conflicted with main; dot-a2 A2-4 says merge, no rebase. Effect: the trust anchor sees a new Base; the coordinator asks Danh.
- 2026-12-05 test-change crates/mt-core/tests/golden_settings.rs What: the path test compares Python's path string with Rust's (was PathBuf by components); recorded_texts leaves out cases the golden marks save_raises. Why: review r2 F4 (forward slashes and trailing separators passed while the strings differed); Python's save raises on those cases, so there are no Python bytes to compare.
- 2026-12-05 test-change tests/golden_test.py What: merged main's tests; the drift test picks its case by id (alt-dst) not index 20; settings_recorded_texts leaves out save_raises cases; new tests test_settings_save_refusal_leaves_the_file and test_settings_corpus_covers_json_class. Why: review r2 F6 and F1 (dot-a2 A2-4); merge of origin/main.
- 2026-12-05 docs/sdlc/changes/2026-12-04-m-settings-port.md What: AC-002 narrowed to texts Python's save writes, AC-004 to Python's path string, AC-008 adds the JSON-class table, AC-009 and AC-010 added; three Decisions rows and the F1 table; lone surrogates leave Out of scope. Why: extra fix round Danh allowed (dot-a2 D2/A2-4): F1 by class, load falls back only where Python does. Effect: the trust anchor reports the change above Review.
- 2026-12-05 crates/mt-core/tests/settings_load_save.rs, tests/golden/settings_cases.json, tests/golden/settings.json, docs/sdlc/recurring-defects.md What: new data-safety test file; 31 load cases added (json-class), golden regenerated under python-baseline-2026-12-03 with additions only; F1 line in recurring defects. Why: dot-a2 A2-4.
- 2026-12-05 red record What: the red runs of rounds 1-2 were gone from .sdlc/.work/verify.json (later features' verify runs replaced it). Re-recorded: AC-001, AC-004..AC-010 with pyjson.rs, settings.rs and settings_golden.py as at 89a5123 (the code before this round: lone-surrogate and path-string cases fail); AC-002, AC-003 (their tests unchanged in what they check) with lib.rs as at Base, i.e. without the settings module, as the first red was. Why: verify needs a red record per AC. Effect: none on code.
- 2026-12-05 test-change crates/mt-core/tests/settings_load_save.rs What: cargo fmt wrapped one assert after the red step. Why: lint runs cargo fmt --check; no assertion changed.
- 2026-12-05 tests/golden/settings_cases.json, tests/golden/settings.json What: 3 path cases (dot-parts, unc-share-root, doubled-separators) added under python-baseline-2026-12-03, additions only. Why: review r3 R3-4.

## Open questions
-

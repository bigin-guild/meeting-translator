# 2026-12-03-m-fillers-port
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-03-m-fillers-port.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 13 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-03
Base: 56ea642
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 56ea642 tree 1fdacf375cfcf2c7f403decd93530d2976baa96b
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Python \w is exactly [\p{L}\p{N}_] (Unicode 15.0, checked over every code point); Rust \w adds marks, drops No
- re.IGNORECASE: i also matches İ and ı in Python, not under the regex crate's simple folding; k matches Kelvin sign in both
- str.isdigit = Nd plus 128 No digits in 20 ranges; isupper/islower = Uppercase/Lowercase properties (same as Rust char)
- Python split()/strip() whitespace = text.rs is_space (adds U+001C-U+001F)

## Tasks
1. **Golden generator, corpus and Python check** — AC-001 AC-002 AC-003
   - Files: `tests/golden_test.py`, `tests/golden/common.py`, `tests/golden/text_golden.py`, `tests/golden/fillers_golden.py`, `tests/golden/fillers_cases.json`, `tests/golden/fillers.json`
2. **Port mt/fillers.py into mt-core** — AC-004 AC-005 AC-006 AC-007 AC-008
   - Files: `crates/mt-core/src/fillers.rs`, `crates/mt-core/src/lib.rs`, `crates/mt-core/src/text.rs`, `crates/mt-core/Cargo.toml`, `crates/mt-core/tests/golden_fillers.rs`
3. **Docs and knowledge** — AC-003
   - Files: `knowledge/gotchas/python-rust-text-parity.md`, `README.md`, `docs/parity/python-tests.md`

## Public Surface
- export `mt_core::fillers::clean` — AC-004
- export `mt_core::fillers::live` — AC-005
- export `mt_core::fillers::backchannel` — AC-006
- export `mt_core::fillers::Repeats` — AC-007
- dependency `serde_json (dev) feature float_roundtrip` — AC-007

## Test lock
- `crates/mt-core/tests/golden_fillers.rs` sha256:de5858ef67318d36ef31dde3aecca3c6ae5e53445b9b3bb23d34f041b4ae5b37
- `tests/golden_test.py` sha256:13e04cc4f799fd7f7300e2489f8672fdaa32f14452e2db31e0e73dfecc409fb5

## Gate log
- 2026-12-03 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-03 Stage 2: pass
- 2026-12-03 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-03 test-change crates/mt-core/tests/golden_fillers.rs What: rustfmt wrapped one concat! call. Why: cargo fmt --all is part of lint; no assertion changed.
- 2026-12-03 knowledge/index.md What: the gotcha's index line names the new differences. Why: the gotcha now covers \w, isdigit and ignore-case. Effect: docs only.
- 2026-12-03 test-change tests/golden_test.py What: --write takes one module and its label (write_golden, test_write_takes_one_module_and_its_label); the hard-case set adds py-unicode-15. Why: review r1 F2 F3 (a shared label relabelled text.json; a refused write left text.json rewritten) and F1 (Unicode 15.0 cases).
- 2026-12-03 .claude/rules/tests-tools.md What: the --write line names the module argument. Why: review r1 F2 changed the command. Effect: docs only.
- 2026-12-04 test-change crates/mt-core/tests/golden_fillers.rs What: the missing-file message names --write fillers <baseline label>. Why: review r2 R2-F2, the command now takes the module.
- 2026-12-04 crates/mt-core/tests/golden_text.rs What: the missing-file message names --write text <baseline label>. Why: review r2 R2-F2, same stale usage in the text test. Effect: message only.

## Open questions
-

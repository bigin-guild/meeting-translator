# 2026-12-04-m-hotkey-parse
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-hotkey-parse.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 8 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: 0a4ae3d
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 0a4ae3d tree 8d03f7f222f13a1b1313e62312244d0b7211c222
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline, because one module, its golden and their tests fit one session

## Handoff
- Python source: mt/winutil.py:166-238 (tables, parse_hotkey, hotkey_spec, hotkey_problem); unchanged since tag python-baseline-2026-12-03
- Split: this is C29a (mt-core). C29b (mt-platform: Hotkeys for Windows, vk_down, key_down, mods_down, PTT_KEYS, MOD_NOREPEAT, manual checks) is a separate change
- Python whitespace: mt_core::text::strip; case maps with str::to_lowercase/to_uppercase (only ASCII results matter)
- Corpus written once by a scratch script: hand-picked cases plus one parse case per VK name and one spec case per VK code

## Tasks
1. **Golden corpus, generator and Python checks** — AC-003 AC-004 AC-005 AC-006 AC-007
   - Files: `tests/golden/hotkeys_cases.json`, `tests/golden/hotkeys_golden.py`, `tests/golden/hotkeys.json`, `tests/golden_test.py`, `.claude/rules/tests-tools.md`
2. **mt_core::hotkeys and its golden test** — AC-001 AC-002
   - Files: `crates/mt-core/src/hotkeys.rs`, `crates/mt-core/src/lib.rs`, `crates/mt-core/tests/golden_hotkeys.rs`

## Public Surface
- export `mt_core::hotkeys::parse_hotkey` — AC-001
- export `mt_core::hotkeys::hotkey_spec` — AC-002
- export `mt_core::hotkeys::hotkey_problem` — AC-001
- export `mt_core::hotkeys::HotkeyError` — AC-001
- export `mt_core::hotkeys::MOD_ALT/MOD_CONTROL/MOD_SHIFT/MOD_WIN` — AC-001

## Test lock
- `crates/mt-core/tests/golden_hotkeys.rs` sha256:33d6cd8b6ad7909612c312d284e9b13bf6449703f13b090db141f841ba32c00e
- `tests/golden_test.py` sha256:8f0bfbc22f429f450e2698a33daca71c41c7701737830e23ddd0a194026e9f6f

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-04 Stage 3: fail — round 1: F1 high (overflow panic), F2 low
- 2026-12-04 verify after r1 fix: run 1 failed only at test_passthrough (known flaky, clock granularity), run 2 PASS
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass — round 2 PASS; nits R2-1, R2-2, R2-4 fixed in passing, re-verify
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 crates/mt-core/tests/golden_hotkeys.rs What: AC-001/AC-002 red recorded with the module stubbed by todo!() and tests/golden/hotkeys.json not yet written, so the Rust tests failed on the missing golden first. Why: the golden comes from hotkeys_golden.py, whose absence was the red of AC-003..007. Effect: none on coverage; both Rust tests now pass against the golden.
- 2026-12-04 test-change tests/golden_test.py What: test_hotkeys_corpus_covers_the_python_test_and_edges also asks for an F-number at or past the u32 limit; corpus gains 5 F-number cases (golden only adds cases). Why: review r1 F1/F2, parse_hotkey overflowed on F4294967295. Effect: AC-001 now fails on the old vk_of (seen: add overflow panic) and passes on the fix.

## Open questions
-

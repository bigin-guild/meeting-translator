# 2026-12-03-m-parity-golden-text
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-03-m-parity-golden-text.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 9 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && cargo test --workspace`
Started: 2026-12-03
Base: e5b770f
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: e5b770f tree ab088e4c2d4266eea8ebcd4d3ba723a97f177ddd
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Spec: meeting-translator-spec architecture/parity.md tier 1; roadmap lo-trinh.md ports text first
- Python str.isspace = Unicode White_Space plus U+001C-U+001F; Rust \s and trim() lack the latter
- SentenceBuffer cut: rfind(', ') == 0 does not fall back to rfind(' ') and cuts nothing (mt/text.py:41-46)
- pending is read by mt/captions.py:95,134 and mt/soniox.py:1047: expose it read-only

## Tasks
1. **Golden generator, corpus and Python check** — AC-001 AC-002 AC-003
   - Files: `tests/golden_test.py`, `tests/golden/text_golden.py`, `tests/golden/text_cases.json`, `tests/golden/text.json`
2. **Port mt/text.py into mt-core** — AC-004 AC-005 AC-006
   - Files: `crates/mt-core/src/text.rs`, `crates/mt-core/src/lib.rs`, `crates/mt-core/Cargo.toml`, `Cargo.lock`, `crates/mt-core/tests/golden_text.rs`
3. **Test command and docs** — AC-001
   - Files: `.sdlc/config.json`, `.claude/rules/tests-tools.md`, `README.md`

## Public Surface
- export `mt_core::text::words` — AC-004
- export `mt_core::text::split_sentences` — AC-005
- export `mt_core::text::SentenceBuffer` — AC-006
- dependency `regex` — AC-004
- dependency `serde_json (dev)` — AC-004
- config `commands.test` — AC-001

## Test lock
- `crates/mt-core/tests/golden_text.rs` sha256:543d7f0f66db3f0d4ead788b39dab68dc66c56e2a0c08db6bdbf0492a6d54c48
- `tests/golden_test.py` sha256:774f76488a859b4098ed722e3990c680932e9f19196e068204335b4a3af7ab11

## Gate log
- 2026-12-03 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-03 Stage 2: pass
- 2026-12-03 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-03 Stage 3: fail — review r1: F1, F2 bugs to fix; F3-F5 fixed in passing; F6 kept out of the commit
- 2026-12-03 Stage 2: pass
- 2026-12-03 Stage 3: pass

## Deviations
- 2026-12-03 test-change crates/mt-core/tests/golden_text.rs What: rustfmt line wrapping only, no assertion changed. Why: lint runs cargo fmt --check; the test was written before formatting.
- 2026-12-03 test-change tests/golden_test.py What: three tests added (repeated case id refused, unknown buffer op refused, drift report names the differing step); existing assertions unchanged. Why: review r1 F1, F2, F4, each proven failing before its fix.

## Open questions
-

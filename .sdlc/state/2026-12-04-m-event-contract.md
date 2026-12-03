# 2026-12-04-m-event-contract
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-event-contract.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 11 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: c1ce88a
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: c1ce88a tree f392ddfee70f0cdaef1b908fa5b602d7aacdb273
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Emitters: soniox.py _transcribe 255-384, _Mishear 390-480, _TTS.say 546-591, _replay 602-614, _on_track 762, speak 880-1164; session.py SelfEchoFilter 45-76, Session 539-911; openai_rt.py 55-77
- Writers: main.py Sink._write_log (json.dumps ensure_ascii=False); app.py _raw_write 3062 (same plus default=str), on_event 3109 skips level, _mishear_save 1829 pops pcm and may add audio
- tts_start/tts_end/audio are (track, payload) on overlap tracks >0 (soniox._on_track); session.deliver unwraps them; never logged
- Q2: names and payloads as Python; payload unstable between emitters means park

## Tasks
1. **Event table and its Python check** — AC-001
   - Files: `docs/parity/events.md`, `tests/golden_test.py`, `tests/golden/events_golden.py`
2. **Golden corpus and lines from the real writers** — AC-002 AC-003
   - Files: `tests/golden/events_cases.json`, `tests/golden/events.json`, `tests/golden/events_golden.py`, `tests/golden_test.py`
3. **Rust events, commands and log line** — AC-004 AC-005 AC-006 AC-007 AC-008
   - Files: `crates/mt-core/src/events.rs`, `crates/mt-core/src/lib.rs`, `crates/mt-core/Cargo.toml`, `Cargo.lock`, `crates/mt-core/tests/golden_events.rs`
4. **Docs** — AC-001
   - Files: `README.md`, `.claude/rules/tests-tools.md`, `.claude/rules/engines.md`

## Public Surface
- export `mt_core::events::Event` — AC-008
- export `mt_core::events::Command` — AC-008
- export `mt_core::events::LogRecord` — AC-004
- export `mt_core::events::py_float_repr` — AC-006
- dependency `serde` — AC-004
- dependency `serde_json` — AC-004

## Test lock
- `crates/mt-core/tests/golden_events.rs` sha256:9d9a87ac3782b933df82938af15cf723fb9a24a4fb5b8532e20390beee778a8b
- `tests/golden_test.py` sha256:d7d491e2877b96dc44867d6ee89f507446878bc26e1d6cab5f5e8fdf10402179

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-04 Stage 3: pass — doc-only follow-ups of review round 1 (F1, F2): reverify
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 knowledge/gotchas/python-rust-text-parity.md, knowledge/index.md What: a line on Python's JSON float spelling and round(), and the index line. Why: the port found Rust's shortest float digits can differ from Python's (case py-nearest-of-two-shortest). Effect: docs only.
- 2026-12-04 test-change crates/mt-core/tests/golden_events.rs What: rustfmt layout only (cargo fmt --all). Why: lint runs cargo fmt --check. Effect: none on what is tested.

## Open questions
-

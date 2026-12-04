# 2026-12-04-m-overlap-tracks
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-overlap-tracks.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 7 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: f50f2f5
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: f50f2f5 tree fc7e8755b14c7a89656439424e7508b82dfba87f
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline

## Handoff
- Python reference: mt/soniox.py _Tracks 634-759, _on_track 762, speak worker 1032-1129 (unchanged since tag python-baseline-2026-12-03)
- Worker main path passes the language per sentence (C17); tracks keep a language per connection the same way
- Replayers hold the worker's sender, so a dropped speak left the worker alive: a stop-on-drop guard ends it

## Tasks
1. **Tracks and on-track tagging** — AC-001 AC-002
   - Files: `crates/mt-engine/src/soniox/tracks.rs`, `crates/mt-engine/src/soniox.rs`, `crates/mt-engine/tests/soniox_tracks.rs`
2. **Overlap in speak, TTS meter factory, stop on drop** — AC-003 AC-004 AC-005 AC-006 AC-007
   - Files: `crates/mt-engine/src/soniox/speak.rs`, `crates/mt-engine/tests/soniox_overlap.rs`, `crates/mt-engine/tests/soniox_speak.rs`, `crates/mt-engine/tests/soniox_relay.rs`

## Public Surface
- export `mt_engine::soniox::tracks::{Tracks, TrackVoice, Said, OVERLAP_VOICES, OVERLAP_MIN_SENTENCES}` — AC-001
- export `mt_engine::soniox::speak::Live::overlap` — AC-003
- export `mt_engine::soniox::speak::speak (tts_meter becomes a factory)` — AC-003

## Test lock
- `crates/mt-engine/tests/soniox_overlap.rs` sha256:b9c91347453b43c79bec096abaa27d4330bf5fe81525b26c652de289ebeb7c29
- `crates/mt-engine/tests/soniox_speak.rs` sha256:ca96ada432a9683f2dd9622c4dd4b0638e0109121c3bb8baa787841385ac86de
- `crates/mt-engine/tests/soniox_tracks.rs` sha256:a27bbd4a76b7606a40de68ee81930464030149c9e3235e872c8e962a59012695

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-04 Stage 3: fail — review r1: F3 slot panic swallowed; F7 comments
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass — review r2 PASS; fixing R2-F1, R2-F5 (low/medium bugs) test first
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 speak.rs What: no stop-on-drop guard (the plan's handoff named one). Why: the worker's stop channel already closes when speak is dropped (wait_for ends); a guard written first changed nothing (AC-006 passed with its Drop emptied). Effect: the decision row says so; no new type.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_tracks.rs crates/mt-engine/tests/soniox_overlap.rs What: cargo fmt rewrapped lines after the red step. Why: lint runs cargo fmt --check; no assertion changed.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_overlap.rs What: cargo fmt rewrapped lines after the red step. Why: lint runs cargo fmt --check; no assertion changed.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_tracks.rs What: review r1 F3 added two tests (a slot's panic surfaces from finish and from close) and a panicking stand-in voice. Why: F3 found slot panics swallowed; no existing assertion changed.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_speak.rs What: review r1 F7 reworded the comment on overlap: false. Why: the comment cited a change id against the code-style rule; no assertion changed.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_tracks.rs What: review r2 R2-F1 and R2-F5 added two tests (a finish dropped midway leaves the slots for close to stop; abort does not hide a panic). Why: both bugs were found in round 2; no existing assertion changed.

## Open questions
-

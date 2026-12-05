# 2026-12-04-m-platform-traits
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-platform-traits.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 18 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: adb8d7a
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: adb8d7a tree 9e74f16b6a2f2f0ff6ea062857151f425d8081c5
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: one session

## Handoff
- Python call sites at tag python-baseline-2026-12-03: mt/session.py:677-836 (audio.capture, proc_capture.capture, audio.device_name, audio.Player), session.py:437-490 (approute.endpoint_id, volume.app_levels, volume.peaks, volume.app_pids); app.py:592-602, 708-735, 1801, 2140-2233, 2767, 3421-3435 (AppRouter, OriginalVolume, Hotkeys, key_down, keystore.put)
- FakeAudio implements both AudioCapture and AudioOutput, so their methods are named capture and output (open would be ambiguous)
- Rule 12: drop crates/mt-platform/tests/smoke.rs once real tests exist

## Tasks
1. **Error type, the seven traits and NotSupported** — AC-001 AC-002
   - Files: `crates/mt-platform/src/lib.rs`, `crates/mt-platform/src/audio.rs`, `crates/mt-platform/src/route.rs`, `crates/mt-platform/src/volume.rs`, `crates/mt-platform/src/keys.rs`, `crates/mt-platform/src/hotkeys.rs`, `crates/mt-platform/src/virtual_mic.rs`, `crates/mt-platform/src/unsupported.rs`, `crates/mt-platform/tests/unsupported.rs`
2. **In-memory fakes** — AC-003 AC-004 AC-005 AC-006 AC-007 AC-008 AC-009 AC-010
   - Files: `crates/mt-platform/src/fake.rs`, `crates/mt-platform/src/fake/audio.rs`, `crates/mt-platform/src/fake/router.rs`, `crates/mt-platform/src/fake/volume.rs`, `crates/mt-platform/src/fake/keys.rs`, `crates/mt-platform/src/fake/hotkeys.rs`, `crates/mt-platform/src/fake/virtual_mic.rs`, `crates/mt-platform/tests/fakes.rs`, `crates/mt-platform/tests/smoke.rs`

## Public Surface
- export `mt_platform (PlatformError, Result, AudioCapture, Capture, CaptureSource, CaptureKind, DeviceKind, Devices, AudioOutput, OutputStream, AppRouter, AppVolume, KeyStore, Hotkeys, HotkeyRegistration, Callback, VirtualMic, NotSupported)` — AC-001
- export `mt_platform::fake (FakeAudio, FakeRouter, FakeVolume, FakeKeyStore, FakeHotkeys, FakeVirtualMic)` — AC-003

## Test lock
- `crates/mt-platform/tests/fakes.rs` sha256:6acc300d881a1beb1b3bef96397304c0c5d2af2e767632c8d005705def2cb015
- `crates/mt-platform/tests/unsupported.rs` sha256:d3b3fa330e8162bcb4ebb122ca490cea24015bc24bae47dfa68c608390df5a48

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code review (Public Surface not none), not asked: low risk
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 test-change crates/mt-platform/tests/fakes.rs What: the 'app not running gives Failed' check moved before the App kind is marked unsupported; cargo fmt layout. Why: the test asked an unsupported kind for a Failed error, which AC-004 orders the other way (unsupported first). Effect: same assertions, in an order that matches AC-004
- 2026-12-04 test-change crates/mt-platform/tests/unsupported.rs What: cargo fmt layout only. Why: lint runs cargo fmt --check. Effect: none
- 2026-12-04 crates/mt-platform/tests/smoke.rs What: deleted. Why: handoff rule 12, the crate now has real tests. Effect: none
- 2026-12-04 crates/mt-platform/tests/fakes_review.rs What: new test file for review round 1 (F1 F2 F3 F4 F7 F9), each red before its fix. Why: review findings are fixed test first. Effect: device specs in every fake resolve as audio.best_match (exact, starts with, contains), refining AC-003's 'exact, else containing'; FakeAudio::device_name ignores refuse; caller closures never run or drop under a fake's lock; FakeVolume::app_levels resolves the device and ignores exe case; FakeVolume::recover merges the backup (FakeRouter::recover keeps Python's replace)

## Open questions
-

# 2026-12-04-m-windows-audio-devices
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-windows-audio-devices.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 16 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: 755137c
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 755137c tree b5fb718a06a5dfc2051f1ea2839021488a5ed7f0
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline

## Handoff
- Python reference: git show python-baseline-2026-12-03:mt/audio.py (devices 96, best_match 147, find_device 160, capture 196, cable_key 458, cable_input 465), mt/session.py same_device 514, mt/approute.py default_device 139 and cable_mic 169
- Loopback with wasapi 0.28 verified on this machine (EventsShared, autoconvert, Direction::Capture on a render device); this machine has 3 outputs and no microphone, so the mic test skips
- mt_dsp::resample::Resampler::new(in_rate, channels, out_rate).process(&[i16]) is audio.Resampler (channel mean cut toward zero)

## Tasks
1. **Golden generator, corpus, golden file and golden_test cases** — AC-001 AC-002 AC-003 AC-004
   - Files: `tests/golden/devices_golden.py`, `tests/golden/devices_cases.json`, `tests/golden/devices.json`, `tests/golden_test.py`
2. **Pure device rules** — AC-001 AC-002 AC-003 AC-004 AC-005
   - Files: `crates/mt-platform/src/device.rs`, `crates/mt-platform/tests/golden_devices.rs`, `crates/mt-platform/tests/devices.rs`
3. **default_output on the trait, NotSupported and FakeAudio** — AC-011
   - Files: `crates/mt-platform/src/audio.rs`, `crates/mt-platform/src/unsupported.rs`, `crates/mt-platform/src/fake/audio.rs`, `crates/mt-platform/src/lib.rs`
4. **Wasapi: listing, capture, output, cable names** — AC-003 AC-006 AC-007 AC-008 AC-009 AC-010
   - Files: `crates/mt-platform/src/win.rs`, `crates/mt-platform/tests/wasapi.rs`, `crates/mt-platform/Cargo.toml`, `Cargo.lock`
5. **Parity map and test rules name the new golden** — AC-004
   - Files: `docs/parity/python-tests.md`, `.claude/rules/tests-tools.md`

## Public Surface
- export `mt_platform::device (DeviceTable, Endpoint, best_match, cable_key, cable_input, cable_mic, same_device, is_virtual_mic)` — AC-001
- export `mt_platform::Wasapi` — AC-006
- export `AudioOutput::default_output, FakeAudio::set_devices` — AC-011
- dependency `wasapi 0.28 (Windows only), regex, mt-core, mt-dsp; serde_json (dev)` — AC-006

## Test lock
- `crates/mt-platform/tests/devices.rs` sha256:ae2c825dc742372c5db7c31c53f673e42bf17d0635bb8b75d57b0686f3ac5acb
- `crates/mt-platform/tests/golden_devices.rs` sha256:4bb744c88e335bd90794df8866e643bcf601e5ae1fcc4048b7e08fa35de8a60d
- `crates/mt-platform/tests/wasapi.rs` sha256:81dfe5744a8558aa3ec988ba15b8a674f68cb1da9b55b4597c64d46304a20686

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 verify run 1: cargo test stopped at mt-dsp golden_echo (untouched by this change, no message kept); not reproduced in 2 full workspace runs and 60 direct runs of both builds of the binary: treated as a flake, reported
- 2026-12-04 AC-013 red recorded by putting todo!() back in Wasapi's VirtualMic for the run, then restoring win.rs from a copy
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code-review (Public Surface not none), not asked: low risk
- 2026-12-04 Stage 3: fail — review r1: F1 high, F2-F6 bugs to fix
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass — review r2 PASS; fixing R2-2, R2-3, R2-4, R2-6 before Ship
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 test-change crates/mt-platform/tests/golden_devices.rs crates/mt-platform/tests/wasapi.rs What: cargo fmt rewrapped lines after the red step. Why: lint runs cargo fmt --check; no assertion changed.
- 2026-12-04 test-change crates/mt-platform/tests/wasapi.rs What: cargo fmt rewrap; play_silence now returns only once the player has written its first block. Why: the loopback capture opened before the player and heard nothing for part of its 1.5 s (4 pieces, flaky in the full run); no assertion changed.
- 2026-12-04 test-change crates/mt-platform/tests/golden_devices.rs What: cargo fmt rewrap only. Why: lint runs cargo fmt --check.
- 2026-12-04 docs/sdlc/changes/2026-12-04-m-windows-audio-devices.md What: AC-003's Windows check (cable_names_on_windows) moved to its own AC-013. Why: verify's test lock keeps one red-at-Base record per AC, so an AC with tests in two files can never clear a test-file change. Effect: same tests, one more AC id.
- 2026-12-04 test-change crates/mt-platform/tests/wasapi.rs What: has_output, has_mic and cable_names_on_windows treat a failed device listing as no device (review F5). Why: a machine whose audio service is off must skip, not fail; no assertion changed.
- 2026-12-04 test-change crates/mt-platform/tests/wasapi.rs What: cable_names_on_windows skips when devices cannot be listed and checks the found recording end by its cable key only (review R2-3, R2-4). Why: a machine without an audio service must skip; cable_mic reads every active endpoint, devices() only those that open.

## Open questions
-

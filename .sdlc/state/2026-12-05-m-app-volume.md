# 2026-12-05-m-app-volume
Status: active
Process: 3
Change: docs/sdlc/changes/2026-12-05-m-app-volume.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 17 files)
Risk: high   (changes other programs' system-wide mixer volume, kept by Windows across restarts (constitution IV); request marks it sensitive, plan needs the product lead)
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-05
Base: f0aae22
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Current: Stage 1 – Define

## Stages
- [ ] 1 Define   — the change file, the plan sections below
- [ ] 2 Build
- [ ] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline

## Handoff
- Python reference unchanged since the tag: mt/volume.py (sessions 34, capture_sessions 40, peaks 45, _sessions 61, raise_own 131, app_levels 153, OriginalVolume 174, app_pids 295); app.py:592 backup path settings.path().parent/'volume_restore.json'; mt/approute.py:158 endpoint_id; tests/app_test.py:3160 test_original_volume_logic, 3250 test_original_volume, 4589 test_mixer_levels_on_the_way, 4682 test_mixer_peaks
- Python writes the backup AFTER lowering (volume.py:287 _write_backup at end of apply) and swallows OSError (volume.py:211); this plan writes it before each change and refuses to lower without it (Decisions, Dừng và hỏi 1)
- Trait already exists: crates/mt-platform/src/volume.rs:7 AppVolume (apply takes &dyn Fn(u32)->bool, not Send); session caller crates/mt-engine/src/session/original.rs:60-118 (matches is a set lookup); RaiseOwn type crates/mt-platform/src/relay.rs:15
- COM helper thread: crates/mt-platform/src/win.rs:52 on_com_thread; process snapshot win.rs:316 processes(); endpoint names and ids win.rs:81 list() and :142
- Hardware: this machine has no VB-Cable and no mic (baseline skips test_original_volume); the cable tests skip here, the read-only ones run. Never set MT_TEST_MIXER in verify

## Tasks
1. **Golden for the restore file: Python generator on a Windows-like fake mixer, corpus, golden file, golden_test cases, parity map and test rules** — AC-007
   - Files: `tests/golden/volume_golden.py`, `tests/golden/volume_cases.json`, `tests/golden/volume.json`, `tests/golden_test.py`, `docs/parity/python-tests.md`, `.claude/rules/tests-tools.md`
2. **OriginalVolume core, Mixer trait, backup read and atomic write before each change, app_pids, raise_own and app_levels rules; serde_json to dependencies** — AC-001 AC-002 AC-003 AC-004 AC-005 AC-006 AC-008 AC-009
   - Files: `crates/mt-platform/src/volume.rs`, `crates/mt-platform/src/lib.rs`, `crates/mt-platform/Cargo.toml`, `Cargo.lock`
3. **FakeMixer (Windows-like per-program memory, backup check at each set) and the logic tests** — AC-001 AC-002 AC-003 AC-004 AC-005 AC-006 AC-007 AC-008 AC-009
   - Files: `crates/mt-platform/src/fake/mixer.rs`, `crates/mt-platform/src/fake.rs`, `crates/mt-platform/tests/original_volume.rs`, `crates/mt-platform/tests/golden_volume.rs`
4. **WinVolume: COM sessions, capture_sessions, peaks, app_levels, raise_own on a helper thread; windows features; hardware tests (cable only, MT_TEST_MIXER opt-in)** — AC-010 AC-011
   - Files: `crates/mt-platform/src/win/mixer.rs`, `crates/mt-platform/src/win.rs`, `crates/mt-platform/Cargo.toml`, `crates/mt-platform/tests/mixer_windows.rs`

## Public Surface
- export `mt_platform::WinVolume (new, raise_own; impl AppVolume)` — AC-010
- export `mt_platform::{OriginalVolume, Mixer, app_pids, volume_backup_path}` — AC-001
- export `mt_platform::fake::FakeMixer` — AC-001
- dependency `serde_json (dev -> normal), windows features Win32_Media_Audio_Endpoints and Win32_System_Com` — AC-007
- env `MT_TEST_MIXER (tests only: opt-in for the real-mixer test)` — AC-011

## Gate log
- 2026-12-05 Define: plan written; parked at go-ahead per A2 D5 (sensitive: changes other apps' mixer volume). Not advanced to Build; waiting for Danh's approval of the plan and answers to Dừng và hỏi 1-4

## Deviations
-

## Open questions
- Dừng và hỏi 1 (backup order): write volume_restore.json BEFORE each change and refuse to lower when it cannot be written (Python writes after and ignores errors). Proposed: yes (constitution IV, request).
- Dừng và hỏi 2 (atomic write): tmp file + rename instead of Python's in-place write. Proposed: yes; Python reads the result unchanged.
- Dừng và hỏi 3 (hardware test): the real-mixer test (test_original_volume port) runs only with VB-Cable AND MT_TEST_MIXER=1, else SKIP; tone tests play into VB-Cable only. Proposed: yes (rule 15, A2 ban on changing volumes).
- Dừng và hỏi 4 (shared file): Python and Rust running at once share volume_restore.json (Q6); proposed: not supported, no lock, recorded as a risk.

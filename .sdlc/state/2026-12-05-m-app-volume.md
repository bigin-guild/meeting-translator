# 2026-12-05-m-app-volume
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-05-m-app-volume.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 17 files)
Risk: high   (changes other programs' system-wide mixer volume, kept by Windows across restarts (constitution IV); request marks it sensitive, plan needs the product lead)
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-05
Base: c7fcdca
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 915e19e tree 818053b3bbc092be0cf55244e7a01a49a4c75c5a
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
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

## Test lock
- `crates/mt-platform/tests/golden_volume.rs` sha256:ec81ec9efdf06026a10c5c782f72256ce91bd69f3b6093a1c718538733cef6cf
- `crates/mt-platform/tests/mixer_windows.rs` sha256:ff03bab793b5c9733a6b5701c9bf8e8114f69f91ad6d55049fd37fcbcd18d9be
- `crates/mt-platform/tests/original_volume.rs` sha256:c7efeee75873e35cd0fd945a5e10dc1d27fba1295177d6da2a34042ff15cc7a3

## Gate log
- 2026-12-05 Define: plan written; parked at go-ahead per A2 D5 (sensitive: changes other apps' mixer volume). Not advanced to Build; waiting for Danh's approval of the plan and answers to Dừng và hỏi 1-4
- 2026-12-06 plan approved by Danh via hook (approvals.json 2026-12-06T04:36:10Z): Dừng và hỏi 1-4 take the proposals
- 2026-12-06 Stage 1: pass — plan approved by Danh (dialog); Dừng và hỏi 1-4 answered with the proposals
- 2026-12-06 Stage 2: pass
- 2026-12-06 review: ran security (Risk: high) and code (Public Surface, Risk: high, crash mid-write failure mode); high-risk M, unattended run: took the recommendation
- 2026-12-06 Stage 3: fail — review r1: CR-1, CR-2, CR-5, S-02 (and S-01 fsync) back to Build
- 2026-12-06 Stage 2: pass
- 2026-12-06 Stage 3: pass — review r2 passed (security, code); fixing round-2 bugs CR2-2 (= S-05) and CR2-6 test first, closed by verify
- 2026-12-06 Stage 2: pass — round-2 bugs CR2-2, CR2-6 fixed test first; closed by verify
- 2026-12-06 Stage 3: pass

## Deviations
- 2026-12-06 Base f0aae22 What: the branch merged origin/main (c7fcdca, C26) after Define, so the Base anchor no longer names the branch's fork point. Why: keep PR #47 mergeable with C26 landed. Effect: diffs against Base include C26's merged files; coordinator asks Danh.
- 2026-12-06 Task 2 Cargo.toml / crates/mt-core/src/pyval.rs What: the restore file is read and written with mt_core::pyjson (json.loads/json.dumps as Python, key order kept) and mt_core::pyval's float()/int(), made pub; serde_json stays a dev-dependency, so no dependency changes. Why: Python's recover iterates the file in document order (setdefault) and converts with float()/int() (numeric strings, bools, NaN); pyjson/pyval already reproduce them, serde_json would sort keys. Effect: Public Surface gains mt_core::pyval::{float,int} as pub; the serde_json move in the plan is dropped.
- 2026-12-06 Mixer trait shape What: Mixer has own_pid, processes, outputs (id,name), sessions(device, visitor over (pid, &mut dyn Session)) and peaks; OriginalVolume<M> holds it, WinVolume wraps OriginalVolume<WinMixer>. Why: a COM session object lives only on the helper thread, so the logic visits sessions there instead of holding handles; own_pid lets the golden replay Python's pid. Effect: none on the ACs.
- 2026-12-06 Base c7fcdca What: Base moved from f0aae22 to c7fcdca, the origin/main this branch merged. Why: diffs against f0aae22 list C26 and other merged changes as this change's drift. Effect: diff, drift check and review cover only C27's files.
- 2026-12-06 test-change crates/mt-platform/tests/golden_volume.rs What: cargo fmt --all reflowed it after the red step. Why: lint runs cargo fmt --check; no assertion changed.
- 2026-12-06 test-change crates/mt-platform/tests/mixer_windows.rs What: cargo fmt --all reflowed it after the red step. Why: lint runs cargo fmt --check; no assertion changed.
- 2026-12-06 test-change crates/mt-platform/tests/original_volume.rs What: cargo fmt --all reflowed it after the red step. Why: lint runs cargo fmt --check; no assertion changed.
- 2026-12-06 test-change crates/mt-platform/tests/mixer_windows.rs What: real_mixer_lowers_and_recovers puts the child back through a Drop guard (recover, kill, remove the folder) and reads levels without expect between apply and recover. Why: review S-02, AC-011 says cleanup always recovers; a panic there left the child's exe lowered in Windows. Effect: no assertion weakened.
- 2026-12-06 crates/mt-platform/tests/original_volume_review.rs What: a new test file for review round 1 (CR-1, CR-2: a refused pass keeps the level and every lowered program; CR-5: FakeMixer leaves pid 0 out). Why: findings fixed test first. Effect: proves AC-003 and AC-005 further; no new AC.
- 2026-12-06 test-change crates/mt-platform/tests/mixer_windows.rs What: tone_child drains the child's stdout on a thread after PLAYING. Why: review CR2-6, the closed pipe made the child's last println panic. Effect: no assertion changed.
- 2026-12-06 capture_sessions What: not written; each_session takes the data flow and is called with eRender only. Why: an unused capture helper is dead code under clippy -D warnings (review CR2-3). Effect: C28 adds the capture call.
- 2026-12-06 Public Surface What: also exported Session and Visit (the Mixer trait's signature), raise_own (the rule over a Mixer), volume_backup_path_in (the path for a given environment) and fake::SetSeen (FakeMixer's record). Why: review CR2-5; each is needed by the trait or its tests. Effect: none on the ACs.

## Open questions
- Dừng và hỏi 1 (backup order): write volume_restore.json BEFORE each change and refuse to lower when it cannot be written (Python writes after and ignores errors). Proposed: yes (constitution IV, request).
- Dừng và hỏi 2 (atomic write): tmp file + rename instead of Python's in-place write. Proposed: yes; Python reads the result unchanged.
- Dừng và hỏi 3 (hardware test): the real-mixer test (test_original_volume port) runs only with VB-Cable AND MT_TEST_MIXER=1, else SKIP; tone tests play into VB-Cable only. Proposed: yes (rule 15, A2 ban on changing volumes).
- Dừng và hỏi 4 (shared file): Python and Rust running at once share volume_restore.json (Q6); proposed: not supported, no lock, recorded as a risk.

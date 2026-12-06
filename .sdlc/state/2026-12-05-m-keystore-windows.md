# 2026-12-05-m-keystore-windows
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-05-m-keystore-windows.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 8 files)
Risk: high   (secrets: API keys in Windows Credential Manager (areas.sensitive))
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-05
Base: b9f697f
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 8f50163 tree faeed5139c960786c48ff62c91f2963a32451e91
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline, one part: about 8 files in one crate

## Handoff
- Python reference: mt/keystore.py at tag python-baseline-2026-12-03 (unchanged on main): PREFIX, KEYS, CREDENTIAL fields, get/put/load_into_env; test_keystore at tests/app_test.py:1462
- Trait and fakes from C23: crates/mt-platform/src/keys.rs (KeyStore: get -> Result<Option<String>>, put; empty value deletes), src/fake/keys.rs (FakeKeyStore, Debug lists names only), src/unsupported.rs:92 (NotSupported refuses with Unsupported("KeyStore"))
- Windows module layout: crates/mt-platform/src/win.rs declares mod hotkeys and pub use WinHotkeys; lib.rs re-exports under cfg(windows); failed() helper at src/win.rs:46 turns an error into PlatformError::Failed
- windows = 0.62.2 in crates/mt-platform/Cargo.toml: add feature Win32_Security_Credentials (CredReadW, CredWriteW, CredDeleteW, CredFree, CREDENTIALW, CRED_TYPE_GENERIC, CRED_PERSIST_LOCAL_MACHINE); no new crate
- Edition 2024: std::env::set_var is unsafe, so load_into_env takes is_set/set closures and the crate stays free of that unsafe
- Store limits: blob at most 2560 bytes (CRED_MAX_CREDENTIAL_BLOB_SIZE), ERROR_NOT_FOUND = 1168; a test value over 2560 bytes makes CredWriteW fail (AC-004)
- Plan is written on the proposed answers to Q-1..Q-4 in the change file's Questions for the product lead; if Danh changes one, revise Decisions, ACs and tasks before the build
- Risk: a test that panics between put and delete leaves an entry; every Windows test owns a drop guard deleting its MT_RUST_TEST_DELETE_ME* names

## Tasks
1. **Key names, prefix and load_into_env** — AC-005 AC-006 AC-007 AC-008
   - Files: `crates/mt-platform/src/keys.rs`, `crates/mt-platform/src/lib.rs`, `crates/mt-platform/tests/keys_env.rs`
2. **WinKeyStore on Credential Manager** — AC-001 AC-002 AC-003 AC-004
   - Files: `crates/mt-platform/Cargo.toml`, `crates/mt-platform/src/win.rs`, `crates/mt-platform/src/win/keys.rs`, `crates/mt-platform/tests/keystore_windows.rs`
3. **Credential storage decision names the Rust store** — AC-009
   - Files: `knowledge/decisions/2026-12-credential-storage.md`

## Public Surface
- export `mt_platform::WinKeyStore` — AC-001
- export `mt_platform::PREFIX` — AC-005
- export `mt_platform::KEYS` — AC-005
- export `mt_platform::load_into_env` — AC-006
- dependency `windows feature Win32_Security_Credentials` — AC-001

## Test lock
- `crates/mt-platform/tests/keys_env.rs` sha256:54be18b34424708d4502368d064139cfe51318740641f476dc010284d623e33a
- `crates/mt-platform/tests/keystore_windows.rs` sha256:e312b601432c46348fbc83f083fb54cd6b30263e7ab57a6cbb7337455eec72be

## Gate log
- 2026-12-05 Define: waiting for approval (high-risk M, sensitive: secrets). Unattended A2 run (dot-a2.md D5): parked at go-ahead, not asked. Open: Q-1 keyring vs direct API (proposed: direct API via windows), Q-2 storage change (proposed: none), Q-3 read-failure semantics (proposed: Python parity, ticket), Q-4 real-store test with fake entries (proposed: yes, guarded)
- 2026-12-06 Stage 1: pass — plan approved by Danh (approval hook, 2026-12-06T03:28:06Z); Q-1..Q-4 as proposed
- 2026-12-06 Stage 2: pass
- 2026-12-06 review: ran security (Risk: high) and code (Public Surface, Risk: high); unattended A2 run took the recommendation, not asked
- 2026-12-06 Stage 3: fail — review r1: security S-001 (NUL value reaches set_var panic), code CR-1 (concurrent Cred calls lose entries), CR-5 doc wording
- 2026-12-06 Stage 2: pass
- 2026-12-06 Stage 3: pass — re-verify after the round-2 low fix (CR2-5, test doc comment)
- 2026-12-06 Stage 2: pass
- 2026-12-06 Stage 3: pass

## Deviations
- 2026-12-06 Base What: the branch merged origin/main (b9f697f) after Define, so Base f0aae22 is no longer the merge base. Why: coordinator kept PR #46 current with main (no rebase). Effect: diffs against Base include main's commits since f0aae22; review uses git diff origin/main...HEAD. Coordinator asks Danh.
- 2026-12-06 Base What: Base moved from f0aae22 to b9f697f (origin/main, the merge base after merging main). Why: with the old Base, verify's drift check and the review diff counted main's own commits (A2-6, A2-7, settings and usage goldens) as this change's files. Effect: Base now names only this change's diff; the red step ran before the move against the same code. Coordinator asks Danh.
- 2026-12-06 test-change crates/mt-platform/tests/keys_env.rs What: cargo fmt rewrapped lines. Why: lint runs cargo fmt --check. No assertion changed.
- 2026-12-06 test-change crates/mt-platform/tests/keystore_windows.rs What: the four Windows tests take turns through a static mutex (held until the cleanup guard has run); cargo fmt rewrapped lines. Why: run in parallel, about 1 run in 50 lost an entry another test had just written (CredReadW: Element not found, 0x80070490); 120 sequential runs and 80 serialized runs passed. Credential Manager can lose a write made while another thread writes or deletes. No assertion changed.
- 2026-12-06 crates/mt-platform/tests/keystore_review.rs What: new test file for review round 1 (S-001: load_into_env refuses a stored value with NUL; CR-1: WinKeyStore keeps every entry written from 8 threads), with the fixes in crates/mt-platform/src/keys.rs and src/win/keys.rs (a process-wide lock around every Cred call). Why: review r1 highs. Effect: a NUL value is an error naming the key; concurrent writes in one process no longer lose entries. The thread test saw it fail 1 run in 3 before the lock.

## Open questions
- Plan approval by the product lead (high-risk M, secrets); answers to Q-1..Q-4 in the change file

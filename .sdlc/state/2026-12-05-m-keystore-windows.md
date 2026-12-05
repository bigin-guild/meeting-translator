# 2026-12-05-m-keystore-windows
Status: active
Process: 3
Change: docs/sdlc/changes/2026-12-05-m-keystore-windows.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 8 files)
Risk: high   (secrets: API keys in Windows Credential Manager (areas.sensitive))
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

## Gate log
- 2026-12-05 Define: waiting for approval (high-risk M, sensitive: secrets). Unattended A2 run (dot-a2.md D5): parked at go-ahead, not asked. Open: Q-1 keyring vs direct API (proposed: direct API via windows), Q-2 storage change (proposed: none), Q-3 read-failure semantics (proposed: Python parity, ticket), Q-4 real-store test with fake entries (proposed: yes, guarded)

## Deviations
-

## Open questions
- Plan approval by the product lead (high-risk M, secrets); answers to Q-1..Q-4 in the change file

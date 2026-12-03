# 2026-12-03-m-rust-workspace
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-03-m-rust-workspace.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 17 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && cargo test --workspace`
Started: 2026-12-03
Base: bbd6c6f
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: bbd6c6f tree c638a48af422ba81c5687ed4ff8b62f4575b3d08
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline

## Handoff
- Layout from meeting-translator-spec architecture/kien-truc-dich.md (T3): Cargo.toml, crates/, apps/ at the repo root; Python files stay in place
- cargo is on PATH (rustup 1.100.1, MSVC toolchain); MSVC build tools from VS 2022 Community

## Tasks
1. **Workspace manifest and gitignore** — AC-001 AC-002 AC-003 AC-004 AC-005 AC-007
   - Files: `Cargo.toml`, `Cargo.lock`, `.gitignore`
2. **Library crates with smoke tests** — AC-001 AC-002 AC-003 AC-004
   - Files: `crates/mt-core/Cargo.toml`, `crates/mt-core/src/lib.rs`, `crates/mt-core/tests/smoke.rs`, `crates/mt-dsp/Cargo.toml`, `crates/mt-dsp/src/lib.rs`, `crates/mt-dsp/tests/smoke.rs`, `crates/mt-engine/Cargo.toml`, `crates/mt-engine/src/lib.rs`, `crates/mt-engine/tests/smoke.rs`, `crates/mt-platform/Cargo.toml`, `crates/mt-platform/src/lib.rs`, `crates/mt-platform/tests/smoke.rs`
3. **CLI placeholder** — AC-005
   - Files: `apps/cli/Cargo.toml`, `apps/cli/src/main.rs`, `apps/cli/tests/smoke.rs`
4. **Verify commands and docs that restate them** — AC-006
   - Files: `.sdlc/config.json`, `.claude/rules/tests-tools.md`, `README.md`

## Public Surface
- command `mt-cli` — AC-005
- config `commands.lint commands.test` — AC-006

## Test lock
- `apps/cli/tests/smoke.rs` sha256:1668ca465bcb2fd2b8ca91ac26f9e9e671ab992adaf171ea729e2f929277f95f
- `crates/mt-core/tests/smoke.rs` sha256:fe6bb28f279777ab2050fd6ef273d4d34fe9429111f748aac47725866a1cb51e
- `crates/mt-dsp/tests/smoke.rs` sha256:14f71446703a65482b69d7a6b8cb20138998dffefc62e02e70ae7bf878b72a68
- `crates/mt-engine/tests/smoke.rs` sha256:3ef7d55f48bfaae8ac3e7a0cceed476368fe479db818ad6de282a3ae62f8479e
- `crates/mt-platform/tests/smoke.rs` sha256:32df19597949569672b8d62bca1d73395ee4b146bbce9aff089c840d9d7526d9

## Gate log
- 2026-12-03 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-03 Stage 2: pass
- 2026-12-03 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-03 Stage 3: fail — review r1: F1, F3 bugs to fix; F5 docs fixed in passing; F2, F4 tickets
- 2026-12-03 Stage 2: pass
- 2026-12-03 Stage 3: pass

## Deviations
- 2026-12-03 apps/cli/tests/args.rs, apps/cli/src/main.rs What: mt-cli exits 2 with the message on stderr when given any argument. Why: review r1 F3, success for an unrun command misleads scripts. Effect: new test file; AC-005 (no args, exit 0) unchanged.
- 2026-12-03 rust-toolchain.toml, README.md What: pin Rust 1.100.1 with clippy and rustfmt, README setup note. Why: review r1 F1, an unpinned clippy can fail -D warnings with no code change. Effect: one new file.
- 2026-12-03 knowledge/conventions/testing.md What: one line on the Rust tests and lint. Why: review r1 F5, docs restating the verify command. Effect: docs only.

## Open questions
-

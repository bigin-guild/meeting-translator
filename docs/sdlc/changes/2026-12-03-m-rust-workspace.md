# Empty Rust workspace beside the Python app

## Why

**Request (verbatim):** Add an empty Rust workspace beside the Python files (no behaviour change): root Cargo.toml workspace with crates/mt-core, crates/mt-dsp, crates/mt-engine, crates/mt-platform and apps/cli, each a minimal compiling crate with one smoke test; extend the project's test/lint commands with cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test --workspace; .gitignore target/. Per meeting-translator-spec architecture/kien-truc-dich.md (T3 layout, chốt 2026-12-03) and handoff/sdlc-setup.md change 2. Python files untouched. Rust 1.100.1 installed. No CI workflow exists in the repo; adding CI is out of scope unless asked.

This is the first build change after the decision [Rust replaces the whole core](../../../knowledge/decisions/2026-12-rust-core-rewrite.md). It gives the port changes that follow (parity suite, `mt/text.py` into `mt-core`, …) a workspace to land in, with verify already running `fmt`, `clippy` and the Rust tests. The layout is T3 in the spec repo (`architecture/kien-truc-dich.md`, "Bố cục repo code").

**The user's words:** T2 and T3 confirmed by the product lead on 2026-12-03 ("Chốt cả T2 và T3").

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Edition 2024, shared `[workspace.package]` (version 0.0.0, MIT, `publish = false`), resolver 3 | Per-crate settings | One place to change; nothing is published |
| `Cargo.lock` committed | Ignored lockfile | The workspace builds an app and a CLI, not a library for others |
| `fmt` and `clippy` go into the `lint` command, `cargo test --workspace` into `test` | All in `test` | Matches how the Python side splits pyflakes and tests |
| `mt-cli` prints one line saying the Rust core is not ported yet and pointing at `python main.py`, exit 0 | An empty `main` | Gives the smoke test something observable and tells a user who runs it what to use instead |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** `cargo test -p mt-core` builds the `mt-core` workspace member and passes its smoke test.
- **AC-002** `cargo test -p mt-dsp` builds the `mt-dsp` workspace member and passes its smoke test.
- **AC-003** `cargo test -p mt-engine` builds the `mt-engine` workspace member and passes its smoke test.
- **AC-004** `cargo test -p mt-platform` builds the `mt-platform` workspace member and passes its smoke test.
- **AC-005** Running the `mt-cli` binary with no arguments exits 0 and prints that the Rust core is not ported yet, naming `python main.py`.
- **AC-006** The project's `lint` command runs `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings`, and its `test` command runs `cargo test --workspace`, after the Python commands.
- **AC-007** After a Rust build, `git status` shows nothing under `target/`.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-core/tests/smoke.rs › mt_core_is_a_workspace_member | `cargo test -p mt-core --test smoke` |
| AC-002 | crates/mt-dsp/tests/smoke.rs › mt_dsp_is_a_workspace_member | `cargo test -p mt-dsp --test smoke` |
| AC-003 | crates/mt-engine/tests/smoke.rs › mt_engine_is_a_workspace_member | `cargo test -p mt-engine --test smoke` |
| AC-004 | crates/mt-platform/tests/smoke.rs › mt_platform_is_a_workspace_member | `cargo test -p mt-platform --test smoke` |
| AC-005 | apps/cli/tests/smoke.rs › cli_without_args_points_to_python | `cargo test -p mt-cli --test smoke` |
| AC-006 | manual | verify.py runs the configured commands itself; checked by reading `.sdlc/config.json` and verify's output |
| AC-007 | manual | checked with `git status --short` after `cargo test --workspace` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: no user-visible behaviour changed; README Tests and Project layout mention the Rust workspace
- [x] Screenshots of every window a UI change touches — n/a: no window changed
- [x] build.bat still builds when dependencies, imports or assets change — verify.py ran `./build.bat` and passed (2026-12-03, tree 74e6d0e)
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- No Python file (`app.py`, `main.py`, `mt/`, `tests/`, `tools/`) changes; the Python app and its tests behave as before.
- `build.bat` and the PyInstaller spec are untouched; the shipped app does not include anything from the Rust workspace.

## Out of scope

- CI workflow (the repo has none; not asked).
- Any ported code, dependencies, the parity suite and the Tauri app (`apps/desktop`): later changes.

## Review

- **Recommended and chosen:** code, because `## Public Surface` isn't `- none` (command `mt-cli`, config `commands.lint`/`commands.test`); chosen by the trigger list (low risk, not asked)
- **Verdicts:** built-in `code-review high` → `.sdlc/.work/findings/2026-12-03-m-rust-workspace/code-reviewer-r1.md` → FAIL — F1, F3; round 2 closing check → `code-reviewer-r2.md` → PASS
- **Fixed:** F1 (medium, bug) the Rust toolchain was unpinned, so a clippy update could fail `-D warnings` with no code change: `rust-toolchain.toml` pins 1.100.1 with clippy and rustfmt, and the README says what verify needs. F3 (medium, bug) `mt-cli` exited 0 for any arguments: now it exits 2 with the message on stderr, proved by `apps/cli/tests/args.rs` › `cli_with_args_fails_instead_of_pretending_to_run` (seen failing first). F5 (low) `knowledge/conventions/testing.md` now names the Rust test and lint steps.
- **Tickets:** F2 (low) the library smoke tests only prove the crates build and link (the `CARGO_PKG_NAME` assert is a tautology); they are replaced by real tests as each module is ported. F4 (low) add `Cargo.toml`, `crates/*/Cargo.toml` and `Cargo.lock` to `areas.ci` and Rust to `project.stack` in `.sdlc/config.json`, and Rust to the constitution's platform constraints: config and constitution are the product lead's call.
- **Drift and manual checks:** three deviations from review r1 (`apps/cli/tests/args.rs` and `main.rs`; `rust-toolchain.toml` and README; `knowledge/conventions/testing.md`). AC-006 checked by reading `.sdlc/config.json` and verify.py's output, which ran fmt, clippy and `cargo test --workspace` (accepted by the product lead as a trust-anchor change). AC-007 checked with `git status --short` after `cargo test --workspace`: nothing under `target/`.
- **Lessons filed:** [gh targets the upstream repo](../../../knowledge/gotchas/gh-defaults-to-upstream.md)

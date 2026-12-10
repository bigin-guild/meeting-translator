# 2026-12-10-m-notes-summary
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-10-m-notes-summary.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 20 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && node --test "ui/tests/*.test.mjs" && npm --prefix ui run build && cargo test --workspace`
Started: 2026-12-10
Base: 8375d14
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 8375d14 tree aea7a1b5a56706dcd42780c9592d0a7a4de534db
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Lines' read path to reuse: apps/desktop/src-tauri/src/lines.rs replay/prefetch/translation (U6)
- Python: git show python-baseline-2026-12-03:app.py _load_notes/_save_notes ~2441, summarize_selected ~2725; mt/noteswin.py
- Fallback stream parsing: crates/mt-engine/src/llm/anthropic.rs:511 (fallback block sets the model)

## Tasks
1. **Note marker and blocking summary in the core** — AC-005 AC-006
   - Files: `crates/mt-core/src/text.rs`, `crates/mt-engine/src/summary.rs`
2. **Notes file store and summary** — AC-001 AC-002 AC-003 AC-004 AC-006 AC-007
   - Files: `apps/desktop/src-tauri/src/notes.rs`, `apps/desktop/src-tauri/tests/notes.rs`
3. **Note lines read into the meeting** — AC-005
   - Files: `apps/desktop/src-tauri/src/lines.rs`, `apps/desktop/src-tauri/tests/lines.rs`
4. **Window, commands, capability, tray** — AC-008
   - Files: `apps/desktop/src-tauri/src/commands.rs`, `apps/desktop/src-tauri/src/lib.rs`, `apps/desktop/src-tauri/src/tray.rs`, `apps/desktop/src-tauri/build.rs`, `apps/desktop/src-tauri/tauri.conf.json`, `apps/desktop/src-tauri/capabilities/notes.json`, `apps/desktop/src-tauri/capabilities/default.json`, `apps/desktop/src-tauri/tests/tray.rs`, `apps/desktop/src-tauri/tests/shell.rs`
5. **Notes window in the webview** — AC-009 AC-010 AC-011 AC-012
   - Files: `ui/src/engine/notes.ts`, `ui/src/engine/source.ts`, `ui/src/screens/Notes.tsx`, `ui/src/screens/Main.tsx`, `ui/src/App.tsx`, `ui/tests/notes.test.mjs`, `ui/README.md`

## Public Surface
- command `notes_open` — AC-008
- command `notes_view` — AC-001
- command `notes_edit` — AC-001
- command `notes_replay` — AC-005
- command `notes_prefetch` — AC-005
- command `notes_summarize` — AC-006
- command `notes_pin` — AC-008
- export `mt_engine::summary::summarize_now` — AC-006
- export `mt_core::text::note_text` — AC-005

## UI mapping
- Notes window (`ui/src/screens/Notes.tsx` `NotesWindow`, approved `notes-default-*`): header `h-14` with `text-heading` "Ghi chú", `text-meta` save label, `Button variant=outline` "Tóm tắt bằng AI" (icon `left-to-right-list-bullet`), ghost icon buttons copy (`copy-01`) and pin (`pin`, `aria-pressed`) as in `LiveTranscript.tsx`; card `rounded-card bg-card shadow-e1 max-w-2xl px-10 py-8`; `text-title` title, `text-meta` meta; sections `text-heading` with `Badge` "AI"; summary `ul list-disc text-body`; to-dos `Checkbox` + label + `Badge variant=secondary` owner; notes `Textarea` `min-h-24` (grows with the window).
- Read button on the line under the mouse or the caret (Tab reaches it): `Button variant=secondary size=icon-sm shadow-e1` icon `replay` (opaque over the text it sits on), absolutely placed at the right of the row, `aria-disabled` + `aria-describedby` when off (U6's pattern); status line under the textarea `text-meta`, `text-destructive` on error, `role=status`/`alert`.
- Summarizing: the outline button keeps its place, text "Đang tóm tắt…", `aria-disabled`; summary section text `text-body text-muted-foreground`; error `text-meta text-destructive role=alert`. No new component, token or icon.

## Test lock
- `apps/desktop/src-tauri/tests/lines.rs` sha256:808707d3f9436be5fe6b26779dce153d180a9ceac07f8f5e0bb23586defa3f2c
- `apps/desktop/src-tauri/tests/notes.rs` sha256:e87f8ce71e8c7cc6f8ea9408d9e619058ecedffe94bd9cdfd6c1b18848cf5018
- `ui/tests/notes.test.mjs` sha256:32c79dce698468586313d0695eb58ce49b1a06929ed33c5535ad3894a5f1be0d

## Gate log
- 2026-12-10 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-10 Stage 2: pass
- 2026-12-10 review: ran code, ui (Public Surface not none, >5 source files; diff touches ui/** and apps/desktop/**), not asked: low risk
- 2026-12-10 Stage 2: pass
- 2026-12-10 Stage 2: pass
- 2026-12-10 Stage 3: pass

## Deviations
- 2026-12-10 test-change apps/desktop/src-tauri/tests/notes.rs What: cargo fmt layout; clippy fixes (assert! for a bool, Settings built with field init). Why: lint fails on the test as written; no assertion changed.
- 2026-12-10 test-change apps/desktop/src-tauri/tests/lines.rs What: cargo fmt layout of the U7 note-line tests. Why: cargo fmt --check is part of lint; no assertion changed.
- 2026-12-10 webview exports not named in Public Surface What: ui/src/engine/notes.ts exports NOTE_BASE, HOVER_MS, SAVE_MS, isNote, SaveState, saveLabel, Todo, Section, SummaryView, parseSummary, metaOf, ReadState, NoteRead, Reads, noReads, readAsked, readSent, readRefused, readEvent, readStatus, lineTexts, LineBox, lineAt, copyText; ui/src/engine/source.ts exports NotesSummary, EngineNotes, useEngineNotes; ui/src/screens/Notes.tsx exports NOTES_TITLE, NotesWindowProps, NotesWindow, NotesScreen; ui/src/screens/Main.tsx MainWindow gains the onNotes prop. Why: the window's pure state module is tested by node --test (AC-009..011), as U6's lines.ts; the hook and the window component are what App.tsx mounts. Effect: frontend-internal modules only; no Tauri command or Rust API beyond Public Surface.
- 2026-12-10 test-change apps/desktop/src-tauri/tests/notes.rs What: review r1 fixes: Notes::edit takes the window's key number (every call site numbered); the reopened-app check now asserts the file is not rewritten (mtime) instead of no event, since every flush now tells how it went (CR-2); new tests keys_arriving_out_of_order_keep_the_newest_text (CR-1), typing_back_to_the_saved_text_still_says_saved (CR-2), an_unknown_provider_is_claude_with_its_own_model (CR-6). Why: review round 1 findings. Effect: AC-001/AC-006/AC-007 cover the fixed behaviour; no assertion weakened.
- 2026-12-10 test-change ui/tests/notes.test.mjs What: review r1: the save label after a file set aside (CR-5), copy without meta (CR-9), caretLine (UI-1), ticksFor (CR-3/UI-2). Why: review round 1 findings. Effect: AC-011 covers them; new exports caretLine, Ticks, ticksFor in ui/src/engine/notes.ts (frontend-internal).
- 2026-12-10 test-change apps/desktop/src-tauri/tests/notes.rs and ui/tests/notes.test.mjs What: review r2: a_reloaded_window_counts_on_from_the_last_key (CR2-1), NotesView gains key in the failed-write check; saveFailed test (CR2-2/R2-5). Why: review round 2 findings, round 3 granted by Danh at Review cap. Effect: AC-001 and AC-011 cover them; new export saveFailed in ui/src/engine/notes.ts, NotesView.key in the notes_view answer.

## Open questions
-

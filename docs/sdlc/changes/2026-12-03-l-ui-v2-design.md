# UI v2 design: tokens and key screens on Tauri + React + shadcn/ui

<!-- The change's record for people: why it exists, what must be true, and what was checked after the build. Kept for
     good and committed with the code. Define writes everything above `## Review`; Review writes that. -->

## Why

**Request (verbatim):** Design change: UI v2 for meeting-translator on Tauri + React + shadcn/ui. Research reference screens on Mobbin (live translation/caption apps, meeting overlays, settings, tray/compact bar, transcript and notes windows) and blocks/themes/components in Shadcn Studio Pro; propose a complete design set (tokens light+dark, components, key screens), approve tokens on a Token Playground built from real shadcn components, then approve screenshots of the key screens. Acceptance = approved playground + approved key-screen screenshots. No product code beyond the design scaffold. Direction recorded in docs/sdlc/design-system.md.

The product lead judged the current Tkinter UI "rất tệ" (very bad) and decided at setup that the UI moves to Tauri + React + shadcn/ui, with the Python engine kept as a sidecar ([design-system.md › Direction](../design-system.md)). Before any window is rebuilt, the look has to be settled once: one token set (light and dark) approved on real shadcn components, and approved screenshots of every key screen, so the later build changes copy a decided design instead of inventing one each time. It serves the meeting participants in the PRD ([prd.md › Users and audience](../prd.md)): people following and speaking in a meeting in another language, who glance at captions while the meeting app has focus.

**The user's words:**
- "Matching với Shadcn Studio Pro và Mobbin của mình để đề xuất ra 1 bộ hoàn chỉnh. UI hiện tại tkinter gì gì đó rất tệ."
- Platform: Tauri + React (chosen over pywebview, Electron, or restyling Tkinter).
- Order: finish sdlc setup first, then this design change.
- Design mode: impeccable was chosen but isn't installed, so builtin applies for now.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| The design scaffold is the start of the future Tauri frontend: `ui/` (Vite + React + TypeScript + Tailwind CSS v4 + shadcn/ui), with no Tauri shell and no engine wiring yet | A throwaway `design/` folder; Figma-only mockups | A throwaway would be rebuilt in the first build change; Figma doesn't render real shadcn components, which the token rule requires (approve on real components). Tauri itself (`src-tauri/`) comes in the first build change. |
| Approaches considered: (A) `ui/` as above **[chosen]**; (B) a separate `design/` playground discarded after approval; (C) Figma frames from Shadcn Studio blocks | B, C | A keeps every approved component and token as code the build changes reuse; B costs a rebuild; C can't show real component states in light and dark. |
| Mockups use fake data, typed, from one `ui/src/mock/` module; screens are routes in the Vite app | Mock data inline in each screen; wiring the Python engine now | No product behaviour in this change; one mock module becomes the IPC contract's first draft later. |
| References: Mobbin screens and flows saved to a Mobbin collection "meeting-translator UI v2" in the user's account, and Shadcn Studio Pro blocks and one theme as the token starting point **[recommended]** | Hand-picked screenshots outside Mobbin | The user named both tools; a collection keeps the references reviewable. |
| Key screens (7): first run (API key + cable check), main window (Listen and Speak), settings (Devices, Voices, Captions, AI, Hotkeys, Profiles tabs), captions overlay (3 layouts), live transcript window, Notes window, compact bar **[recommended]** | Usage window, minutes viewer, tray menu, installer pages | These seven are what users see in every meeting; the tray menu is native OS UI; usage and minutes are rare and can follow the approved system. |
| Each screen shows its states: main idle / running / error (no audio, key rejected); first run empty / key invalid / ready; transcript empty / live line / replaying; overlay 3 layouts + position-edit mode | Happy path only | ui-work.md: the spec names each screen's states. |
| Themes: main, settings, first run, transcript and Notes in light and dark; captions overlay and compact bar dark only, as today **[recommended]** | Light overlay | The overlay sits on top of any meeting video; a dark translucent panel is the readable default and matches today's behaviour. |
| UI copy in the mockups is Vietnamese (the product lead's language), proper nouns and API names in English **[recommended]** | English copy; mixed per window | The design-system rule forbids mixing languages within a window; full i18n is out of scope. |
| Screenshots: playground at 1440 and 768 px wide; app windows at 1280×800 and 960×640; overlay and compact bar over a sample meeting frame; light and dark as above. Mobile width (390) is dropped | The skill's default 1440/768/390 | It's a Windows desktop app; window sizes match how it's used. |
| Tokens: shadcn semantic set (`--background` … `--sidebar*`, `--chart-1…5`) in `:root` and `.dark`, primary in 5 shades as primitives, radius by role (`--radius-card/-tile/-popover/-item`), fonts by role; overlay-specific tokens added for caption text tiers (newest, partial, older, source) and 6 speaker colours | Reusing today's Tkinter constants as is | The token rule: three layers, every shadcn pair, dark checked pair by pair; the overlay's caption tiers and speaker colours are product-specific needs carried over from `mt/overlay.py`. |
| Tooling added to `ui/` only: Vite, React, TypeScript, Tailwind CSS v4, shadcn/ui (and its Radix, clsx, tailwind-merge, class-variance-authority, lucide-react), and Playwright as a dev dependency for screenshots | Installing anything into the Python app's requirements | Constitution V: each dependency stated with its reason; none touches the shipped Python app. |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given the research is done, when `knowledge/design/research.md` is read, then each of the 7 key screens lists at least 2 Mobbin references (links), and the chosen Shadcn Studio Pro theme and blocks are named.
- **AC-002** Given `ui/` is scaffolded, when the shadcn readiness check runs (`check-ui-packages.mjs --ui shadcn`), then it reports `ready: true`.
- **AC-003** Given the token file `ui/src/styles/globals.css`, when it is parsed, then every shadcn semantic token is defined in both `:root` and `.dark`, and the overlay tokens are defined in `:root` and apply in both themes (the overlay is always dark).
- **AC-004** Given the token file, when contrast is computed, then every text pair (foreground on its background) is at least 4.5:1 and `--ring` on `--background` at least 3:1, in light and dark.
- **AC-005** Given `ui/`, when it is built (`npm --prefix ui run build`), then the build succeeds with the Token Playground and every key screen included as routes.
- **AC-006** Given the Token Playground screenshots (1440 and 768, light and dark), when the product lead reviews them, then the token set is approved and recorded in `knowledge/design/tokens/TOKENS-NOTES.md` (version, date, approver, source hash).
- **AC-007** Given the key screens, when the capture script runs, then a screenshot exists for every screen × state × theme listed in Decisions, in `.sdlc/state/2026-12-03-l-ui-v2-design/ui/`.
- **AC-008** Given those screenshots, when the product lead reviews them, then every key screen is approved (or changed and re-captured until approved), recorded in `## Review`.
- **AC-009** Given approval, when `docs/sdlc/design-system.md` and `knowledge/index.md` are read, then design-system.md points at the approved token file, `ui/src/components/ui`, the research doc and TOKENS-NOTES, and the index links the research doc and TOKENS-NOTES.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | ui/tests/design.test.mjs › research lists references for every key screen | `node --test --test-name-pattern="research" ui/tests/design.test.mjs` |
| AC-002 | ui/tests/design.test.mjs › shadcn is installed and ready | `node --test --test-name-pattern="shadcn ready" ui/tests/design.test.mjs` |
| AC-003 | ui/tests/design.test.mjs › tokens defined in light and dark | `node --test --test-name-pattern="tokens defined" ui/tests/design.test.mjs` |
| AC-004 | ui/tests/design.test.mjs › token pairs pass contrast | `node --test --test-name-pattern="contrast" ui/tests/design.test.mjs` |
| AC-005 | ui/tests/design.test.mjs › ui builds with playground and screens | `node --test --test-name-pattern="builds" ui/tests/design.test.mjs` |
| AC-006 | manual | The product lead's approval of the playground screenshots; no test can approve a look. |
| AC-007 | ui/tests/design.test.mjs › screenshots exist for every screen state | `node --test --test-name-pattern="screenshots" ui/tests/design.test.mjs` |
| AC-008 | manual | The product lead's approval of the key-screen screenshots. |
| AC-009 | ui/tests/design.test.mjs › design system points at approved tokens | `node --test --test-name-pattern="design system" ui/tests/design.test.mjs` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: no user-visible behaviour changes (the Tkinter app is untouched); `ui/README.md` documents the design scaffold
- [x] Screenshots of every window a UI change touches — 78 captures in `.sdlc/state/2026-12-03-l-ui-v2-design/ui/` (AC-007), re-approved by the product lead after review
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no Python dependency, import or asset changed (outside `ui/`, `git diff 0168d67` touches only `docs/` and `knowledge/`); `ui/` builds with `npm run build` (AC-005)
- [x] User guide notes any new meeting data sent to a third party — n/a: the mockups use invented data and call no service

## Must never break

- The Python app (`app.py`, `main.py`, `mt/`, `tests/`, `build.bat`, `requirements*.txt`) is unchanged: verify's lint, build and test results stay at the baseline.
- `ui/node_modules/` and build output are never committed.
- No real meeting content, API key or personal data appears in mock data or screenshots.

## Failure modes

- Untrusted input, persisted data, concurrency and deploy don't apply: no product behaviour ships. The one risk is real data leaking into mockups or screenshots → must-never-break line 3.
- Tooling drift (a shadcn or Tailwind version change between design and build) → the token file and `components.json` are committed and versions pinned by `ui/package-lock.json`.

## Out of scope

- The Tauri shell, the Python sidecar and IPC, and any working behaviour (separate build changes after approval).
- Usage window, minutes viewer, tray menu, installer pages.
- Internationalisation; English copy.
- Changing the Tkinter UI.
- impeccable (not installed; `/sdlc:setup design` switches the mode later).

## Review

Two rounds (config `review_rounds`). Reports: `.sdlc/.work/findings/2026-12-03-l-ui-v2-design/` (code-r1, ui-r1, code-r2, ui-r2). Security review not run: risk low, no sensitive area touched.

**Round 1: FAIL.** Code review: H1 unrequested dependencies (sonner, next-themes, oxlint) and an unused toast component; H2 a real first name in the playground's mock table and "Danh Method" strings, in a public repo; H3 AC-001 names shadcn's radix-nova style, not a Studio Pro theme, with no deviation; M1 (bug) the playground's baseline was a stale manifest snapshot injected with `!important`; L1 (bug) Settings links dropped `theme`; L2 (bug) capture.mjs orphaned the preview server when Edge failed to launch. UI review: H1 sparkles used to mean "AI"; H2 hand-built toggle and badges where components exist; H3 radius roles defined but unused.

**Fixes.** Dependencies, toast component, oxlint config and dead scaffold files (manifest, playground `index.html`/`main.tsx`, HeroUI preview) removed; the name replaced by a role and the playground re-captured; a deviation records radix-nova as the token base (product lead to acknowledge at merge); the playground reads its baseline from `globals.css` and injects only edited tokens; Settings links keep the query; the browser launches inside `try`. Action icons replace sparkles; `Toggle variant="pill"` and `Badge` (plus `variant="success"`) replace hand-built markup; radius roles wired into components and screens. Also fixed: `.dark` redeclares the semantic `var()` aliases (M2), AC-003 wording (accepted by the product lead), Vietnamese playground errors (M6), clipboard failure reported (L8), icons.mjs refuses non-path shapes (L5), README, narrated comments, a hard-coded speaker name, the caption preview's role.

**Round 2: PASS** (code and UI). Fixed after it: R2-M1 (bug) a light-mode token edit showed in the dark preview (every edited key is now restated in `.dark`); R2-L1 radius roles registered with tailwind-merge. All 78 screenshots re-captured; the product lead re-approved them (AC-008).

**Verify.** Fails only on `.sdlc/baseline.md` items in the untouched Python app: pyflakes unused `store` in `mt/approute.py` (count 1, unchanged) and `test_overlay_sentences`. The 7 design tests pass.

**Tickets (not fixed here).**
- ui tests are outside the project's `test` command, so nothing re-runs them after this ships (code M5).
- AC-004's test covers only some contrast pairs: status, subtle and `muted-foreground` on card/popover/accent are unchecked (code M4).
- Overlay chip and edit-label colours depend on `.dark` (about 2.6:1 without it): add caption chip tokens before the overlay is built (UI M1).
- Icon-only buttons need `Tooltip`, not `title` (UI M3); keyboard move/resize for the compact bar and caption panel (UI M4).
- States the screens need: paused, checking a key, cable not found, Notes empty and summarising (UI M6).
- Reduced-motion guard for dialog, menu, select and tooltip animations (UI M9, unconfirmed); segmented-control variant in toggle-group (UI M2).
- Glossary for "key"/"cable" in Vietnamese copy (UI L1); `components.json` still names lucide (code L3, noted in `ui/README.md`); overlay partial-text split depends on a literal (code L6); capture.mjs duplicates the test MATRIX (code L7).
- Remaining old radius steps in card header/footer, tabs trigger, tooltip and alert; pill toggle padding; playground doesn't show the new variants (UI round-2 lows).

# 2026-12-03-l-ui-v2-design
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-03-l-ui-v2-design.md   (this feature's record for people)
Track: L   (sized up because: several distinct parts (research, tokens + playground, 7 key screens) and an approach still unclear; footprint: 40 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py`
Started: 2026-12-03
Base: 97351c2
Owner: 
Tool: claude-code
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline, in this session; the build pauses at AC-006 for the token approval before the key screens

## Handoff
- Token Playground: node <danh-runbook>/skills/design-tokens/scripts/scaffold-playground.mjs --root ui --ui shadcn --css src/styles/globals.css --out-dir design-system/playground
- Screenshots: Playwright browsers already in ~/AppData/Local/ms-playwright (chromium-1248); the playwright package goes in ui devDependencies
- Today's overlay colours to carry over: mt/overlay.py BG/FG/FG_TAIL/FG_OLD/FG_SRC/EDGE/SPEAKER_COLORS; main window app.py:56-58
- Mobbin MCP tools: search_screens/search_flows/search_sections/create_collection/save_content; Shadcn Studio MCP: get-blocks-metadata/get-block-meta-content/install-theme/get-create-instructions
- Node v24.22.3, npm 11.19.1; no Python files may change

## Tasks
1. **Research on Mobbin and Shadcn Studio Pro** — AC-001
   - Files: `knowledge/design/research.md`
2. **Scaffold ui/ with Vite, React, TS, Tailwind v4, shadcn components, Playwright** — AC-002 AC-005
   - Files: `ui/package.json`, `ui/package-lock.json`, `ui/components.json`, `ui/vite.config.ts`, `ui/tsconfig.json`, `ui/tsconfig.app.json`, `ui/tsconfig.node.json`, `ui/index.html`, `ui/src/main.tsx`, `ui/src/App.tsx`, `ui/src/lib/utils.ts`, `ui/src/components/ui/`, `ui/.gitignore`, `.gitignore`
3. **Token set light and dark** — AC-003 AC-004
   - Files: `ui/src/styles/globals.css`
4. **Token Playground, capture, approval notes** — AC-006
   - Files: `ui/design-system/playground/`, `ui/scripts/capture.mjs`, `knowledge/design/tokens/TOKENS-NOTES.md`
5. **Key screens with mock data and captures** — AC-005 AC-007 AC-008
   - Files: `ui/src/mock/`, `ui/src/screens/`, `ui/src/routes.tsx`
6. **Tests** — AC-001 AC-002 AC-003 AC-004 AC-005 AC-007 AC-009
   - Files: `ui/tests/design.test.mjs`
7. **Docs** — AC-009
   - Files: `docs/sdlc/design-system.md`, `knowledge/index.md`, `knowledge/log.md`

## Public Surface
- dependency `vite, react, react-dom, typescript, tailwindcss, @tailwindcss/vite, shadcn/ui deps (radix-ui, clsx, tailwind-merge, class-variance-authority, lucide-react), playwright (dev) in ui/package.json only` — AC-002

## Test lock
- `ui/tests/design.test.mjs` sha256:ff23bb0594460d5fdc06a78d5d0192fe76b301726dab643986a0a2ab8cfa7d9b

## Gate log
- 2026-12-03 Stage 1: pass — plan approved by the product lead (L, asked: recommended decisions and new ui/ dependencies)
- 2026-12-03 AC-006: token set v1 (playground v8) approved by the product lead 2026-12-03 after 7 revision rounds; TOKENS-NOTES.md written
- 2026-12-03 AC-008: 7 key screens (70 screenshots) approved by the product lead 2026-12-03, first round
- 2026-12-03 verify: only baseline failures remain (pyflakes unused store in mt/approute.py, count 1, unchanged; test_overlay_sentences); no Python file changed in this change
- 2026-12-03 Stage 2: pass — Build done; verify fails only on .sdlc/baseline.md items
- 2026-12-03 Review r1: code review (sdlc:code-reviewer, opus) and UI review (sdlc:ui-reviewer, opus) dispatched; security review not fired (risk low, no sensitive area). self-chosen: L
- 2026-12-03 Stage 3: fail — Review r1 FAIL (code: H1-H3, M1, L1, L2; UI: H1-H3); fix round
- 2026-12-03 Stage 2: pass — Fix round 1 done; verify fails only on baseline items (pyflakes store in mt/approute.py, test step); 78 screenshots re-captured
- 2026-12-03 Stage 3: pass — Review r2 PASS (code and UI); fixing R2-M1 (bug) and R2-L1 before Ship
- 2026-12-03 AC-008 re-approved by the product lead on the screenshots re-captured after review fixes (2026-12-03)
- 2026-12-03 Stage 2: pass — Round-2 fixes done; verify fails only on baseline items
- 2026-12-03 Stage 3: pass — Review passed in 2 rounds; R2 bug fixed; verify fails only on baseline items
- 2026-12-03 Shipped: commit 4aa2da6, PR https://github.com/bigin-io/meeting-translator/pull/2

## Deviations
- 2026-12-03 brainstorming builder check What: the independent builder-check subagent was not run. Why: the product lead reviewed and approved the plan directly. Effect: none on scope.
- 2026-12-03 ui/tests/design.test.mjs What: AC-002 checks shadcn readiness with an equivalent in-repo check (components.json, deps, the 16 components) instead of calling the runbook's check-ui-packages.mjs. Why: that script lives outside the repo, so the test would not run elsewhere. Effect: the runbook script is still run once in Build as a cross-check.
- 2026-12-03 ui/src/components/ui What: added scroll-area, textarea, toggle, toggle-group, alert, progress, sonner beyond the 16 planned components, and edited all components for the borderless system and the type scale. Why: the screens and the product lead's no-border and typography directives needed them. Effect: components differ from shadcn's stock; restyle there, not per screen.
- 2026-12-03 ui/package.json What: clsx + tailwind-merge kept (the new shadcn's cn package removed); lucide-react removed for HugeIcons Pro; @fontsource-variable/geist, next-themes, sonner, oxlint added. Why: the locked test needs clsx and tailwind-merge; the product lead chose the licensed HugeIcons set. Effect: ui/ only, no Python dependency.
- 2026-12-03 ui/src/icons, ui/scripts/icons.mjs, ui/icons.json, ui/.gitignore What: HugeIcons Pro generated into src/icons/generated.ts from a git-ignored local copy of the full set (ui/icons/hugeicons). Why: the product lead asked to copy the whole set here, and the repository is public, so the licensed source is not committed. Effect: only the 47 listed icons ship.
- 2026-12-03 ui/src/playground (task 4) What: the playground lives in ui/src/playground (not ui/design-system/playground) as a route, and its scaffolded template was patched (oklch parsing, role shades, status badges, typography and icon sections). Why: one Vite app serves the playground and the screens. Effect: do not re-scaffold with --force.
- 2026-12-03 ui/scripts/capture.mjs What: captures with the installed Edge (channel msedge) instead of Playwright's Chromium. Why: chromium-1248 did not match Playwright 1.65 and Edge avoids a download. Effect: none on the screenshots.
- 2026-12-03 files beyond the plan's file list What: ui/.oxlintrc.json, ui/public/favicon.svg (Vite scaffold); ui/src/components/icon.tsx, ui/src/icons/generated.ts (HugeIcons); ui/src/components/ui/alert.tsx avatar.tsx badge.tsx button.tsx card.tsx checkbox.tsx dialog.tsx dropdown-menu.tsx input.tsx label.tsx progress.tsx scroll-area.tsx select.tsx separator.tsx slider.tsx sonner.tsx switch.tsx table.tsx tabs.tsx textarea.tsx toggle-group.tsx toggle.tsx tooltip.tsx, i.e. ui/src/components/ui/alert.tsx ui/src/components/ui/avatar.tsx ui/src/components/ui/badge.tsx ui/src/components/ui/button.tsx ui/src/components/ui/card.tsx ui/src/components/ui/checkbox.tsx ui/src/components/ui/dialog.tsx ui/src/components/ui/dropdown-menu.tsx ui/src/components/ui/input.tsx ui/src/components/ui/label.tsx ui/src/components/ui/progress.tsx ui/src/components/ui/scroll-area.tsx ui/src/components/ui/select.tsx ui/src/components/ui/separator.tsx ui/src/components/ui/slider.tsx ui/src/components/ui/sonner.tsx ui/src/components/ui/switch.tsx ui/src/components/ui/table.tsx ui/src/components/ui/tabs.tsx ui/src/components/ui/textarea.tsx ui/src/components/ui/toggle-group.tsx ui/src/components/ui/toggle.tsx ui/src/components/ui/tooltip.tsx; ui/src/mock/index.ts; ui/src/playground/TokenPlayground.tsx ui/src/playground/controls/ThemeControls.tsx ui/src/playground/index.html ui/src/playground/main.tsx ui/src/playground/manifest.json ui/src/playground/preview/ContrastGrid.tsx ui/src/playground/preview/HeroUIPreview.tsx ui/src/playground/preview/IconSet.tsx ui/src/playground/preview/ShadcnPreview.tsx ui/src/playground/preview/TypographyScale.tsx ui/src/playground/token-parameters.ts; ui/src/screens/CaptionsOverlay.tsx ui/src/screens/CompactBar.tsx ui/src/screens/FirstRun.tsx ui/src/screens/LiveTranscript.tsx ui/src/screens/Main.tsx ui/src/screens/Notes.tsx ui/src/screens/Settings.tsx ui/src/screens/shared.tsx. Why: the plan named folders; these are the files inside them, plus the scaffold and icon files. Effect: none beyond the deviations above.
- 2026-12-03 exports added What: App, ROUTES, Route; screens CaptionsOverlayScreen CompactBarScreen FirstRunScreen LiveTranscriptScreen MainScreen NotesScreen SettingsScreen; shared helpers Kbd LevelMeter MeetingFrame Row Segmented SelectField speakerBg speakerText; mock data and types AI_PROVIDERS HOTKEYS LANGUAGES LEVELS LINES LISTEN_SOURCES MICS NOTES OUTPUTS PARTIAL PROFILES SPEAKERS VOICES Line Speaker SpeakerId speakerName; icons ICONS IconName IconPaths IconProps; playground ContrastGrid HeroUIPreview IconSet ShadcnPreview ThemeControls ThemeMode TokenBundle TokenPlayground TypographyScale isHeroUIInstalled isShadcnInstalled parseBundle toMarkdown validateBundle. Why: module exports inside the design scaffold, not a public API. Effect: internal to ui/.
- 2026-12-03 dependencies named individually What: @playwright/test @tailwindcss/vite @types/node @types/react @types/react-dom @vitejs/plugin-react class-variance-authority radix-ui react-dom tailwindcss tw-animate-css typescript vite, the planned stack under its package names. Why: Public Surface listed them by group. Effect: ui/package.json only.
- 2026-12-03 What: no Shadcn Studio Pro theme was installed; shadcn's radix-nova style (neutral base) is the token starting point, re-coloured violet. Why: Studio's install-theme overwrites ui/src/styles/globals.css, the file this change owns; Studio Pro blocks are still the layout references per screen (research.md). Effect: AC-001's 'Theme:' line names radix-nova; the token base is shadcn's style, not a Studio theme. Product lead to acknowledge at merge.
- 2026-12-03 Review r1 fixes: removed sonner, next-themes, oxlint (+ .oxlintrc.json, lint script), ui/src/components/ui/sonner.tsx, playground manifest.json, index.html, main.tsx, HeroUIPreview.tsx; moved shadcn to devDependencies; added Badge variant success and Toggle variant pill; icons.json: sparkles out, plug-socket and left-to-right-list-bullet in. Why: unrequested dependencies and dead scaffold code (constitution V); variants replace per-screen class overrides. Effect: all 78 screenshots re-captured.
- 2026-12-03 What: baselineFromCss exported from ui/src/playground/token-parameters.ts (and the playground no longer reads a manifest.json snapshot). Why: code review M1, the playground baseline must come from globals.css itself so it never shows stale tokens. Effect: the playground starts from the current token file and injects only edited tokens.

## Open questions

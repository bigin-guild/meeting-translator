# Design system

<!-- Project-owned. Written at setup (design-system step) with the user's approval; change it only with the team's approval. Every UI change follows it: `.claude/rules/sdlc-ui.md` loads with UI files and `sdlc:ui-reviewer` checks diffs against it. Point at the source of truth; don't copy values that live in code.
     Design mode: builtin for now. The product lead chose impeccable (2026-12-03); it isn't installed yet, so `/sdlc:setup design` switches once it is. -->

## Direction (decided 2026-12-03)

The product lead judged the current Tkinter UI not good enough. The app moves to **Tauri + React + shadcn/ui over a Rust core**. Rust replaces the whole Python engine (Soniox streaming, audio capture and routing, session, AI helpers, tray); there is no Python sidecar. The Python app stays the shipping app and the parity reference until the Rust build matches its behaviour ([decision](../../knowledge/decisions/2026-12-rust-core-rewrite.md)).

The order of work:
1. **Design change** (`/sdlc:start`, a design change): research reference screens on Mobbin (live translation and caption apps, meeting overlays, settings) and blocks, themes and components in Shadcn Studio Pro. Pick the token set and approve it on a Token Playground built from real shadcn components in light and dark (skill `design-tokens`), then approve screenshots of the key screens. The change is accepted when those screenshots are approved.
2. **Build changes**: the Rust workspace and parity suite first; then the Tauri shell, running against a fake engine that replays a JSONL event log; then the screens, one change per surface, each citing the approved screenshots. The core is ported module by module alongside, and each screen moves from the fake engine to the Rust core as its part passes parity.

Until the Tauri UI replaces a window, the Tkinter window stays as it is (see "Current UI" below). Don't put new design effort into Tkinter beyond fixes.

## Source of truth (approved 2026-12-03, design change `2026-12-03-l-ui-v2-design`)
- Library: shadcn/ui (style radix-nova: Radix primitives, Tailwind CSS v4) in `ui/` (Vite + React + TypeScript), the future Tauri frontend.
- Tokens: `ui/src/styles/globals.css`, three layers (primitives, semantic, component) with a `.dark` block; the approved
  version, approver, hashes and the decisions behind it are in `knowledge/design/tokens/TOKENS-NOTES.md`. Violet
  primary; no borders (surface steps and `shadow-e1`..`e4`); fields are plain fills; type by role (`text-title`,
  `text-heading`, `text-body`, `text-label`, `text-meta`, `text-caption`, `text-caption-sm`), Geist only.
- Components: `ui/src/components/ui` (edited for the borderless system and the type scale; restyle there, not per screen).
- Icons: HugeIcons Pro through `ui/src/components/icon.tsx`, stroke at rest and solid when on; add a name to
  `ui/icons.json` and run `npm run icons` (the licensed source is a git-ignored local copy, `ui/icons/hugeicons`).
  Never emoji as icons.
- Themes: main, settings, first run, transcript and Notes in light and dark; captions overlay and compact bar dark only.
- References: `knowledge/design/research.md` (Mobbin collection and Shadcn Studio Pro blocks per key screen).
- Approved screens: the screenshots in `.sdlc/state/2026-12-03-l-ui-v2-design/ui/`, rendered from `ui/src/screens`
  with fake data from `ui/src/mock`. Build changes cite them.
- A new token or component variant goes through the Token Playground (`ui/src/playground`) and a new approval.

## Current UI (Tkinter, until replaced)
- Tkinter + ttk, theme `clam`, styled in the `ttk.Style` setup in `app.py`.
- Colours are module constants, and each module is the source of truth for its surface: `app.py` (`BG`, `CARD`, `BORDER`, `TEXT`, `MUTED`, `ACCENT`, `ACCENT_HOVER`), `mt/overlay.py` (`BG`, `FG`, `FG_TAIL`, `FG_OLD`, `FG_SRC`, `EDGE`, `SPEAKER_COLORS`), `mt/transcriptwin.py` / `mt/noteswin.py` (`WHO_FG`, `LIVE_FG`, `STATUS_FG`), `mt/usagewin.py`, `mt/toast.py`, `mt/tray.py` (`COLORS`).
- Font: Segoe UI 9/10/11, Semibold for titles and primary buttons.
- A fix in a Tkinter window reuses those constants and named ttk styles; no new literal colours or fonts.

## Rules that carry over to the new UI
- Floating windows (captions, live transcript) stay topmost and click-through until Ctrl is held, and never take focus from the meeting app.
- Speaker colours stay bright on the dark overlay and far apart from each other.
- Status colours keep their meaning: busy/speaking yellow, done green, error red; the tray shows the session state.
- Don't mix English and Vietnamese within one window.

## Changing the system
A new token, component or variant is proposed in the feature's design (Complexity Tracking) or in review, approved by the user, then added here and to the tokens or component files in the same change.

# Design system

<!-- Project-owned. Written at setup (design-system step) with the user's approval; change it only with the team's approval. Every UI change follows it: `.claude/rules/sdlc-ui.md` loads with UI files and `sdlc:ui-reviewer` checks diffs against it. Point at the source of truth; don't copy values that live in code.
     Design mode: builtin for now. The product lead chose impeccable (2026-12-03); it isn't installed yet, so `/sdlc:setup design` switches once it is. -->

## Direction (decided 2026-12-03)

The product lead judged the current Tkinter UI not good enough. The UI moves to **Tauri + React + shadcn/ui**, with the Python engine (Soniox, audio, session, AI helpers) kept and run as a sidecar process behind IPC.

The order of work:
1. **Design change** (`/sdlc:start`, a design change): research reference screens on Mobbin (live translation and caption apps, meeting overlays, settings) and blocks, themes and components in Shadcn Studio Pro. Pick the token set and approve it on a Token Playground built from real shadcn components in light and dark (skill `design-tokens`), then approve screenshots of the key screens. The change is accepted when those screenshots are approved.
2. **Build changes**: the Tauri shell and Python sidecar, then the screens, one change per surface. Each one cites the approved screenshots.

Until the Tauri UI replaces a window, the Tkinter window stays as it is (see "Current UI" below). Don't put new design effort into Tkinter beyond fixes.

## Source of truth (target)
- Library: shadcn/ui (Radix primitives, Tailwind CSS), sourced from Shadcn Studio Pro where it has a fitting block or theme.
- Tokens: decided in the design change: a shadcn `globals.css` / `@theme` set with a `dark` block, recorded in `knowledge/design/tokens/TOKENS-NOTES.md`.
- Components: the project's `components/ui` folder once the Tauri app exists.
- Icons: decided in the design change (shadcn's default is lucide-react); never emoji as icons.
- Fonts and themes: decided in the design change; light and dark are both expected, since the captions overlay is dark today.
- References: Mobbin screens and flows saved to a collection named in the design change.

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

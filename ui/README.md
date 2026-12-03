# Meeting Translator UI (design scaffold)

The future Tauri frontend: the approved UI v2 tokens, components and key screens on fake data. Nothing here talks to
the Python engine yet. The design rules are in `docs/sdlc/design-system.md`.

- `npm run dev`, then open `?screen=<id>&state=<state>&theme=light|dark` (the index page lists every screen and
  state). `?screen=playground` is the Token Playground.
- `node scripts/capture.mjs [playground|screens|all]` builds, serves `dist` and writes the screenshots to the design
  change's evidence folder (needs Microsoft Edge).
- `npm run icons` regenerates `src/icons/generated.ts` from the names in `icons.json`. The licensed HugeIcons Pro
  source is a git-ignored local copy in `icons/hugeicons`; set `HUGEICONS_SOURCE` to read another folder.
- `node --test tests/design.test.mjs` checks the tokens, contrast pairs and screenshot set.

A component added with `npx shadcn add` arrives with lucide imports (`components.json` keeps shadcn's default): swap
them for `@/components/icon` before using it.

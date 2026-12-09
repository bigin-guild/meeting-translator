# Meeting Translator UI

The frontend of the Tauri desktop app (`apps/desktop`): the approved UI v2 tokens, components and screens. Opened
without `?screen=` inside the app, the main window reads the Rust core's events through `src/engine/` (the real engine,
or the replay of a JSONL log); the other screens still show the fake data of `src/mock` until their own change wires
them. The design rules are in `docs/sdlc/design-system.md`.

## Design routes

- `npm run dev`, then open `?screen=<id>&state=<state>&theme=light|dark` (the index page lists every screen and
  state). `?screen=playground` is the Token Playground. These routes always read `src/mock`, in the app too.
- `node scripts/capture.mjs [playground|screens|all]` builds, serves `dist` and writes the screenshots to the design
  change's evidence folder (needs Microsoft Edge).
- `npm run icons` regenerates `src/icons/generated.ts` from the names in `icons.json`. The licensed HugeIcons Pro
  source is a git-ignored local copy in `icons/hugeicons`; set `HUGEICONS_SOURCE` to read another folder.

A component added with `npx shadcn add` arrives with lucide imports (`components.json` keeps shadcn's default): swap
them for `@/components/icon` before using it.

## The desktop app

Run from the repo root. Never bundles, installs or signs anything.

```powershell
npm --prefix ui ci                                           # once
npm --prefix ui run build                                    # ui/dist, embedded by the next command
cargo run -p mt-desktop --features custom-protocol -- --engine replay
cargo run -p mt-desktop -- --engine replay                   # or: the Vite dev server (npm --prefix ui run dev) instead of ui/dist
```

| Flag | Variable | Meaning |
|---|---|---|
| `--engine real\|replay` | `MT_ENGINE` | `real` (default): the Rust engine; its session commands come with the main window's change. `replay`: plays logs, opens no audio device and calls no network |
| `--replay <file>` | `MT_REPLAY` | the listen direction's log (default: the invented demo meeting, `apps/desktop/replay/demo-listen.jsonl`) |
| `--replay-speak <file>` | `MT_REPLAY_SPEAK` | the speak direction's log (default `demo-speak.jsonl`) |
| `--speed <x>` | `MT_REPLAY_SPEED` | replay speed factor, a positive number (default 1) |
| `--log-dir <folder>` | `MT_LOG_DIR` | write a JSONL log per direction, `listen-<unix seconds>.jsonl` and `speak-…`, in `mt-cli --log`'s format (`tools/m1_latency.py` reads them) |

A flag wins over its variable. In replay, **Bắt đầu** plays the logs from their start and **Dừng** stops them.

The webview receives every core event on the Tauri event `mt-event` as `{dir, kind, track, text}`, `kind` and `text`
being the event's name and payload of `docs/parity/events.md` unchanged (`audio` is never sent); `src/engine/events.ts`
holds their types. Replay status changes arrive on `mt-engine`.

## Tests

- `node --test "ui/tests/*.test.mjs"` (from the repo root): the tokens, contrast pairs and screenshot set
  (`design.test.mjs`), and the bridge contract and the engine's main view (`engine.test.mjs`).
- `npm --prefix ui run typecheck`: TypeScript.

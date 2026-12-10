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
| `--engine real\|replay` | `MT_ENGINE` | `real` (default): the Rust engine on Windows (WASAPI, the Volume Mixer, the apps' devices), the keys from `.env` then Windows Credential Manager (below). `replay`: plays logs, opens no audio device, changes no setting and calls no network |
| `--replay <file>` | `MT_REPLAY` | the listen direction's log (default: the invented demo meeting, `apps/desktop/replay/demo-listen.jsonl`) |
| `--replay-speak <file>` | `MT_REPLAY_SPEAK` | the speak direction's log (default `demo-speak.jsonl`) |
| `--speed <x>` | `MT_REPLAY_SPEED` | replay speed factor, a positive number (default 1) |
| `--log-dir <folder>` | `MT_LOG_DIR` | write a JSONL log per direction, `listen-<unix seconds>.jsonl` and `speak-…`, in `mt-cli --log`'s format (`tools/m1_latency.py` reads them) |
| `--first-run` (no value) | `MT_FIRST_RUN` (`1`) | replay only: open the first run with no saved key (a key starting `not-a-real-key` is refused, any other accepted) |

A flag wins over its variable.

The main window drives one session (`src-tauri/src/live.rs`) through the commands `session_status`, `session_config`,
`session_devices`, `session_start`, `session_stop`, `session_pause`, `session_dismiss` and `session_set` (a card's
choice: `{dir, key, value}`); its status arrives on `mt-live`. **Bắt đầu** runs the directions switched on with the
choices on the cards, which start from `settings.json` and are not saved back; a language changed while running
switches without a restart, a source or mode restarts that direction. **Dừng**, **Tạm dừng** and closing the window
put the meeting's volume and the apps' devices back. In replay the same window plays the logs instead (the demo's
choices: Teams as the source, Nói on with the hold-key mode).

The webview receives every core event on the Tauri event `mt-event` as `{dir, kind, track, text}`, `kind` and `text`
being the event's name and payload of `docs/parity/events.md` unchanged (`audio` is never sent); `src/engine/events.ts`
holds their types. 

Two caption overlays, `overlay-listen` and `overlay-speak` (`src-tauri/src/overlay.rs`, `src/screens/Overlay.tsx`),
sit over every window like the Python app's: see-through, no frame, never in the taskbar, never taking the focus, and
clicks pass through them. Their rows come from `mt_core::captions` fed the same events (only final text, fillers out,
the speaker's label in their colour), on the Tauri event `mt-overlay`; each shows while it has something new
(`hide_after_s`) and its card's **Phụ đề** switch is on. The layouts are `lines`, `paragraph` and `sentences`
(`listen_overlay.layout` / `speak_overlay.layout` in `settings.json`). Edit mode (`overlay_edit`, **Chỉnh vị trí** in
Settings) lets you drag a box and resize it by its bottom corners: **Enter** saves the place under the Python app's
keys (`preset` `custom`, `x`, `y`, `w`, `h`, `rows`), every other key of the file kept; **Esc** puts it back. The
replay never writes `settings.json`.

The settings window (`settings`, opened by the main window's **Cài đặt** button; `src-tauri/src/prefs.rs`,
`src/screens/SettingsWindow.tsx`) shows the Python app's settings in six sections: Thiết bị, Giọng đọc, Phụ đề, AI
(its API keys: below), Phím tắt and Hồ sơ. Each change goes through `settings_set` (checked and clamped like the
Python control), is taken by the running session or overlay, and only the keys it changed are written to
`settings.json` (`mt_core::settings::save_fields`), every other key kept; the main window's card choices are saved the
same way. A new hotkey is checked for a clash with the others and tried once with Windows, never kept registered.
Profiles are saved, used (not while translating) and deleted as in the Python app. Every window re-reads on the event
`mt-settings`. The replay writes nothing.

API keys (`src-tauri/src/keys.rs`, `src/engine/keys.ts`, `src/screens/FirstRun.tsx`). Before the window opens, the real
engine reads the `.env` beside the app, then the one beside `settings.json`, each filling only variables not set yet,
then Windows Credential Manager for the keys still missing or empty (the Python app's order, F-52). Without a Soniox key
the main window opens the first run: the key is pasted, **Kiểm tra** (`key_check`) asks the service (Soniox: `GET
/v1/models`; the AI providers: their model list, OpenRouter its `/key`; the key in a header, 10 s) and saves it in
Credential Manager only when accepted, so a refused key never replaces the saved one; then the cable step reads the
device list (`cable_status`). Settings › AI shows the Soniox key's state (**Hợp lệ** once checked in this run,
**Đã lưu**, **Chưa có**) with **Đổi key**, and the chosen provider's key field. A saved key is used at once by this
run, even over a `.env` value; at the next start a `.env` wins again. The window never gets a key back
(`key_status`: present or not, checked or not); a saved key shows as `••••••••••••`. The replay uses an in-memory
store and a checker that calls nothing.

The tray icon and the compact bar (`src-tauri/src/tray.rs`, `src/screens/CompactBar.tsx`): the icon's colour follows
the session as the Python app's does (grey off, yellow connecting, green translating, red error, blue paused), and its
menu is `mt/tray.py`'s. Closing the
main window hides it in the tray while translating goes on (`close_to_tray`, on by default; with no tray icon the app
quits); **Thoát** in the tray menu stops translating and puts the system back before the app ends. The compact bar
(`compact`, a frameless always-on-top window, always dark) replaces the main window from its **Thu gọn thành thanh
nhỏ** button, the tray, or minimizing it; it opens at the top right or where it was dragged (`compact_x`, `compact_y`),
and the app opens as the bar when it was left so (`compact`). Only one copy of the app runs
(`tauri-plugin-single-instance`): a second launch exits and brings the window in use forward.

The live transcript window (`transcript`, `src-tauri/src/lines.rs`, `src/screens/LiveTranscript.tsx`; opened from
the main window's **Bản ghi trực tiếp** button, the compact bar or the tray; closing it only hides it) shows each run's
sentences of both directions as `mt_core::transcript` writes them (your own held until the echo check), the line being
said faint at the end, and the 500 newest only. Rows come on the Tauri event `mt-lines` (`{kind: "row" | "live", seq,
…}`) on top of `transcript_view`; `src/engine/lines.ts` folds them. A row's read button (`transcript_replay`) reads the
line into the meeting with the Speak voice in the Speak direction's language, translated first by the AI
(`linetrans`, C32) when it is not in it; resting the mouse on it for 150 ms translates ahead (`transcript_prefetch`),
and **Dịch lại bằng AI** (`transcript_again`) translates the original again. The button is greyed out, with the
Python app's reason, while Nói is off, uses the real voice or has nowhere to play. Each request is answered by one
`replayed` event, even after `stopped`. The replay engine never calls an AI. Nothing of this window is written to disk.

The notes window (`notes`, `src-tauri/src/notes.rs`, `src/screens/Notes.tsx`; opened from the main window's **Ghi chú**
button or the tray; closing it only hides it) keeps the user's notes in the Python app's `notes.txt` beside
`settings.json` (UTF-8, Windows line ends): each key sends the text (`notes_edit`), the app writes it 800 ms after the
last one, when the window closes and when the app ends, whole through `notes.tmp`, and says how on `mt-notes` ("Đã
lưu"). A file it cannot read is kept as `notes.unreadable-<time>.txt`, never written over. The replay keeps its notes in
`%TEMP%\MeetingTranslator-replay\notes.txt`. The mouse over a line (what is between two Enters) shows a read button
at the end of its row: the line, without its list marker, is translated by the AI and read with the Speak voice as a
transcript row is (`notes_replay`, `notes_prefetch` after 150 ms; ids from 2^52, so each window knows its own
`replayed`). **Tóm tắt bằng AI** (`notes_summarize`) sends the lines the live transcript holds, written as the Python
minutes file, to the summary provider and model of Settings (`summary::summarize`, C32: Claude with its server-side
fallback model); the card shows its summary, decisions, open questions and to-dos. The summary is not written to disk.


## Tests

- `node --test "ui/tests/*.test.mjs"` (from the repo root): the tokens, contrast pairs and screenshot set
  (`design.test.mjs`), the bridge contract and the engine's main view (`engine.test.mjs`), and the session's
  status and choices as the main window shows them (`live.test.mjs`), the caption overlay's lines (`overlay.test.mjs`), and the settings window's hotkey keys, profile line and outputs
  (`settings.test.mjs`), the compact bar's language pairs and buttons (`compact.test.mjs`), the
  notes window's summary sections, line reading and save label (`notes.test.mjs`).
- `npm --prefix ui run typecheck`: TypeScript.

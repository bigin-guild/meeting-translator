---
type: convention
title: Threading and async
description: Which thread may touch Tk, where the asyncio loop runs, and how they hand off work.
tags: [threading, asyncio, tkinter]
updated: 2026-12-03
---

# Threading and async

- Only the main thread touches Tk. Other threads (hotkeys, tray, workers) call `App.ui(fn, *args)`, which puts `("ui", fn, args)` on `App.events` (a `queue.Queue`).
- `App.poll` runs every 50 ms via `root.after(50, self.poll)`, drains `events`, calls "ui" items directly and passes the rest to `on_event`. It also ticks overlays, the transcript and routing.
- Engine events reach the UI through a sink: `lambda d, k, p: self.events.put((d, k, p))`. The engine never calls Tk.
- The engine runs on ONE asyncio loop in a daemon thread named `"session"` (`mt/session.py`, `loop.run_forever`).
- The UI calls into the session with `loop.call_soon_threadsafe(...)`. Shutdown: `run_coroutine_threadsafe(stop_all(), loop).result(timeout=5)`, then `loop.stop`.
- Slow work in app.py runs in `threading.Thread(target=work, daemon=True, name="…")`: always daemon, and named ("app-route", "line-translate", "line-replay", "idle-voice", "idle-listen").
- The hotkey thread (`name="hotkeys"`, mt/winutil.py) catches everything so it never dies.
- Debounced UI work uses `root.after(ms, …)` and stores the job id so it can be cancelled (`_restart_jobs`, `_save_job = after(800, self.save)`). Layout work uses `after_idle`.
- Websockets: `websockets.asyncio.client.connect` and `ConnectionClosed`. Sentence ordering uses asyncio tasks (soniox `_after`).
- PortAudio callbacks are bridged into asyncio through queues in mt/audio.py (the exact bridge is inferred).
- The CLI (`main.py`) uses the same engines without Tk: `asyncio.run(run(args, args.cmd, sink))`.

## Related
- [../gotchas/portaudio-com-threading.md](../gotchas/portaudio-com-threading.md)
- [../gotchas/tk-windows-overlays-focus-hotkeys.md](../gotchas/tk-windows-overlays-focus-hotkeys.md)

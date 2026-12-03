---
type: gotcha
title: Tk overlays, focus and global hotkeys on Windows
description: Tkinter and Win32 quirks for the overlay, transcript window, IDs and hotkeys.
tags: [ui, tkinter, windows, hotkeys]
updated: 2026-12-03
---

# Tk overlays, focus and global hotkeys on Windows

## Symptom
- Clicking a button in a floating window steals focus from the meeting app.
- A worker thread touching Tk crashes or freezes the UI.
- A global hotkey does nothing.
- Lines in the transcript window collide or get replaced.

## Cause and fix
- Tk toplevels still take focus on click even with `WS_EX_NOACTIVATE`. Workaround: remember the foreground window before the mouse enters and call `SetForegroundWindow(prev)` after the click (mt/transcriptwin.py, mt/winutil.py).
- Worker threads must not touch Tk: put events on `App.events` or call `App.ui(...)` (see [../conventions/threading-and-async.md](../conventions/threading-and-async.md)).
- Global hotkeys use `RegisterHotKey` with `MOD_NOREPEAT` (mt/winutil.py) and can be taken by other apps. Register new hotkeys in `FIXED_HOTKEYS` / `HOTKEY_LABELS` and check `hotkey_conflict` in app.py. The Ctrl+Alt+L conflict was never checked in a real meeting.
- `SetProcessDpiAwareness(1)` is set in mt/winutil.py; window geometry depends on it.
- Caption and transcript IDs once restarted at 1 each meeting and collided in a window that kept earlier lines. They are now one counter for the whole app run. **Never reset them per session.**

## How to detect early
GUI tests in tests/app_test.py (`test_gui_smoke`, overlay tests). Window-geometry asserts depend on the display; see `.sdlc/baseline.md`.

## Related
- [../conventions/ui-style.md](../conventions/ui-style.md)

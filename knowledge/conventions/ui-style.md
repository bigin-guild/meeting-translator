---
type: convention
title: UI style (Tkinter)
description: How the Tk windows and overlays are built and wired. Partly inferred.
tags: [ui, tkinter]
updated: 2026-12-03
---

# UI style (Tkinter)

- Overlay-type windows are separate modules that take a `settings.Overlay` (or other settings values) plus callbacks. App creates them and ticks them from `App.poll` (`o.tick()`).
- Windows that must not steal focus use `WS_EX_NOACTIVATE` through ctypes (mt/transcriptwin.py, helpers in mt/winutil.py). See [../gotchas/tk-windows-overlays-focus-hotkeys.md](../gotchas/tk-windows-overlays-focus-hotkeys.md).
- ttk's hidden monitor window is re-hidden every 0.5 s from poll (`winutil.hide_ttk_monitor`).
- Sections in app.py are marked with `# ====… name` banners.
- User-visible strings mix English and Vietnamese (e.g. "Người 1: " and "Qua cáp ảo" in mt/settings.py). There is no localisation layer (inferred); follow the language of the surrounding UI.
- Any new window saves its geometry and opacity in settings, with defaults.

## Related
- [threading-and-async.md](threading-and-async.md)

---
type: convention
title: Error handling and logging
description: How the app fails soft, tells the user once, and logs without the logging module.
tags: [errors, logging]
updated: 2026-12-03
---

# Error handling and logging

- No `logging` module. Diagnostics are `print(..., file=sys.stderr)` with a bracketed tag: `[audio]`, `[pace]`, `[tray]`, `[idle]`, `[log]`, `[warn]`.
- Plain stdout `print` is only for CLI listings (the device table in mt/audio.py).
- Structured logs are JSON lines: debug logs go to `logs/*.jsonl` and are opt-in via `Settings.debug_log`; AI usage goes to `usage.jsonl` next to settings.json (override with env `MT_USAGE_PATH`).
- **An optional feature's failure never stops the app.** A broad `except Exception` is allowed when it carries a comment saying why. Examples: "tray is a convenience: never block the app" (app.py), "the AI's failure never stops the translation" (mt/soniox.py), "never kill the hotkey thread" (mt/winutil.py).
- Errors the user must act on go to the UI (`# shown to the user`, `mt/toast.py`) and are **said once** (e.g. the `_mic_route_failed` flag; "back on the old one, said once" in mt/session.py).
- File and parse errors are caught narrowly: `settings.load` catches only `(OSError, ValueError)` and returns defaults.
- Some silent `except Exception: pass` blocks exist (app.py, mt/tray.py, mt/winutil.py). Don't add new silent ones; give each a reason comment.
- Never log or serialise API keys or `os.environ`. See [../decisions/2026-12-credential-storage.md](../decisions/2026-12-credential-storage.md).

## Related
- [settings-persistence.md](settings-persistence.md)

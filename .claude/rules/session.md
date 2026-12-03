---
paths:
  - "mt/session.py"
  - "mt/settings.py"
  - "mt/transcript.py"
---

# Session, settings and minutes rules

- `Session._run` wires capture → engine → player and emits events; `app.py plan()` builds the Plan. The UI talks to the session only via `call_soon_threadsafe` and events — [threading](../../knowledge/conventions/threading-and-async.md)
- Every new setting needs a default so old settings.json files still load. Renamed fields keep a migration in `_fill`; app-wide fields go in `APP_WIDE` — [settings](../../knowledge/conventions/settings-persistence.md)
- Add a `test_settings_roundtrip` case for every migration.
- The minutes `.md` format in `Documents\MeetingTranslator` must not change; only extra note lines (e.g. "Replayed EN: …") may be added — [replay decision](../../knowledge/decisions/2026-12-transcript-replay-via-speak.md)
- `transcript.py` holds "Me" lines for `ECHO_WAIT_S` while the echo guard checks; don't bypass it — [echo guard](../../knowledge/decisions/2026-12-echo-guard.md)
- Caption and transcript IDs are one counter for the whole app run; never reset them per session — [Tk and IDs](../../knowledge/gotchas/tk-windows-overlays-focus-hotkeys.md)
- Hold-to-translate opens a Soniox connection per key press (`on_demand`) with 0.3 s of pre-roll.
- Only one app instance runs per PC.

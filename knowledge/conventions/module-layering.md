---
type: convention
title: Module layering
description: What imports what, and where UI, session, engine and helper code live.
tags: [architecture, imports]
updated: 2026-12-03
---

# Module layering

- Every module starts with `from __future__ import annotations` (app.py, main.py, mt/settings.py, mt/session.py, mt/soniox.py).
- Two entry points only: `app.py` (Tk GUI) and `main.py` (argparse CLI, `asyncio.run`). Everything reusable lives in `mt/`.
- `app.py` imports mt modules by name (`from mt import approute, audio, keystore, … session, settings, soniox, usage`). Inside `mt/`, imports are relative (`from . import usage`, `from .text import SentenceBuffer`).
- Engines (`mt/soniox.py`, `mt/openai_rt.py`) import only websockets, stdlib and small mt helpers (text, fillers, pitch, usage). They never import tkinter or app.
- `mt/session.py` sits between app and engines (`from . import audio, echo, proc_capture, soniox, usage`). The UI talks to it only through events and callbacks.
- Tk windows (`mt/*win.py`, overlay.py, toast.py) import winutil, captions, settings and text, never engines.
- Pure logic stays in small modules so tests run offline (`mt/pace.py` needs only numpy; `mt/captions.py` only mt/text).
- Heavy or optional imports (PIL) are lazy, inside functions. `mt/usage.py` imports settings and pricing inside functions (likely to avoid import cycles; inferred).
- Windows-only code is guarded with `sys.platform == "win32"` (`keystore.IS_WIN`); tests mirror this with `Skip`.
- The UI stays provider-neutral: engine messages name their provider, and app.py maps them (`_PROVIDER_UI`).

## Naming
- Modules: short lowercase single words (pace, echo, pitch, text). Window modules end in `win` (noteswin, usagewin, transcriptwin).
- Private helpers `_name` (`settings._fill`, `soniox._Tracks`); constants UPPER_CASE (`settings.APP_WIDE`, `keystore.KEYS`).
- Comments and docstrings are plain English prose that say why a rule exists.

## Related
- [threading-and-async.md](threading-and-async.md)
- [../decisions/2026-12-engine-soniox-vs-openai.md](../decisions/2026-12-engine-soniox-vs-openai.md)

---
paths:
  - "main.py"
---

# CLI rules

- The CLI is a developer tool: the mic is always open, captions print to the console, and the voice goes only to the virtual mic.
- `main.py` is the only place `mt.openai_rt` is wired; it isn't shipped in the build — why: [engine decision](../../knowledge/decisions/2026-12-engine-soniox-vs-openai.md)
- main.py has its own `.env` parser, separate from app.py's: keep the two in sync, and `apps/cli/src/env.rs`, which ports main.py's — [credential storage](../../knowledge/decisions/2026-12-credential-storage.md)
- The CLI uses the same engines as the app, without Tk: `asyncio.run(run(...))` — [threading](../../knowledge/conventions/threading-and-async.md)

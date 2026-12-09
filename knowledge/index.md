---
type: index
title: Knowledge map
description: Entry point. Read this, then open only the docs relevant to the task.
---

# Knowledge map

One line per doc: path — what it answers (≤12 words). Keep this file under ~80 lines; split into `<folder>/index.md` files when it grows.

## Conventions
- [conventions/module-layering.md](conventions/module-layering.md) — what imports what; UI, session, engine and helper layers
- [conventions/threading-and-async.md](conventions/threading-and-async.md) — Tk main thread, the asyncio session thread, and hand-offs
- [conventions/error-handling-and-logging.md](conventions/error-handling-and-logging.md) — fail soft, say once, `[tag]` stderr logs, no logging module
- [conventions/settings-persistence.md](conventions/settings-persistence.md) — settings dataclasses, `_fill` migrations, clamps, APP_WIDE, atomic save
- [conventions/testing.md](conventions/testing.md) — plain-script tests, the runner, Skip, fake websocket servers
- [conventions/ui-style.md](conventions/ui-style.md) — how Tk overlays and windows are built and wired

## Decisions
- [decisions/2026-12-engine-soniox-vs-openai.md](decisions/2026-12-engine-soniox-vs-openai.md) — Soniox for the app; OpenAI CLI-only and excluded from build
- [decisions/2026-12-packaging-folder-build.md](decisions/2026-12-packaging-folder-build.md) — folder build, per-user unsigned installer, cables not bundled
- [decisions/2026-12-credential-storage.md](decisions/2026-12-credential-storage.md) — keys in Credential Manager, .env override, never in files
- [decisions/2026-12-audio-capture-per-process.md](decisions/2026-12-audio-capture-per-process.md) — per-process capture, its fallbacks, and crash-safe routing
- [decisions/2026-12-echo-guard.md](decisions/2026-12-echo-guard.md) — dropping mic sentences that repeat meeting speech, by words and timing
- [decisions/2026-12-overlap-voices-default-off.md](decisions/2026-12-overlap-voices-default-off.md) — two overlapping voices, off by default, with measured numbers
- [decisions/2026-12-transcript-replay-via-speak.md](decisions/2026-12-transcript-replay-via-speak.md) — replaying transcript lines through the speak direction
- [decisions/2026-12-mishear-retranslation.md](decisions/2026-12-mishear-retranslation.md) — AI retranslation of misheard sentences, 2 s cap, toggle
- [decisions/2026-12-rust-core-rewrite.md](decisions/2026-12-rust-core-rewrite.md) — Rust replaces the whole core under Tauri; no Python sidecar
- [decisions/2026-12-resample-libsoxr.md](decisions/2026-12-resample-libsoxr.md) — libsoxr via soxr-sys over rubato, with Python's dither; measured gaps

## Gotchas
- [gotchas/portaudio-com-threading.md](gotchas/portaudio-com-threading.md) — PyAudio crashes and device errors from the wrong thread
- [gotchas/echo-and-feedback-loops.md](gotchas/echo-and-feedback-loops.md) — the voice looping back into capture, and the three guards
- [gotchas/process-loopback-silence-fallback.md](gotchas/process-loopback-silence-fallback.md) — silent per-process capture (new Teams) and the tuned fallback
- [gotchas/pyinstaller-packaging.md](gotchas/pyinstaller-packaging.md) — what breaks the packaged exe; build.bat and spec drift
- [gotchas/tk-windows-overlays-focus-hotkeys.md](gotchas/tk-windows-overlays-focus-hotkeys.md) — focus stealing, hotkey conflicts, and ID collisions in Tk windows
- [gotchas/soniox-limits-and-latency.md](gotchas/soniox-limits-and-latency.md) — 300-min streams, cold TTS cost, split speakers, AI term insertion
- [gotchas/gh-defaults-to-upstream.md](gotchas/gh-defaults-to-upstream.md) — plain `gh pr create` targets upstream; always pass `--repo`
- [gotchas/python-rust-text-parity.md](gotchas/python-rust-text-parity.md) — whitespace, lengths, `$`, `\w`, isdigit, ignore-case, JSON floats differ in Python and Rust
- [gotchas/proxy-urls-and-windows-sockets.md](gotchas/proxy-urls-and-windows-sockets.md) — parser errors quote passwords; slow refused connects and RST in Windows tests
- [gotchas/tailwind-merge-custom-tokens.md](gotchas/tailwind-merge-custom-tokens.md) — custom text/radius roles silently dropped by cn() unless registered

## Design
- [design/research.md](design/research.md) — UI v2 reference screens (Mobbin) and Shadcn Studio Pro blocks
- [design/tokens/TOKENS-NOTES.md](design/tokens/TOKENS-NOTES.md) — approved UI v2 tokens: version, approver, hashes, decisions

## Runbooks
- [runbooks/deploy.md](runbooks/deploy.md) — build the installer, publish a GitHub Release, smoke test, roll back

## Features
-

## Existing docs (kept in place)
- [../README.md](../README.md) — features, setup, hotkeys, limitations
- [../docs/user-guide.md](../docs/user-guide.md) — how every feature behaves, cable routing, latency figures
- [../docs/soniox-pipeline.md](../docs/soniox-pipeline.md) — speaker to voice, diarization, late finalisation, pause breaks (line numbers may drift)
- [../docs/goals/overlap-voices.report.md](../docs/goals/overlap-voices.report.md) — overlap voices measurement: 36% of speaker changes save ≥1 s
- `docs/goals/` — historical goal/progress files from before sdlc; new work goes through `/sdlc:start`

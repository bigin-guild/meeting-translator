---
type: decision
title: Rust replaces the whole core; no Python sidecar
description: Why the app's core is rewritten in Rust under the Tauri UI, and how the move is run.
tags: [architecture, rust, tauri, parity]
updated: 2026-12-03
---

# Rust replaces the whole core; no Python sidecar

Status: accepted (product lead, 2026-12-03). Closes T1 in the spec repo: `meeting-translator-spec:decisions/2026-12-03-huong-chuyen-rust.md` (PR bigin-io/meeting-translator-spec#1).

## Context
The UI moves to Tauri + React + shadcn/ui (design change `2026-12-03-l-ui-v2-design`). The first plan kept the Python engine as a sidecar process behind IPC. The product's goals, agreed on 2026-12-03, include a Rust codebase and Windows plus macOS. A sidecar meets neither, makes the installer bigger, and adds an IPC layer that would be thrown away later. The audio layer (`mt/audio.py`, `mt/proc_capture.py`, `mt/approute.py`, `mt/volume.py`) is Windows-only, so macOS needs new audio code whichever way the core goes.

## Decision
- **Scope:** Rust replaces the whole engine: Soniox STT/TTS streaming, audio capture, playback and app routing, the session, the AI helpers (summary, mishear, LLM providers) and the tray. Target layout: a Cargo workspace with `crates/mt-core`, `mt-dsp`, `mt-engine`, `mt-platform` and `apps/` beside the Python files (spec `architecture/kien-truc-dich.md`).
- **Transition:** no sidecar and no IPC bridge to Python. The Python app stays the shipping app, untouched in place, and is the parity reference (tag `python-baseline-2026-12-03`) until the Rust build reaches parity. Then the Python files move to `legacy/python/` in a separate change.
- **Order:** first the Rust workspace and the parity suite, then the core ported module by module (pure logic first, platform audio last). The Tauri shell is built at the same time against a fake engine that replays a fictional JSONL event log, and each screen switches to the real core when its part is ported (spec `architecture/lo-trinh.md`).
- **Windows audio:** WASAPI process loopback (`ActivateAudioInterfaceAsync`, crate `wasapi`) for per-app capture, `cpal`/`wasapi` for capture and playback, the `windows` crate for session volume and app routing, and VB-Cable kept as the virtual microphone (licensing is open question L2 in the spec).
- **Tests:** four parity tiers against the Python baseline: golden outputs for pure logic, replayed Soniox event logs, protocol tests against the fake servers in `tests/mock_test.py`, and audio samples within a tolerance. The 119 test functions in `tests/app_test.py` are sorted into Rust tests, UI tests, or dropped as Tkinter-only (spec `architecture/parity.md`). The repo's `test` command runs both the Python and the Rust tests during the transition.

## Alternatives considered
- Keep the Python engine as a sidecar under the Tauri UI: the fastest way to a new UI, but it misses the Rust and cross-platform goals, and its bridge is thrown away later.
- Port function by function with `rust-anything` over PyO3: cannot handle numpy-array functions, real-time audio or the GUI, and the result is still a Python app. Its `analyze` report is used only as a risk list.
- Rewrite without checking behaviour against Python: cannot show the behaviour was kept.

## Consequences
- Features that work today stay on the Python app until their Rust part passes parity. The risk sits in the parts that can't be automated (per-app capture, device switching, Volume Mixer routing, overlays, hotkeys); they are checked by hand from the spec's feature inventory, with screenshots.
- Known rewrite pitfalls: slicing Vietnamese text by index, regex lookaround and backreferences, Python set and dict ordering, integer division with negatives, float DSP results that don't match numpy bit for bit.
- The Python app keeps changing; the parity baseline moves only by a recorded decision (spec T6).
- Rust is not installed on the dev machine yet (checked 2026-12-03); it is a prerequisite of the first build change.
- Timings in the spec roadmap are rough estimates, not measurements.

## Related
- [../../docs/sdlc/design-system.md](../../docs/sdlc/design-system.md) — Direction and order of work
- [2026-12-audio-capture-per-process.md](2026-12-audio-capture-per-process.md) — the capture behaviour the Rust core must keep
- [2026-12-packaging-folder-build.md](2026-12-packaging-folder-build.md) — today's packaging, replaced when Tauri ships

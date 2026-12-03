<!-- Sync report
Version: none -> 1.0.0 (initial ratification at sdlc setup)
Principles added: I. Layering and threads, II. Test-first against the baseline, III. Privacy and secrets,
IV. Leave the user's system as found, V. Simplicity (sdlc default, extended with dependency and vendor rules),
VI. Backward compatibility and measured tuning.
Removed template sections: VII. Release (no deploy target recorded yet; add it if /sdlc:setup deploy records one).
Follow-ups: none (no CLAUDE.md; the area rules in .claude/rules/ already agree with these principles).
-->
# Meeting Translator Constitution

## Core Principles

### I. Layering and threads
Only the Tk main thread MUST touch Tk widgets; other threads MUST hand work over through `App.ui(...)` / `App.events` or `root.after`. Engines (`mt/soniox.py`, `mt/openai_rt.py`) MUST NOT import tkinter or `app`. The GUI and every `mt` module it imports MUST NOT import `mt.openai_rt` (CLI-only, excluded from the build). PyAudio MUST be created and ended only through `_new_pa()` / `_end_pa()`.
Rationale: Tk and PortAudio are not thread-safe, and the packaged app breaks silently when the layering is crossed.

### II. Test-first against the baseline
Every behaviour change MUST come with a test in `tests/*.py` that fails before the change and passes after it. Verify (lint, build, test in `.sdlc/config.json`) MUST show no failure, lint finding or skip-turned-pass beyond `.sdlc/baseline.md`. Hardware-dependent tests MUST raise `Skip`, never pass silently. Tests that spend money on real APIs (`tests/smoke_test.py`, `tools/measure_overlap.py calibrate`) MUST NOT run without the user's go-ahead.
Rationale: the app is mostly real-time audio and UI glue; fake servers and plain-script tests are the only safety net before a live meeting.

### III. Privacy and secrets
API keys MUST live in Windows Credential Manager (or a git-ignored `.env`) and MUST NOT be written to settings, profiles, logs, tests or the repo; code MUST NOT log or serialise `os.environ`. A feature that sends meeting audio or text to a new third party or LLM MUST have its own settings toggle and a user-guide note. Meeting content MUST be written to disk only when the user turned on a log or recording, and real-meeting logs, WAVs or transcripts MUST NOT be committed.
Rationale: users bring the app into meetings under NDA; their keys and conversations are the most sensitive data the app touches.

### IV. Leave the user's system as found
Any change to system-wide state (per-app audio devices, volumes, default devices) MUST be recorded in a restore file before it is made, and MUST be undone on stop, pause, quit and source change, and replayed on the next launch after a crash. Global hotkeys MUST be checked for conflicts before registering.
Rationale: the app reroutes other programs' audio through undocumented Windows APIs; a crash must never leave the user without sound.

### V. Simplicity
Changes MUST be the smallest that meet the acceptance criteria. New abstractions, options, configuration, public exports and dependencies MUST be justified by a current requirement, not a possible future one; an abstraction with a single implementation needs a written reason. Comments MUST explain *why*, never restate the code or its change history; doc comments are for exported API and are one line unless the contract needs more. A new dependency in `requirements*.txt` MUST be added with a stated reason and the user's go-ahead, and SHOULD carry a minimum version. LLM providers MUST be reached through `mt/llm.py`; feature code MUST NOT import a provider SDK directly. A backend, service or account system MUST NOT be added before a measured need calls for it.
Rationale: a single-maintainer desktop app stays shippable when it carries only what today's users need.

### VI. Backward compatibility and measured tuning
A `settings.json` written by any earlier version MUST still load: new fields MUST have defaults, renamed fields MUST keep a migration in `settings._fill` with a test case, and app-wide fields MUST be listed in `APP_WIDE`. The minutes `.md` format MUST change only by adding lines. With a new feature's switch off, behaviour MUST stay identical to before. Tuned timings and thresholds (flush timings, `ENDPOINT_DELAY_MS`, `PAUSE_BREAK_MS`, `CAPTURE_SILENT`, `APP_AUDIBLE`) MUST change only with new measurements cited in the change file.
Rationale: users update in place and keep their settings and minutes; latency numbers came from real meetings, not guesses.

## Platform constraints

- Windows 10 build 20348+ or Windows 11; Python 3.12 (PyAudioWPatch wheels).
- Packaging is a PyInstaller folder build through `build.bat`; excludes, hidden imports and `--add-data` MUST be changed in both `build.bat` and `MeetingTranslator.spec`.
- Virtual cables are never bundled (VB-Audio licence).

## Development workflow

- Every change goes through sdlc (`/sdlc:start`): Define, Build, Review, Ship, one branch and one pull request per change.
- The last verify before a pull request runs the full `test` command, plus lint and build.
- A change touching `areas.ui` carries screenshots of the windows it changes.

## Governance

This constitution overrides other practice docs. Every Define, plan and review checks against it; a MUST violation blocks until fixed or until the product lead amends the constitution. Amendments follow semantic versioning (MAJOR: a principle removed or redefined; MINOR: a principle or section added; PATCH: wording) and record a sync report at the top.

**Version**: 1.0.0 | **Ratified**: 2026-12-03 | **Last Amended**: 2026-12-03

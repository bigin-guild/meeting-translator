---
type: gotcha
title: PyInstaller packaging traps
description: What breaks the packaged app (build.bat, MeetingTranslator.spec) even when tests pass.
tags: [packaging, pyinstaller]
updated: 2026-12-03
---

# PyInstaller packaging traps

## Symptom
The source app works and the tests pass, but the packaged `dist\MeetingTranslator\MeetingTranslator.exe` lacks the tray, crashes on an import, or misses an asset.

## Cause and fix
- `--hidden-import pystray._win32` is required: the tray backend is loaded dynamically and static analysis misses it.
- `mt.openai_rt` is excluded on purpose (the desktop app is Soniox-only). Never import it from app.py or any mt module the app imports; only main.py (CLI) and tests may. If the app ever needs it, remove the exclusion in both places.
- **build.bat passes flags to PyInstaller directly and does not use `MeetingTranslator.spec`.** The two list the same exclude, hidden import and `--add-data`, so they can drift: edit both, or treat build.bat as authoritative.
- New data files need `--add-data` in build.bat (and `datas` in the spec), or they are missing from dist.
- Folder (onedir) build, chosen for fast start and fewer antivirus false alarms. The target PC still needs VB-Cable for the speak direction.
- The installer step needs Inno Setup 6 and is skipped with exit 0 when ISCC isn't found. `APP_VERSION` sets the version.
- `tests/smoke_test.py` was found stale once (it called `_TTS(...)` without `live`; transcript-live.progress.md).

## How to detect early
Run `build.bat` after any dependency, import or asset change. Launching the built exe touches the user's real settings and hotkeys, so earlier checks stopped at building it.

## Related
- [../decisions/2026-12-packaging-folder-build.md](../decisions/2026-12-packaging-folder-build.md)
- [../decisions/2026-12-engine-soniox-vs-openai.md](../decisions/2026-12-engine-soniox-vs-openai.md)

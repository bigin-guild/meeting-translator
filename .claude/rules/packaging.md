---
paths:
  - "build.bat"
  - "installer.iss"
  - "MeetingTranslator.spec"
  - "requirements*.txt"
  - "tools/make_icon.py"
  - "start.bat"
---

# Packaging rules

- Folder (onedir) build plus a per-user, unsigned Inno Setup installer; cables are not bundled — why: [packaging decision](../../knowledge/decisions/2026-12-packaging-folder-build.md)
- build.bat calls PyInstaller with flags and does not use the .spec: change excludes, hidden imports and `--add-data` in BOTH build.bat and MeetingTranslator.spec — [packaging traps](../../knowledge/gotchas/pyinstaller-packaging.md)
- Keep `mt.openai_rt` excluded and `pystray._win32` as a hidden import — [engine decision](../../knowledge/decisions/2026-12-engine-soniox-vs-openai.md)
- New data files need `--add-data`, or they're missing from dist.
- Python 3.12 is the supported version (PyAudioWPatch wheels).
- Adding a dependency to requirements*.txt needs the user's go-ahead.
- After a build change, run `./build.bat` (about 2–3 min). Inno Setup is optional; without it the installer step is skipped with exit 0.

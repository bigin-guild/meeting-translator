---
type: decision
title: PyInstaller folder build with a per-user Inno Setup installer; cables not bundled
description: How the app is packaged and shipped, and why.
tags: [packaging, installer]
updated: 2026-12-03
---

# PyInstaller folder build with a per-user installer

Status: accepted.

## Context
A tray app that starts often, with ctypes audio code and global hotkeys, is prone to antivirus false alarms. A onefile build unpacks to a temp folder on every launch.

## Decision
- PyInstaller one-folder build (`dist\MeetingTranslator`, about 80 MB), made by `build.bat`.
- Wrapped by `installer.iss` (Inno Setup 6, about 30 MB): installs to `%LOCALAPPDATA%\Programs\MeetingTranslator`, needs no admin, and is not code-signed.
- VB-Audio cables are NOT bundled (donationware; redistribution needs a VB-Audio licence). The installer detects missing cables and opens the VB-Audio download page.

## Alternatives considered
Onefile build: one exe, but slower start and more antivirus false alarms.

## Consequences
- SmartScreen warns on install (unsigned).
- Uninstall keeps `%APPDATA%\MeetingTranslator` and the stored keys.
- build.bat skips the installer silently (exit 0) without Inno Setup 6. `APP_VERSION` sets the version.
- Assets must be listed with `--add-data` (build.bat) and in the spec, or they are missing from dist.

Sources: build.bat, MeetingTranslator.spec, installer.iss, docs/user-guide.md, README.

## Related
- [../gotchas/pyinstaller-packaging.md](../gotchas/pyinstaller-packaging.md)

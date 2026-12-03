---
type: runbook
title: Deploy (release the Windows installer)
description: How this project releases, smoke-tests, rolls back and reads logs; /sdlc:deploy follows it.
---

# Deploy (release the Windows installer)

<!-- Seeded by sdlc setup from `deploy` in .sdlc/config.json; the project's from now on. /sdlc:deploy reads it before
     every deploy and adds what a deploy teaches to "Learnt on deploys". Leave a line [unknown] rather than guess. -->

Target: other (a desktop installer published as a GitHub Release). One-time setup: Inno Setup 6 on the build machine (`winget install JRSoftware.InnoSetup`), and the GitHub CLI signed in with rights to create releases on [unknown: which repository publishes releases; the README links to `x088labs/meeting-translator`, while `origin` is `bigin-io/meeting-translator`].

## Environments

| Environment | Where (project, URL) | Routine |
|---|---|---|
| production | GitHub Releases of [unknown: repository], asset `MeetingTranslator-Setup-<version>.exe` | no: a go-ahead every time |

Routine matches `deploy.environments` in `.sdlc/config.json` (`scaffold.py deploy` changes it): keep the two the same.

## Deploy

1. On `main` at the commit to release, with a clean tree: choose the version `<x.y.z>` [unknown: versioning scheme and where the version is recorded besides `APP_VERSION`].
2. Build: `set APP_VERSION=<x.y.z>` then `build.bat` (PowerShell: `$env:APP_VERSION="<x.y.z>"; .\build.bat`). It installs requirements, regenerates the icon, runs PyInstaller (folder build in `dist\MeetingTranslator\`), then Inno Setup, writing `dist\MeetingTranslator-Setup-<x.y.z>.exe`. Without Inno Setup the installer step is skipped silently: check the file exists.
3. Tag and publish: `git tag v<x.y.z>`, `git push origin v<x.y.z>`, then `gh release create v<x.y.z> dist\MeetingTranslator-Setup-<x.y.z>.exe --repo <owner/repo> --title "<x.y.z>" --notes "<what changed>"` [unknown: tag format and release-notes source used so far].

## Smoke test

- On a Windows 10 build 20348+ / Windows 11 machine: download the asset from the release page, install (per user, no admin; SmartScreen warns because it's unsigned: More info → Run anyway).
- The app starts, the tray icon appears, entering a Soniox key works, and Listen shows captions for a test audio source.
- The installer offers the VB-Audio download page when cables are missing.
- Don't run the smoke test on the developer's own profile without care: it uses the real `%APPDATA%\MeetingTranslator` settings and global hotkeys.

## Rollback

Mark the bad release as a pre-release or delete its asset, so the README's "latest" link points at the previous release again (`gh release edit v<x.y.z> --prerelease`). Users who already installed it reinstall the previous installer; the same `AppId` in `installer.iss` lets it update in place. Settings in `%APPDATA%\MeetingTranslator` are not rolled back, so a settings migration must still load in the older version, or the older version must ignore unknown keys (it does: `settings._fill` skips them).

## Logs

There is no server. Users' logs live on their machine: `%APPDATA%\MeetingTranslator` (settings, `usage.jsonl`, `logs\*.jsonl` when Raw log is on). Ask a user for them; they contain meeting content.

## Learnt on deploys

<!-- One line per fact a deploy taught: date, environment, fact (a header shape, a URL, a limit, a missing step). -->
-

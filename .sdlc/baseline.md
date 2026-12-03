# Known failures baseline

<!-- Written by /sdlc:setup (sdlc v3.17.0). Yours from then on: the plugin never overwrites it.
     Review (Stage 3) fails only on failures NOT listed here. Rules:
     - Shrinks on its own: when a listed item passes, the build removes it and says so in the change file's `## Review`.
     - Never grows silently: adding an item needs the user's OK and a Deviations entry in that feature's state.md.
     - Fixing items is its own S-track work, not a side job inside a feature. -->

Recorded: 2026-12-03 at commit 694c10e (main; setup branch head 9ddf384 has no code changes), running each command in `.sdlc/config.json` on Windows 11, Python 3.12.10, global interpreter (no `.venv`)

## Failing tests

| Package | Test (file › name) | Failure, one line | Since |
|---|---|---|---|
| (root) | none | | |

mock_test (1 passed), pace_test (5 passed) and app_test (116 passed, 4 skipped) pass since 2026-12-03-s-baseline-fixes. Noise in the output that is not a failure: "connection handler failed" / `ConnectionClosedError 1011` from fake servers, `'Wave_write' object has no attribute '_file'`, and `invalid command name "…poll"` after Tk shuts down.

Skipped on this machine (hardware or display, not failures): `test_process_capture` (VB-Cable not installed), `test_portaudio_threads` (no mic or output device), `test_original_volume` (process loopback or VB-Cable missing), `test_hide_ttk_monitor` (this Tk has no theme monitor window).

## Lint and type errors

Counts per rule and file. Review fails if any count goes **up**, or a rule/file appears that isn't listed.

| Package | Tool | Rule | File | Count |
|---|---|---|---|---|
| (root) | pyflakes | none | | 0 |

No type checker is configured (`typecheck: null`).

## Build warnings / other

- `./build.bat` passes (PyInstaller, about 1.5–2.5 min). The Inno Setup installer step is skipped because Inno Setup 6 isn't installed on this machine.
- `tests/smoke_test.py` (real paid APIs) is not part of verify and was not run.

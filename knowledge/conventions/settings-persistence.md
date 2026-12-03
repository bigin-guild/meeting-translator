---
type: convention
title: Settings persistence
description: How settings are stored, loaded, migrated and clamped (mt/settings.py).
tags: [settings, persistence]
updated: 2026-12-03
---

# Settings persistence (mt/settings.py)

- Settings are dataclasses (`Direction`, `Overlay`, `Settings`). Every field has a default; mutable defaults use `field(default_factory=…)`.
- File: `%APPDATA%\MeetingTranslator\settings.json` (falls back to the home folder). `notes.txt` and `usage.jsonl` live beside it.
- `load()` never raises on a missing or corrupt file: `except (OSError, ValueError): return Settings()`.
- `save()` writes `<name>.tmp`, then `tmp.replace(p)` (atomic), using `json.dumps(asdict(s), ensure_ascii=False, indent=2)`.
- `_fill(cls, data)` is the only reader. It starts from defaults, skips unknown keys, keeps the default on a wrong-typed value, coerces int to float and recurses into nested dataclasses.
- Migrations and clamps live in `_fill` as `if cls is X:` blocks, each commented "settings from before …" (old `ptt` becomes `mode`, `alt_dst` becomes `quick_langs`, `lines` becomes `history`). **When you rename a field, keep reading the old key there.**
- Clamps applied on load: tts_speed 0.7–1.3, opacity 0.3–1.0, notes_font 9–28, overlay rows 1..ROWS_MAX.
- Profiles are `snapshot(s)` = `asdict` minus the `APP_WIDE` keys; `apply_profile` keeps app-wide values. **A new app-wide setting must go into `APP_WIDE`**, or it gets saved into profiles.
- The UI debounces saves (`root.after(800, self.save)`).
- Test: `test_settings_roundtrip` in `tests/app_test.py` covers each migration and bad-input case. Add a case for every new migration.

## Related
- [testing.md](testing.md)

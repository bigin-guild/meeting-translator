---
paths:
  - "mt/keystore.py"
  - "mt/llm.py"
  - ".env*"
---

# Sensitive files rules

- Keys live in Windows Credential Manager (prefix `MeetingTranslator/`); a `.env` takes precedence. Never add keys to settings.json, profiles, logs or tests — why: [credential storage](../../knowledge/decisions/2026-12-credential-storage.md)
- Never log or serialise `os.environ`.
- `.env.example` holds placeholders only.
- Don't read or print the real `.env` while editing.

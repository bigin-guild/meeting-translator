---
paths:
  - "mt/llm.py"
  - "mt/mishear.py"
  - "mt/linetrans.py"
  - "mt/summary.py"
  - "mt/usage.py"
  - "mt/pricing.py"
---

# AI helper rules

- Providers (Anthropic, OpenAI, Gemini, DeepSeek, OpenRouter) read keys from `os.environ` only; never log or store keys — why: [credential storage](../../knowledge/decisions/2026-12-credential-storage.md)
- Provider choice is the fastest one with a key (`FAST_ORDER`); don't change provider or key selection casually.
- Every AI call logs tokens through `mt/usage.py` and is attributed with `usage.feature(...)`; `pricing.py` holds published prices for the cost estimate.
- Sending meeting text to an LLM is a privacy decision: each new AI feature needs its own settings toggle and a docs note — [mishear decision](../../knowledge/decisions/2026-12-mishear-retranslation.md)
- LLM calls run off the Tk thread. Mishear has a hard 2 s timeout and falls back to Soniox's translation.
- Line translation sends only the glossary terms that occur in the sentence (other providers inserted unrelated terms) — [Soniox limits](../../knowledge/gotchas/soniox-limits-and-latency.md)
- Line replay tries Haiku first, then the fast fallbacks; the summary defaults to `claude-opus-5-5` with a fallback when refused.
- Write meeting text to disk only when Raw log or Save audio is on.

"""Golden outputs of mt/summary.py, mt/linetrans.py and mt/mishear.py over the fictional corpus in ai_cases.json: the line
texts (ready_text, source_text, reference), terms_in and str.casefold, the provider choice (pick), and for summarize,
translate_line and fix the call they make (function, provider, model, key, system and user prompt) and what they return.

No network: llm.chat, llm.anthropic_chat and the anthropic SDK client are replaced in-process by recorders that answer
with the case's reply, stripped as the real calls strip it (a blank reply is refused: the real calls raise their own
error there); the API key variables are set in os.environ for each case and put back after."""
import contextlib
import json
import os
import types
from pathlib import Path

from golden import common
from mt import linetrans, llm, mishear, summary

HERE = Path(__file__).resolve().parent
CASES = HERE / "ai_cases.json"
EXPECTED = HERE / "ai.json"
KINDS = ("constants", "entries", "terms", "casefold", "pick", "summary", "line", "mishear")
KEY_VARS = tuple(p.env for p in llm.PROVIDERS.values())
FIELDS = {
    "entries": {"id", "entry", "langs"},
    "terms": {"id", "text", "terms"},
    "casefold": {"id", "text"},
    "pick": {"id", "keys"},
    "summary": {"id", "transcript", "provider", "model", "api_key", "keys", "reply"},
    "line": {"id", "text", "dst", "terms", "ref", "chosen", "keys", "reply"},
    "mishear": {"id", "before", "head", "rest", "langs", "dst", "provider", "model", "keys", "reply"},
}
ENTRY_FIELDS = {"src", "dst", "src_lang", "dst_lang", "repaired"}


def _check(kind: str, case: dict):
    cid = case.get("id")
    if set(case) != FIELDS[kind]:
        raise ValueError(f"{kind} {cid}: fields {sorted(set(case) ^ FIELDS[kind])} wrong")
    keys = case.get("keys", {})
    if not isinstance(keys, dict) or any(k not in KEY_VARS or not isinstance(v, str) for k, v in keys.items()):
        raise ValueError(f"{kind} {cid}: keys {keys!r} are not API key variables with string values")
    if kind == "entries":
        entry = case["entry"]
        if set(entry) - ENTRY_FIELDS or any(v is not None and not isinstance(v, bool if k == "repaired" else str)
                                            for k, v in entry.items()):
            raise ValueError(f"{kind} {cid}: entry {entry!r} has an unknown field or a value of the wrong type")
    for t in case.get("terms") or []:
        if set(t) - {"source", "target"} or not isinstance(t.get("target"), str) \
                or not isinstance(t.get("source"), (str, type(None))):
            raise ValueError(f"{kind} {cid}: term {t!r} needs a string target and a string or null source")


@contextlib.contextmanager
def _keys(keys: dict):
    saved = {v: os.environ.pop(v, None) for v in KEY_VARS}
    os.environ.update(keys)
    try:
        yield
    finally:
        for v, old in saved.items():
            os.environ.pop(v, None)
            if old is not None:
                os.environ[v] = old


class _Recorder:
    """Takes the one call a case makes and answers it with the case's reply."""

    def __init__(self, case: dict):
        self.cid, self.reply, self.call = case["id"], case["reply"], None

    def take(self, **call):
        if self.call is not None:
            raise ValueError(f"{self.cid}: a second call")
        self.call = call
        if self.reply is None:
            raise ValueError(f"{self.cid}: a call without a reply")
        return self.reply

    def text(self, **call) -> str:
        reply = self.take(**call)
        if not isinstance(reply, str) or not reply.strip():
            raise ValueError(f"{self.cid}: the reply of {call['fn']} must be a string that is not blank")
        return reply.strip()

    def chat(self, provider, system, user, key, model, timeout=300, fast=False):
        return self.text(fn="chat", provider=provider, model=model, key=key, system=system, user=user, fast=fast)

    def anthropic_chat(self, system, user, api_key, model, timeout=30.0):
        return self.text(fn="anthropic_chat", provider="anthropic", model=model, key=api_key, system=system, user=user)

    def client(self, api_key=None, **_):
        rec, key = self, api_key or os.environ.get("ANTHROPIC_API_KEY")
        if not key:
            raise ValueError(f"{self.cid}: an Anthropic summary with no key")

        @contextlib.contextmanager
        def stream(**kw):
            reply = rec.take(fn="anthropic_stream", provider="anthropic", model=kw["model"], key=key,
                             system=kw["system"], user=kw["messages"][0]["content"])
            if not (isinstance(reply, dict) and set(reply) == {"blocks", "stop_reason"}):
                raise ValueError(f"{rec.cid}: the stream's reply must be {{blocks, stop_reason}}")
            content = [types.SimpleNamespace(type=t, text=x) for t, x in reply["blocks"]]
            msg = types.SimpleNamespace(content=content, stop_reason=reply["stop_reason"], usage=None,
                                        model=kw["model"])
            yield types.SimpleNamespace(get_final_message=lambda: msg)

        return types.SimpleNamespace(beta=types.SimpleNamespace(messages=types.SimpleNamespace(stream=stream)))


class _NoUsage:
    def __init__(self, *_):
        pass

    def __enter__(self):
        return self

    def __exit__(self, *_):
        return False

    def tokens(self, *_):
        pass


def _called(kind: str, case: dict, run) -> dict:
    rec = _Recorder(case)
    saved = (llm.chat, llm.anthropic_chat, summary.anthropic.Anthropic, summary.usage)
    llm.chat, llm.anthropic_chat, summary.anthropic.Anthropic = rec.chat, rec.anthropic_chat, rec.client
    summary.usage = types.SimpleNamespace(Call=_NoUsage, from_anthropic=lambda u: {})
    try:
        with _keys(case["keys"]):
            try:
                result = {"ok": run()}
            except RuntimeError as e:
                result = {"error": ["RuntimeError", str(e)]}
    finally:
        llm.chat, llm.anthropic_chat, summary.anthropic.Anthropic, summary.usage = saved
    if rec.call is None and case["reply"] is not None:
        raise ValueError(f"{kind} {case['id']}: a reply never asked for")
    return dict(case, call=rec.call, result=result)


def _pair(v):
    return tuple(v) if v is not None else None


def _summary(case):
    return _called("summary", case, lambda: summary.summarize(case["transcript"], case["api_key"], case["provider"],
                                                              case["model"]))


def _line(case):
    return _called("line", case, lambda: linetrans.translate_line(case["text"], case["dst"], case["terms"],
                                                                  chosen=_pair(case["chosen"]),
                                                                  ref=_pair(case["ref"])))


def _mishear(case):
    args = (case["before"], case["head"], case["rest"], case["langs"], case["dst"])
    out = _called("mishear", case, lambda: mishear.fix(*args, case["provider"], case["model"]))
    out["prompt"] = list(mishear.prompt(*args))
    return out


def _entry(case):
    e = case["entry"]
    ref = linetrans.reference(e)
    return dict(case, ready=[[lang, linetrans.ready_text(e, lang)] for lang in case["langs"]],
                source=linetrans.source_text(e), reference=list(ref) if ref else None)


def _pick(case):
    with _keys(case["keys"]):
        a, b = linetrans.pick(), mishear.pick()
    return dict(case, linetrans=list(a) if a else None, mishear=list(b) if b else None)


def _constants():
    return {"id": "constants", "replay_order": [list(p) for p in linetrans.REPLAY_ORDER],
            "fast_order": [list(p) for p in mishear.FAST_ORDER], "lang_en": [list(p) for p in mishear.LANG_EN.items()],
            "line_timeout": linetrans.TIMEOUT_S, "mishear_timeout": mishear.TIMEOUT_S, "summary_model": summary.MODEL,
            "summary_system": summary.SYSTEM, "line_system": linetrans.SYSTEM, "mishear_system": mishear.SYSTEM}


BUILDERS = {
    "entries": _entry,
    "terms": lambda c: dict(c, out=linetrans.terms_in(c["text"], c["terms"])),
    "casefold": lambda c: dict(c, out=c["text"].casefold()),
    "pick": _pick,
    "summary": _summary,
    "line": _line,
    "mishear": _mishear,
}


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    if set(corpus) != set(BUILDERS):
        raise ValueError(f"corpus kinds {sorted(set(corpus) ^ set(BUILDERS))} wrong")
    out = {"source": "mt/summary.py, mt/linetrans.py, mt/mishear.py", "constants": [_constants()]}
    for kind, make in BUILDERS.items():
        common.by_id(corpus[kind], kind)  # a repeated id, before any case runs
        for case in corpus[kind]:
            _check(kind, case)
        out[kind] = [make(case) for case in corpus[kind]]
    return out


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what the modules produce now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

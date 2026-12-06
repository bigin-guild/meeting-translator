"""Parity tier 1 and 3: `mt.llm` unchanged, and the Anthropic SDK calls of `llm.anthropic_chat` and `summary._anthropic`.

Tier 1: the provider table, `get` of an unknown name, and `glossary`. Tier 3: each call case runs once against a fake
HTTP server on 127.0.0.1 that answers the n-th request with the n-th scripted response (llm_cases.json), with the base
URL variables, `MT_USAGE_PATH` and usage's clock set from outside the modules; every key variable of the five providers
is removed from the environment first, so no real key is read and no real provider is reached. Per case: the requests
the server got (method, path, the headers the port must send, the body as parsed JSON), the requests a redirect sent
to its target, the result (`["ok", text]` or `["error", exception name, str]`), the usage lines written and, for the
summary's streamed call, what the SDK gave `summary._anthropic` (`["message", text, stop_reason, model]` or
`["sdk-error", category, status, message]`)."""
import contextlib
import json
import os
import socket
import tempfile
import threading
import time
from datetime import datetime
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

import anthropic

from golden import common
from mt import llm, summary, usage

HERE = Path(__file__).resolve().parent
CASES = HERE / "llm_cases.json"
EXPECTED = HERE / "llm.json"
KINDS = ("providers", "glossary", "calls")
NOW = datetime(2026, 12, 6, 9, 30, 15)
UNREACHABLE = "http://127.0.0.1:1"  # nothing listens on port 1
MOVED = "/moved"  # where the scripted redirects point
HEADERS = ("authorization", "x-goog-api-key", "x-api-key", "content-type", "anthropic-version", "anthropic-beta")
KEY_PREFIXES = ("ANTHROPIC_", "OPENAI_", "GEMINI_", "DEEPSEEK_", "OPENROUTER_")
FNS = ("chat", "anthropic_chat", "summary")
BASES = ("fake", "fake//", "unreachable", "empty")
CALL_FIELDS = {"id", "tags", "fn", "provider", "key", "env_key", "model", "system", "user", "fast", "timeout", "base",
               "server"}
STEP_FIELDS = {"status", "headers", "json", "text", "hex", "sse", "delay", "drop", "location"}
BODIES = ("json", "text", "hex", "sse")
# what a redirect's target answers: a reply every provider's parser reads as "moved"
MOVED_REPLY = {"choices": [{"message": {"content": "moved"}}], "candidates": [{"content": {"parts": [{"text": "moved"}]}}],
               "id": "msg_moved", "type": "message", "role": "assistant", "model": "moved", "stop_reason": "end_turn",
               "content": [{"type": "text", "text": "moved"}], "usage": {"input_tokens": 1, "output_tokens": 1}}


def _body(step: dict) -> tuple[bytes, str]:
    if "json" in step:
        return json.dumps(step["json"], ensure_ascii=False).encode("utf-8"), "application/json"
    if "text" in step:
        return step["text"].encode("utf-8"), "text/plain; charset=utf-8"
    if "hex" in step:
        return bytes.fromhex(step["hex"]), "application/octet-stream"
    if "sse" in step:
        return "".join(f"event: {e}\ndata: {json.dumps(d, ensure_ascii=False)}\n\n"
                       for e, d in step["sse"]).encode("utf-8"), "text/event-stream"
    return b"", "application/json"


def _parsed(raw: bytes):
    try:
        return json.loads(raw.decode("utf-8"))
    except ValueError:
        return None


class _Fake:
    """A server answering the n-th request to any path but MOVED with the n-th step of the script."""

    def __init__(self, script: list):
        self.script, self.requests, self.moved = script, [], []
        fake = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def _serve(self):
                raw = self.rfile.read(int(self.headers.get("content-length") or 0))
                seen = ["request", self.command, self.path,
                        {h: self.headers[h] for h in HEADERS if self.headers.get(h) is not None}, _parsed(raw)]
                if self.path == MOVED:
                    fake.moved.append(seen)
                    step = {"status": 200, "json": MOVED_REPLY}
                else:
                    fake.requests.append(seen)
                    n = len(fake.requests)
                    step = fake.script[n - 1] if n <= len(fake.script) else {"status": 599, "text": "unscripted"}
                try:
                    if "delay" in step:
                        time.sleep(step["delay"])
                    if step.get("drop"):
                        self.close_connection = True
                        self.connection.shutdown(socket.SHUT_RDWR)
                        return
                    body, kind = _body(step)
                    self.send_response(step["status"])
                    self.send_header("Content-Type", kind)
                    self.send_header("Content-Length", str(len(body)))
                    self.send_header("Connection", "close")
                    if "location" in step:
                        self.send_header("Location", step["location"])
                    for k, v in step.get("headers", {}).items():
                        self.send_header(k, v)
                    self.end_headers()
                    self.wfile.write(body)
                except OSError:  # the client gave up (a timeout): nobody reads the answer
                    pass

            do_POST = do_GET = _serve

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        self.url = f"http://127.0.0.1:{self.server.server_address[1]}"
        threading.Thread(target=self.server.serve_forever, args=(0.02,), daemon=True).start()

    def close(self):
        self.server.shutdown()
        self.server.server_close()


def _retried(step: dict, timeout: float) -> bool:
    """Whether the Anthropic SDK asks again after this answer (`_should_retry`, timeouts and lost connections)."""
    if step.get("drop") or step.get("delay", 0) > timeout:
        return True
    status, hint = step["status"], step.get("headers", {}).get("x-should-retry")
    if 200 <= status < 300:
        return False
    if hint in ("true", "false"):
        return hint == "true"
    return status in (408, 409, 429) or status >= 500


def _requests(case: dict) -> int:
    """How many requests the call makes against its script (a script one short reads as one more)."""
    if case["base"] in ("unreachable", "empty"):
        return 0
    server = case["server"]
    if case["fn"] == "chat":
        refused = bool(server) and server[0].get("status") == 400
        return 2 if refused and case["fast"] and llm.PROVIDERS[case["provider"]].no_think else 1
    retries, timeout = (1, case["timeout"]) if case["fn"] == "anthropic_chat" else (2, 600.0)
    n = 0
    while True:
        if n >= len(server):
            return n + 1
        n += 1
        if n <= retries and _retried(server[n - 1], timeout):
            continue
        return n


def _check(case: dict):
    cid = case["id"]
    if set(case) != CALL_FIELDS:
        raise ValueError(f"{cid}: fields {sorted(set(case) ^ CALL_FIELDS)} are unknown or missing")
    if case["fn"] not in FNS or case["base"] not in BASES:
        raise ValueError(f"{cid}: fn is one of {FNS}, base one of {BASES}")
    anthropic_fn = case["fn"] != "chat"
    if anthropic_fn != (case["provider"] == "anthropic") or case["provider"] not in llm.PROVIDERS:
        raise ValueError(f"{cid}: chat takes a non-Anthropic provider, the Anthropic calls take anthropic")
    if not isinstance(case["key"], str) or (case["env_key"] is not None and not anthropic_fn):
        raise ValueError(f"{cid}: key is a string; env_key is for the Anthropic calls only")
    if case["fn"] == "summary" and (case["system"] is not None or case["timeout"] is not None or case["fast"] is not None):
        raise ValueError(f"{cid}: the summary call takes no system, timeout or fast (its prompt and limits are fixed)")
    if case["fn"] == "chat" and not isinstance(case["fast"], bool):
        raise ValueError(f"{cid}: fast is true or false")
    if case["base"] == "empty" and anthropic_fn:
        raise ValueError(f"{cid}: an empty base override is a chat case")
    timeout = case["timeout"]
    for step in case["server"]:
        if set(step) - STEP_FIELDS or sum(k in step for k in BODIES) > 1:
            raise ValueError(f"{cid}: server step {step!r}: unknown field, or more than one body")
        if not step.get("drop") and type(step.get("status")) is not int:
            raise ValueError(f"{cid}: server step {step!r}: status is an integer")
        if "delay" in step and not (timeout is not None and timeout <= 1 and step["delay"] >= timeout + 0.5):
            raise ValueError(f"{cid}: a delay is a timeout: timeout at most 1 s, the delay 0.5 s past it")
        if "sse" in step and case["fn"] != "summary":
            raise ValueError(f"{cid}: only the summary call streams")
        hint = step.get("headers", {})
        if any(k in hint for k in ("retry-after", "retry-after-ms")) and not _short_wait(hint):
            raise ValueError(f"{cid}: a retry-after header asks at most 0.1 s")
    want = _requests(case)
    if len(case["server"]) != want:
        raise ValueError(f"{cid}: the script has {len(case['server'])} steps, the call makes {want} requests "
                         "(a step that never runs, or a request with no answer)")
    followed = (301, 302, 303) if case["fn"] == "chat" else (301, 302, 303, 307, 308)  # urllib; the SDK's httpx
    if any(s.get("status") in followed for s in case["server"]) != ("departure" in case["tags"]):
        raise ValueError(f"{cid}: a redirect the client follows is tagged departure, and only that")


def _short_wait(headers: dict) -> bool:
    for k, scale in (("retry-after-ms", 1000), ("retry-after", 1)):
        if k in headers:
            try:
                return 0 < float(headers[k]) / scale <= 0.1
            except ValueError:
                return False
    return True


def _category(e: anthropic.APIError) -> list:
    """What `anthropic_error` and `summary._anthropic` tell apart, in their order."""
    if isinstance(e, anthropic.AuthenticationError):
        kind = "auth"
    elif isinstance(e, anthropic.RateLimitError):
        kind = "rate_limit"
    elif isinstance(e, anthropic.APITimeoutError):
        kind = "timeout"
    elif isinstance(e, anthropic.APIStatusError):
        kind = "status"
    elif isinstance(e, anthropic.APIConnectionError):
        kind = "connection"
    else:
        kind = type(e).__name__
    return ["sdk-error", kind, getattr(e, "status_code", None), e.message]


@contextlib.contextmanager
def _watching(sdk: list):
    """`anthropic.Anthropic` as is, its `beta.messages.stream` reporting what `get_final_message` gave or raised."""
    real = anthropic.Anthropic

    def make(*a, **kw):
        client = real(*a, **kw)
        stream = client.beta.messages.stream

        @contextlib.contextmanager
        def watched(**kwargs):
            try:
                with stream(**kwargs) as s:
                    yield SimpleNamespace(get_final_message=lambda: _final(s))
            except anthropic.APIError as e:
                sdk.append(_category(e))
                raise

        def _final(s):
            m = s.get_final_message()
            sdk.append(["message", "".join(b.text for b in m.content if b.type == "text"), m.stop_reason, m.model])
            return m

        client.beta.messages.stream = watched
        return client

    with mock.patch.object(anthropic, "Anthropic", make):
        yield


class _Now(datetime):
    @classmethod
    def now(cls, tz=None):
        return NOW


def _call(case: dict, base: str | None) -> tuple[list, list]:
    sdk: list = []
    fn, key = case["fn"], case["key"]
    try:
        if fn == "chat":
            timeout = 300 if case["timeout"] is None else case["timeout"]
            out = llm.chat(case["provider"], case["system"], case["user"], key, case["model"], timeout, case["fast"])
        elif fn == "anthropic_chat":
            out = llm.anthropic_chat(case["system"], case["user"], key or None, case["model"], case["timeout"])
        else:
            with _watching(sdk):
                out = summary._anthropic(case["user"], key or None, case["model"])
        return ["ok", out], sdk
    except Exception as e:  # what the caller is told
        return ["error", type(e).__name__, str(e)], sdk


def _run(case: dict) -> dict:
    fake = _Fake(case["server"]) if case["base"] in ("fake", "fake//") else None
    root = fake.url if fake else UNREACHABLE
    with tempfile.TemporaryDirectory() as tmp, mock.patch.dict(os.environ), \
            mock.patch.object(usage, "datetime", _Now), \
            mock.patch.object(usage, "time", SimpleNamespace(perf_counter=lambda: 0.0)):
        for name in [k for k in os.environ if k.upper().startswith(KEY_PREFIXES)]:
            del os.environ[name]  # never a real key, never a real provider
        for name in ("HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "XDG_CONFIG_HOME"):
            os.environ[name] = tmp  # nor a profile credential the SDK would find in the user's folders
        os.environ["MT_USAGE_PATH"] = str(Path(tmp) / "usage.jsonl")
        if case["fn"] == "chat":
            p = llm.PROVIDERS[case["provider"]]
            os.environ[p.base_env] = "" if case["base"] == "empty" else (
                f"{root}/{case['provider']}" + ("//" if case["base"] == "fake//" else ""))
        else:
            os.environ["ANTHROPIC_BASE_URL"] = root
            if case["env_key"] is not None:
                os.environ["ANTHROPIC_API_KEY"] = case["env_key"]
        try:
            result, sdk = _call(case, root)
        finally:
            if fake:
                fake.close()
        log = Path(tmp) / "usage.jsonl"
        lines = [json.loads(line) for line in log.read_text(encoding="utf-8").splitlines()] if log.exists() else []
    out = dict(case, requests=fake.requests if fake else [], moved=fake.moved if fake else [], result=result,
               usage=lines)
    if case["fn"] == "summary":
        out["sdk"] = sdk
    return out


def _provider(pid: str) -> dict:
    p = llm.PROVIDERS[pid]
    return {"id": pid, "name": p.name, "env": p.env, "summary_model": p.summary_model, "kind": p.kind,
            "base_env": p.base_env, "base_url": p.base_url, "no_think": p.no_think}


def _get(case: dict) -> dict:
    try:
        return dict(case, out=_provider(case["name"]) if llm.get(case["name"]) else None)
    except RuntimeError as e:
        return dict(case, error=str(e))


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    for kind in KINDS:
        common.by_id(corpus[kind], kind)
    for c in corpus["calls"]:
        _check(c)
    order = [{"id": "order", "names": list(llm.PROVIDERS)}]
    return {"source": "mt/llm.py, mt/summary.py (_anthropic), anthropic " + anthropic.__version__,
            "providers": order + [_get(c) for c in corpus["providers"]],
            "glossary": [dict(c, out=llm.glossary(c["terms"])) for c in corpus["glossary"]],
            "calls": [_run(c) for c in corpus["calls"]]}


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what Python produces now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

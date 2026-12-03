"""Parity tier 2, event replay: fictional Soniox STT server messages from soniox_cases.json run through
`mt.soniox.translate` unchanged, with its socket, usage meter and clock replaced from outside the module (no network),
and every output in order: the events (each as its event-log line, `mt_core::events::LogRecord`), the token times
(`on_tokens`), the speech times (`on_speech`) and the requests to a scripted repair; plus `_tail_span` and
`language_hints` on their own cases."""
import asyncio
import contextlib
import json
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

from golden import common
from mt import soniox

HERE = Path(__file__).resolve().parent
CASES = HERE / "soniox_cases.json"
EXPECTED = HERE / "soniox.json"
KINDS = ("streams", "tail_spans", "hints")
CLOCK = 5000.0  # time.monotonic() inside mt.soniox: the mishear payload's `ms` is then 0
ANSWERS = ({"text"}, {"error"}, {"timeout"})


class _Meter:
    def __init__(self, *_a):
        pass

    def add(self, **_k):
        pass

    def flush(self, *_a):
        pass


class _Socket:
    """The STT connection: takes what the client sends, then gives back the case's messages once the audio ended."""

    def __init__(self, messages: list, out: list):
        self.messages, self.out = messages, out
        self.audio_done = asyncio.Event()

    async def send(self, data):
        if data == "":
            self.audio_done.set()

    async def close(self):
        self.audio_done.set()

    def __aiter__(self):
        return self._replay()

    async def _replay(self):
        await self.audio_done.wait()
        for n, msg in enumerate(self.messages):
            self.out.append(["msg", n])
            yield json.dumps(msg, ensure_ascii=False)


def _line(kind: str, payload) -> str:
    return json.dumps({"t": 0.0, "kind": kind, "text": payload}, ensure_ascii=False)


def _repair(answers: list, out: list):
    """The scripted repair, the answers it has left and how often it was asked past them (translate() swallows the
    repair's exceptions, so _stream checks that count after the run)."""
    left, over = list(answers), [0]

    def repair(before, head, rest, langs, dst):
        out.append(["repair", before, head, rest, list(langs), dst])
        if not left:
            over[0] += 1
            raise RuntimeError("no answer left")
        answer = left.pop(0)
        if "text" in answer:
            return answer["text"]
        if "error" in answer:
            raise RuntimeError(answer["error"])
        raise TimeoutError()  # what asyncio.wait_for raises past MISHEAR_TIMEOUT_S

    return repair, left, over


def _stream(case: dict) -> dict:
    cid = case["id"]
    if not case["messages"]:
        raise ValueError(f"{cid}: a stream with no messages checks nothing")
    t0, answers = case["t0"], case["repair"]
    if t0 is not None and (not isinstance(t0, float) or t0 == 0.0):
        raise ValueError(f"{cid}: t0 is a non-zero float or null (Python takes 0 as not known)")
    for answer in answers or []:
        if set(answer) not in ANSWERS:
            raise ValueError(f"{cid}: unknown repair answer {answer!r}")
    out = []
    ws = _Socket(case["messages"], out)
    repair, left, over = _repair(answers, out) if answers is not None else (None, [], [0])

    async def audio():
        if t0 is not None:
            yield b"\0" * 3200

    @contextlib.asynccontextmanager
    async def connect(*_a, **_k):
        yield ws

    def emit(kind, payload):
        out.append(["event", _line(kind, payload)])

    async def run():
        await soniox.translate(
            audio(), emit, api_key="k", src="auto", dst=case["dst"], translate=case["translate"],
            on_tokens=lambda finals, heard: out.append(["tokens", [list(f) for f in finals], [list(h) for h in heard]]),
            on_speech=lambda spk, a, b: out.append(["speech", spk, a, b]),
            t0=lambda: t0, repair=repair)

    with mock.patch.object(soniox, "connect", connect), \
            mock.patch.object(soniox, "usage", SimpleNamespace(Meter=_Meter)), \
            mock.patch.object(soniox, "time", SimpleNamespace(monotonic=lambda: CLOCK)):
        asyncio.run(run())
    if over[0]:
        raise ValueError(f"{cid}: the repair is asked more often than it has answers")
    if left:
        raise ValueError(f"{cid}: {len(left)} repair answers never asked for")
    return {"id": cid, "translate": case["translate"], "dst": case["dst"], "t0": t0, "repair": answers,
            "messages": case["messages"], "ops": out}


def _tail(case: dict) -> dict:
    toks = [tuple(t) for t in case["toks"]]
    span = soniox._tail_span(toks, case["words"])
    return {"id": case["id"], "words": case["words"], "toks": case["toks"],
            "out": list(span) if span is not None else None}


def _hints(case: dict) -> dict:
    return {"id": case["id"], "src": case["src"], "dst": case["dst"],
            "out": soniox.language_hints(case["src"], case["dst"])}


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    out = {"source": "mt/soniox.py", "streams": [_stream(c) for c in corpus["streams"]],
           "tail_spans": [_tail(c) for c in corpus["tail_spans"]], "hints": [_hints(c) for c in corpus["hints"]]}
    for kind in KINDS:
        common.by_id(out[kind], kind)
    return out


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/soniox.py produces
    now; a stream names its first differing step."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

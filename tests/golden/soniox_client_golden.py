"""Parity tier 3, protocol: `mt.soniox.translate` unchanged against a fake Soniox STT server on 127.0.0.1 that plays a
fictional script (soniox_client_cases.json: after the client's n-th frame, send these messages, close or drop the connection), with its
usage meter and clock replaced from outside the module. Per session one flat list: what the server received (the
Authorization header, each frame, the client's close code), then what the client gave its caller (events as their
event-log line, token times, speech times), the usage meter's flush and the error translate() raised."""
import asyncio
import json
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

from websockets.asyncio.server import serve
from websockets.exceptions import ConnectionClosed

from golden import common
from mt import soniox

HERE = Path(__file__).resolve().parent
CASES = HERE / "soniox_client_cases.json"
EXPECTED = HERE / "soniox_client.json"
KINDS = ("sessions",)
CLOCK = 5000.0  # time.monotonic() inside mt.soniox: the t0 used when none is told
TIMEOUT_S = 10


def pcm(n: int, seed: int) -> bytes:
    """A chunk's bytes: a pattern that changes along the chunk, so a reordered or cut frame shows."""
    return bytes((seed + i) % 251 for i in range(n))


def _frame(data) -> list:
    if isinstance(data, bytes):
        return ["binary", data.hex()]
    return ["json", json.loads(data)] if data else ["text", ""]


def _audio_frames(audio: list) -> tuple[int, bool]:
    """How many frames the client sends with its audio (the configuration, then each item until a failing one or a
    hold), and whether the end of audio follows them."""
    n = 1
    for item in audio:
        if item == "hold" or (isinstance(item, dict) and "fail" in item):
            return n, False
        n += 1
    return n, True


def _ends(step: dict) -> bool:
    return "close" in step or "drop" in step or any(m.get("finished") or m.get("error_code") for m in step.get("send", []))


def _check(case: dict):
    """A script runs the same way every time: each step runs, the session ends, and it ends only once the client sent
    all its audio, so the audio counted does not depend on timing."""
    cid = case["id"]
    for item in case["audio"]:
        if not (item in ("finalize", "hold") or (isinstance(item, dict) and set(item) in ({"pcm", "seed"}, {"fail"}))):
            raise ValueError(f"{cid}: unknown audio item {item!r}")
    if "hold" in case["audio"][:-1]:
        raise ValueError(f"{cid}: audio after a hold is never sent")
    audio, ended = _audio_frames(case["audio"])
    frames = audio + ended
    for step in case["server"]:
        if not 1 <= step["after"] <= frames or set(step) - {"after", "send", "close", "reason", "drop"}:
            raise ValueError(f"{cid}: server step {step!r} never runs (the client sends {frames} frames)")
        if _ends(step) and step["after"] < audio:
            raise ValueError(f"{cid}: server step {step!r} ends the session before the client sent all its audio")
    failing = any(isinstance(i, dict) and "fail" in i for i in case["audio"])
    if failing and any(s["after"] >= audio for s in case["server"]):
        raise ValueError(f"{cid}: a server step races the close the failing audio makes the client send")
    if not (failing or any(_ends(s) for s in case["server"])):
        raise ValueError(f"{cid}: nothing ends the session (no finished, error, close or failing audio)")
    t0 = case["t0"]
    if not (t0 is None or isinstance(t0, float) or (isinstance(t0, dict) and set(t0) == {"ask"})):
        raise ValueError(f"{cid}: t0 is null, a float or {{\"ask\": value}}")


class _Meter:
    def __init__(self, out: list):
        self.out, self.counts = out, {}

    def add(self, **counts):
        for k, v in counts.items():
            self.counts[k] = self.counts.get(k, 0) + v

    def flush(self, error=None):
        self.out.append(["flush", dict(self.counts), error])


def _line(kind: str, payload) -> str:
    return json.dumps({"t": 0.0, "kind": kind, "text": payload}, ensure_ascii=False)


async def _session(case: dict) -> list:
    received, out = [], []

    async def server(ws):
        received.append(["auth", ws.request.headers.get("Authorization")])
        n = 0
        try:
            while True:
                received.append(_frame(await ws.recv()))
                n += 1
                for step in (s for s in case["server"] if s["after"] == n):
                    for msg in step.get("send", []):
                        await ws.send(json.dumps(msg, ensure_ascii=False))
                    if "close" in step:
                        await ws.close(step["close"], step.get("reason", ""))
                        return
                    if "drop" in step:  # the connection is lost: no close frame
                        ws.transport.abort()
                        return
        except ConnectionClosed as e:
            received.append(["close", e.rcvd.code if e.rcvd else None])

    async def audio():
        for item in case["audio"]:
            if item == "finalize":
                yield soniox.FINALIZE
            elif item == "hold":  # the source goes quiet without ending, as a microphone does
                await asyncio.Event().wait()
            elif "fail" in item:
                raise RuntimeError(item["fail"])
            else:
                yield pcm(item["pcm"], item["seed"])

    t0 = case["t0"]
    if isinstance(t0, dict):
        asked = t0["ask"]

        def t0():
            return asked

    meter = _Meter(out)
    async with serve(server, "127.0.0.1", 0) as s:
        port = s.sockets[0].getsockname()[1]
        with mock.patch.object(soniox, "STT_URL", f"ws://127.0.0.1:{port}"), \
                mock.patch.object(soniox, "STT_MODEL", case["model"]), \
                mock.patch.object(soniox, "ENDPOINT_DELAY_MS", case["endpoint_delay_ms"]), \
                mock.patch.object(soniox, "usage", SimpleNamespace(Meter=lambda *_a: meter)), \
                mock.patch.object(soniox, "time", SimpleNamespace(monotonic=lambda: CLOCK)):
            try:
                await asyncio.wait_for(soniox.translate(
                    audio(), lambda kind, payload: out.append(["event", _line(kind, payload)]),
                    api_key=case["key"], src=case["src"], dst=case["dst"], hints=case["hints"], terms=case["terms"],
                    translate=case["translate"], translation_terms=case["translation_terms"], diarize=case["diarize"],
                    on_tokens=lambda finals, heard: out.append(
                        ["tokens", [list(f) for f in finals], [list(h) for h in heard]]),
                    on_speech=lambda spk, a, b: out.append(["speech", spk, a, b]), t0=t0), TIMEOUT_S)
            except asyncio.TimeoutError:
                raise ValueError(f"{case['id']}: the session did not end within {TIMEOUT_S} s") from None
            except Exception as e:  # what the caller is told
                out.append(["error", str(e) or type(e).__name__])
    return received + out


def _case(case: dict) -> dict:
    _check(case)
    return dict(case, ops=asyncio.run(_session(case)))


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    common.by_id(corpus["sessions"], "sessions")
    out = {"source": "mt/soniox.py", "sessions": [_case(c) for c in corpus["sessions"]]}
    return out


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/soniox.py produces
    now, naming its first differing step."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

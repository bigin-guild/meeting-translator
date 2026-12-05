"""Parity tier 3, protocol: `mt.openai_rt.translate` unchanged against a fake OpenAI realtime translation server on
127.0.0.1 that plays a fictional script (openai_rt_cases.json: after the client's n-th frame, send these messages,
close or drop the connection), with `URL` and `TRANSCRIBE_MODEL` patched from outside the module. Per session one flat
list: what the server received (the Authorization header, the request path, each frame, the client's close code),
then what the client gave its caller (events, audio as hex) and the error translate() raised."""
import asyncio
import base64
import json
from pathlib import Path
from unittest import mock

from websockets.asyncio.server import serve
from websockets.exceptions import ConnectionClosed

from golden import common
from mt import openai_rt

HERE = Path(__file__).resolve().parent
CASES = HERE / "openai_rt_cases.json"
EXPECTED = HERE / "openai_rt.json"
KINDS = ("sessions",)
PATH = "/v1/realtime/translations?model=gpt-realtime-translate"
TIMEOUT_S = 10
FIELDS = {"id", "tags", "key", "transcribe_model", "dst", "want_audio", "near_field", "drain_s", "audio", "server"}
STEP_FIELDS = {"after", "send", "close", "reason", "drop"}


def pcm(n: int, seed: int) -> bytes:
    """A chunk's bytes: a pattern that changes along the chunk, so a reordered or cut frame shows."""
    return bytes((seed + i) % 251 for i in range(n))


def server_message(msg: dict) -> dict:
    """A scripted message, its `"audio": {"pcm": n, "seed": s}` written as the base64 `delta` OpenAI sends."""
    audio = msg.get("audio")
    if isinstance(audio, dict):
        rest = {k: v for k, v in msg.items() if k != "audio"}
        return dict(rest, delta=base64.b64encode(pcm(audio["pcm"], audio["seed"])).decode())
    return msg


def _frame(data) -> list:
    if isinstance(data, bytes):
        return ["binary", data.hex()]
    return ["json", json.loads(data)]


def _audio_frames(audio: list) -> tuple[int, bool]:
    """How many frames the client sends with its audio (the session update, then each chunk until a failing one or a
    hold), and whether `session.close` follows them."""
    n = 1
    for item in audio:
        if item == "hold" or (isinstance(item, dict) and "fail" in item):
            return n, False
        n += 1
    return n, True


def _ends(step: dict) -> bool:
    return "close" in step or "drop" in step or any(m.get("type") == "session.closed" for m in step.get("send", []))


def _check(case: dict):
    """A script runs the same way every time: each step runs, the session ends, and it ends only once the client sent
    all its audio, so the frames recorded do not depend on timing."""
    cid = case["id"]
    if set(case) != FIELDS:
        raise ValueError(f"{cid}: fields {sorted(set(case) ^ FIELDS)} are unknown or missing")
    for item in case["audio"]:
        if not (item == "hold" or (isinstance(item, dict) and set(item) in ({"pcm", "seed"}, {"fail"}))):
            raise ValueError(f"{cid}: unknown audio item {item!r}")
    if "hold" in case["audio"][:-1]:
        raise ValueError(f"{cid}: audio after a hold is never sent")
    if not isinstance(case["drain_s"], float):
        raise ValueError(f"{cid}: drain_s is a float")
    audio, ended = _audio_frames(case["audio"])
    frames = audio + ended
    for step in case["server"]:
        # the Rust fake server reads the same script: `after` and `close` compare as JSON integers, `drop` as true
        if (type(step.get("after")) is not int or ("close" in step and type(step["close"]) is not int)
                or step.get("drop", True) is not True):
            raise ValueError(f"{cid}: server step {step!r}: after and close are integers, drop is true")
        if not 1 <= step["after"] <= frames or set(step) - STEP_FIELDS:
            raise ValueError(f"{cid}: server step {step!r} never runs (the client sends {frames} frames)")
        if _ends(step) and step["after"] < audio:
            raise ValueError(f"{cid}: server step {step!r} ends the session before the client sent all its audio")
    failing = any(isinstance(i, dict) and "fail" in i for i in case["audio"])
    if failing and any(s["after"] >= audio for s in case["server"]):
        raise ValueError(f"{cid}: a server step races the close the failing audio makes the client send")
    drains = ended and not any(_ends(s) for s in case["server"])
    if not (failing or drains or any(_ends(s) for s in case["server"])):
        raise ValueError(f"{cid}: nothing ends the session (no session.closed, close, drop, drain or failing audio)")
    if drains and case["drain_s"] > 1.0:
        raise ValueError(f"{cid}: a session that ends by draining keeps drain_s at most 1 s")


async def _session(case: dict) -> list:
    received, out = [], []

    async def server(ws):
        received.append(["auth", ws.request.headers.get("Authorization")])
        received.append(["path", ws.request.path])
        n = 0
        try:
            while True:
                received.append(_frame(await ws.recv()))
                n += 1
                for step in (s for s in case["server"] if s["after"] == n):
                    for msg in step.get("send", []):
                        await ws.send(json.dumps(server_message(msg), ensure_ascii=False))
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
            if item == "hold":  # the source goes quiet without ending, as a microphone does
                await asyncio.Event().wait()
            elif "fail" in item:
                raise RuntimeError(item["fail"])
            else:
                yield pcm(item["pcm"], item["seed"])

    def emit(kind, payload):
        out.append(["event", kind, payload.hex() if isinstance(payload, bytes) else payload])

    async with serve(server, "127.0.0.1", 0) as s:
        port = s.sockets[0].getsockname()[1]
        with mock.patch.object(openai_rt, "URL", f"ws://127.0.0.1:{port}{PATH}"), \
                mock.patch.object(openai_rt, "TRANSCRIBE_MODEL", case["transcribe_model"]):
            try:
                await asyncio.wait_for(openai_rt.translate(
                    audio(), emit, api_key=case["key"], dst=case["dst"], want_audio=case["want_audio"],
                    near_field=case["near_field"], drain_s=case["drain_s"]), TIMEOUT_S)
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
    return {"source": "mt/openai_rt.py", "sessions": [_case(c) for c in corpus["sessions"]]}


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/openai_rt.py produces
    now, naming its first differing step."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

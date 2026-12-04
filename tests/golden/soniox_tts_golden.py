"""Parity tier 3, protocol: `mt.soniox._TTS` unchanged against a fake Soniox TTS server on 127.0.0.1 that plays a
fictional script (soniox_tts_cases.json: on connection c, after its n-th frame, send these messages, close or drop
it), driven by the case's steps (start, a keeper tick, say, close) with its clock, usage meter and keeper sleep
replaced from outside the module. Per session one flat list: what the server received on each connection in turn
(the Authorization header, each frame, the client's close code), then what the client gave its caller in order
(events, what say() returned or raised, the usage meter's flush)."""
import asyncio
import base64
import json
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

from websockets.asyncio.server import serve
from websockets.exceptions import ConnectionClosed

from golden import common
from mt import soniox

HERE = Path(__file__).resolve().parent
CASES = HERE / "soniox_tts_cases.json"
EXPECTED = HERE / "soniox_tts.json"
KINDS = ("sessions",)
CLOCK = 5000.0  # time.monotonic() inside mt.soniox until a step moves it
TIMEOUT_S = 10
STEP_FIELDS = {
    "start": set(),
    "tick": set(),
    "say": {"text", "voice", "language", "speed"},
    "close": set(),
}


def pcm(n: int, seed: int) -> bytes:
    return bytes((seed + i) % 251 for i in range(n))


def server_message(msg: dict) -> dict:
    """A scripted message, its `"audio": {"pcm": n, "seed": s}` written as Soniox's base64."""
    audio = msg.get("audio")
    if isinstance(audio, dict):
        return dict(msg, audio=base64.b64encode(pcm(audio["pcm"], audio["seed"])).decode())
    return msg


def _frame(conn: int, data) -> list:
    if isinstance(data, bytes):
        return ["binary", conn, data.hex()]
    try:
        return ["json", conn, json.loads(data)]
    except ValueError:
        return ["text", conn, data]


def _stops(step: dict) -> bool:
    return any(m.get("terminated") or m.get("error_code") for m in step.get("send", []))


def _check(case: dict):
    """A script runs the same way every time: the steps are known, the keeper ticks only while it runs, the session
    ends with close, and the server closes or drops a connection only while the client waits for a stream's answer."""
    cid = case["id"]
    started = closed = False
    for step in case["steps"]:
        do = step.get("do")
        if do not in STEP_FIELDS or set(step) - {"do", "clock"} != STEP_FIELDS[do]:
            raise ValueError(f"{cid}: unknown step {step!r}")
        if closed:
            raise ValueError(f"{cid}: a step after close")
        if "clock" in step and not isinstance(step["clock"], float):
            raise ValueError(f"{cid}: a clock is a float")
        if do == "say" and not isinstance(step["speed"], float):
            raise ValueError(f"{cid}: a speed is a float")
        if do == "start":
            if started:
                raise ValueError(f"{cid}: started twice")
            started = True
        if do == "tick" and not started:
            raise ValueError(f"{cid}: a tick before start")
        closed = do == "close"
    if not closed:
        raise ValueError(f"{cid}: the session does not end with close")
    for step in case["server"]:
        if set(step) - {"conn", "after", "send", "close", "reason", "drop"} or step.get("after", 0) < 1 \
                or step.get("conn", 0) < 1:
            raise ValueError(f"{cid}: unknown server step {step!r}")
        if "close" in step and type(step["close"]) is not int or "reason" in step and "close" not in step:
            raise ValueError(f"{cid}: server step {step!r}: close is an int code, a reason goes with a close")
        if step.get("drop", True) is not True:
            raise ValueError(f"{cid}: server step {step!r}: drop is only ever true")
        if ("close" in step or "drop" in step) and _stops(step):
            raise ValueError(f"{cid}: server step {step!r} answers a stream and closes, so the close races the next step")


class _Meter:
    def __init__(self, out: list):
        self.out, self.counts = out, {}

    def add(self, **counts):
        for k, v in counts.items():
            self.counts[k] = self.counts.get(k, 0) + v

    def flush(self, error=None):
        self.out.append(["flush", dict(self.counts), error])


class _Keeper:
    """asyncio for mt.soniox with sleep() parked until the driver ticks, so the keeper runs one round per tick."""

    def __init__(self):
        self.asleep, self.wake = asyncio.Event(), asyncio.Event()

    def __getattr__(self, name):
        return getattr(asyncio, name)

    async def sleep(self, _seconds):
        self.asleep.set()
        await self.wake.wait()
        self.wake.clear()


async def _session(case: dict) -> list:
    received, out, problems = {}, [], []
    conns = 0

    async def server(ws):
        nonlocal conns
        conns += 1
        conn = conns
        log = received.setdefault(conn, [])
        log.append(["auth", conn, ws.request.headers.get("Authorization")])
        n = 0
        try:
            while True:
                data = await ws.recv()
                log.append(_frame(conn, data))
                n += 1
                for step in (s for s in case["server"] if s["conn"] == conn and s["after"] == n):
                    for msg in step.get("send", []):
                        await ws.send(json.dumps(server_message(msg), ensure_ascii=False))
                    if "close" in step or "drop" in step:
                        frame = log[-1]
                        if not (frame[0] == "json" and isinstance(frame[2], dict) and frame[2].get("text_end")):
                            problems.append(f"server step {step!r} closes while the client waits for nothing")
                    if "close" in step:
                        await ws.close(step["close"], step.get("reason", ""))
                        return
                    if "drop" in step:
                        ws.transport.abort()
                        return
        except ConnectionClosed as e:
            log.append(["close", conn, e.rcvd.code if e.rcvd else None])

    def emit(kind, payload):
        out.append(["event", kind, payload.hex() if isinstance(payload, bytes) else payload])

    clock = [CLOCK]
    keeper = _Keeper()
    live = soniox.Live()

    async def parked():
        """Until the keeper sleeps again (one round done), or its task ended."""
        sleeping = asyncio.ensure_future(keeper.asleep.wait())
        await asyncio.wait({sleeping, tts.keeper}, timeout=TIMEOUT_S, return_when=asyncio.FIRST_COMPLETED)
        sleeping.cancel()
        if not keeper.asleep.is_set():
            raise ValueError(f"{case['id']}: the keeper did not finish its round")

    async with serve(server, "127.0.0.1", 0) as s:
        port = s.sockets[0].getsockname()[1]
        with mock.patch.object(soniox, "TTS_URL", f"ws://127.0.0.1:{port}"), \
                mock.patch.object(soniox, "TTS_MODEL", case["model"]), \
                mock.patch.object(soniox, "usage", SimpleNamespace(Meter=lambda *_a: _Meter(out))), \
                mock.patch.object(soniox, "time", SimpleNamespace(monotonic=lambda: clock[0])), \
                mock.patch.object(soniox, "asyncio", keeper):
            tts = soniox._TTS(emit, case["key"], case["language"], case["voice"], live)
            for step in case["steps"]:
                clock[0] = step.get("clock", clock[0])
                if step["do"] == "start":
                    keeper.asleep.clear()
                    tts.start()
                    await parked()
                elif step["do"] == "tick":
                    keeper.asleep.clear()
                    keeper.wake.set()
                    await parked()
                elif step["do"] == "say":
                    live.tts_speed = step["speed"]
                    try:
                        said = await asyncio.wait_for(tts.say(step["text"], step["voice"], step["language"]), TIMEOUT_S)
                        out.append(["said", said])
                    except asyncio.TimeoutError:
                        raise ValueError(f"{case['id']}: say did not end within {TIMEOUT_S} s") from None
                    except RuntimeError as e:
                        out.append(["raised", str(e)])
                else:
                    await asyncio.wait_for(tts.close(), TIMEOUT_S)
        await asyncio.sleep(0.05)  # the server's record of the client's close
    if problems:
        raise ValueError(f"{case['id']}: " + "; ".join(problems))
    return [op for conn in sorted(received) for op in received[conn]] + out


def _case(case: dict) -> dict:
    _check(case)
    return dict(case, ops=asyncio.run(_session(case)))


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    common.by_id(corpus["sessions"], "sessions")
    return {"source": "mt/soniox.py", "sessions": [_case(c) for c in corpus["sessions"]]}


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/soniox.py produces
    now, naming its first differing step."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

"""Parity tiers 2 and 3: `mt.soniox.speak()` unchanged on one connection, against a fake Soniox STT server that plays a
fictional script (soniox_speak_cases.json: once the client sent n audio frames and the fake TTS server answered k
streams, send these messages) and a fake Soniox TTS server that reads every stream (or answers the k-th with an
error), with a fake pitch source (`mt.pitch` replaced from outside the module) giving each speaker's and each
sentence's gender from the case. Per session one flat list: the STT configuration, what the TTS server received on
each connection, the events of the STT side in order, the events of the voice (tts_start, audio length, tts_end,
voice_pick, error) in order, and how speak() ended. The two event lists are kept apart: which side emits first
depends on timing, the order within each does not. Also `_Feed` and `_Gate`, driven by scripts."""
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
CASES = HERE / "soniox_speak_cases.json"
EXPECTED = HERE / "soniox_speak.json"
KINDS = ("sessions", "feeds", "gates")
CHUNK = 640  # bytes of silence per audio frame: 20 ms at 16 kHz
EVERY_S = 0.02
TAIL = 10  # frames sent after the script's last step, before the audio ends
AUDIO_B64 = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"  # 75 zero bytes
TIMEOUT_S = 15
STEP_TIMEOUT_S = 10  # all steps, well within TIMEOUT_S, so a step that never comes is named
VOICE_KINDS = ("tts_start", "audio", "tts_end", "voice_pick", "error")
CASE_FIELDS = {"id", "tags", "src", "dst", "voice", "diarize", "translate", "live", "pitch", "stt", "tts_errors"}
LIVE_FIELDS = {"voice", "tts_speed", "speak_same", "voice_per_speaker", "voice_by_gender"}
STEP_FIELDS = {"after", "after_said", "send"}
TTS_ERROR = {"error_code": 400, "error_type": "invalid_request", "error_message": "fictional failure"}


def _check(case: dict):
    cid = case.get("id")
    unknown = set(case) - CASE_FIELDS
    missing = {"id", "tags", "src", "dst", "voice", "live", "stt"} - set(case)
    if unknown or missing:
        raise ValueError(f"{cid}: unknown session fields {sorted(unknown)}, missing {sorted(missing)}")
    if set(case["live"]) - LIVE_FIELDS:
        raise ValueError(f"{cid}: unknown live fields {sorted(set(case['live']) - LIVE_FIELDS)}")
    if "tts_speed" in case["live"] and not isinstance(case["live"]["tts_speed"], float):
        raise ValueError(f"{cid}: tts_speed is a float")
    if not case["stt"]:
        raise ValueError(f"{cid}: a session with no STT step checks nothing")
    for step in case["stt"]:
        if set(step) - STEP_FIELDS:
            raise ValueError(f"{cid}: STT step {step!r}: unknown fields {sorted(set(step) - STEP_FIELDS)}")
        if "send" not in step:
            raise ValueError(f"{cid}: STT step {step!r} without send")
        if not isinstance(step.get("after", 0), int) or not isinstance(step.get("after_said", 0), int):
            raise ValueError(f"{cid}: STT step {step!r}: after and after_said count, they are ints")
    if any(type(k) is not int or k < 1 for k in case.get("tts_errors", [])):
        raise ValueError(f"{cid}: tts_errors are stream numbers from 1")
    spec = case.get("pitch", {})
    if set(spec) - {"speakers", "sentences"}:
        raise ValueError(f"{cid}: unknown pitch fields {sorted(set(spec) - {'speakers', 'sentences'})}")
    for spk, s in spec.get("speakers", {}).items():
        hz = s.get("hz")
        if set(s) - {"gender", "hz", "settled"} or not isinstance(hz, list) or not hz \
                or any(type(h) is not int for h in hz) or type(s.get("settled", False)) is not bool:
            raise ValueError(f"{cid}: pitch speaker {spk}: gender, a list of int hz, a bool settled")
    for s in spec.get("sentences", []):
        if set(s) != {"start_ms", "gender", "hz", "frames"}:
            raise ValueError(f"{cid}: pitch sentence {s!r}: start_ms, gender, hz, frames")


def fake_pitch(spec: dict) -> SimpleNamespace:
    """`mt.pitch` as the case tells it: a speaker's verdict is known from their first measured word, their hz moves
    through the case's list with each word, flush() measures nothing more; a sentence's gender is looked up by the
    start of its span."""
    speakers, sentences = spec.get("speakers", {}), spec.get("sentences", [])

    class Tape:
        rate = 16000

        def __init__(self):
            self.total = 0

        def write(self, chunk: bytes):
            self.total += len(chunk) // 2

        def get(self, start_ms, end_ms):
            return start_ms, end_ms

    class Genders:
        def __init__(self, _tape):
            self.n = {}

        def speech(self, speaker, _start_ms, _end_ms):
            self.n[speaker] = self.n.get(speaker, 0) + 1
            return [speaker]

        def flush(self):
            return []

        def gender(self, speaker):
            return speakers.get(speaker, {}).get("gender") if speaker and self.n.get(speaker) else None

        def settled(self, speaker):
            return bool(speaker) and self.gender(speaker) is not None and speakers[speaker].get("settled", False)

        def stats(self, speaker):
            k = self.n.get(speaker, 0)
            hz = speakers.get(speaker, {}).get("hz") or [None]
            return {"speaker": speaker, "hz": hz[min(k, len(hz)) - 1] if k else None, "frames": k,
                    "gender": self.gender(speaker)}

    def sentence_gender(span):
        for s in sentences:
            if s["start_ms"] == span[0]:
                return s["gender"], s["hz"], s["frames"]
        return None, None, 0

    return SimpleNamespace(Tape=Tape, Genders=Genders, sentence_gender=sentence_gender)


class _NoMeter:
    def add(self, **_counts):
        pass

    def flush(self, _error=None):
        pass


async def _session(case: dict) -> list:
    cid = case["id"]
    config, tts_log, stt_events, voice_events, problems = [], {}, [], [], []
    frames, answered = [0], [0]
    done = asyncio.Event()
    deadline = asyncio.get_running_loop().time() + STEP_TIMEOUT_S  # for every step, by the clock

    async def until(cond, step):
        while asyncio.get_running_loop().time() < deadline:
            if cond():
                return True
            await asyncio.sleep(0.005)
        problems.append(f"STT step {step!r} never came")
        return False

    async def stt(ws):
        config.append(["stt", "config", json.loads(await ws.recv())])

        async def play():
            try:
                for step in case["stt"]:
                    if not await until(lambda: frames[0] >= step.get("after", 0)
                                       and answered[0] >= step.get("after_said", 0), step):
                        return
                    for msg in step["send"]:
                        await ws.send(json.dumps(msg, ensure_ascii=False))
            finally:
                done.set()
        player = asyncio.create_task(play())
        try:
            async for msg in ws:
                if msg == "":
                    break
                if isinstance(msg, bytes):
                    frames[0] += 1
            await player
            await ws.send(json.dumps({"tokens": [], "finished": True}))
        except ConnectionClosed:
            pass
        finally:
            player.cancel()

    async def tts(ws):
        conn = len(tts_log) + 1
        log = tts_log.setdefault(conn, [])
        try:
            while True:
                cfg = json.loads(await ws.recv())
                log.append(["tts", conn, cfg])
                if cfg.get("keep_alive"):
                    continue
                log.append(["tts", conn, json.loads(await ws.recv())])
                sid = cfg["stream_id"]
                if answered[0] + 1 in case.get("tts_errors", []):
                    await ws.send(json.dumps({"stream_id": sid, **TTS_ERROR}))
                else:
                    await ws.send(json.dumps({"stream_id": sid, "audio": AUDIO_B64}))
                    await ws.send(json.dumps({"stream_id": sid, "terminated": True}))
                answered[0] += 1
        except ConnectionClosed:
            return

    async def audio_in():
        while not done.is_set():
            yield b"\0" * CHUNK
            await asyncio.sleep(EVERY_S)
        for _ in range(TAIL):
            yield b"\0" * CHUNK
            await asyncio.sleep(EVERY_S)

    def emit(kind, payload):
        if kind == "audio":
            voice_events.append(["voice", kind, len(payload)])
        elif kind in VOICE_KINDS:
            voice_events.append(["voice", kind, payload])
        else:
            stt_events.append(["event", kind, payload])

    live = soniox.Live(**case["live"])
    async with serve(stt, "127.0.0.1", 0) as s1, serve(tts, "127.0.0.1", 0) as s2:
        with mock.patch.object(soniox, "STT_URL", f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"), \
                mock.patch.object(soniox, "TTS_URL", f"ws://127.0.0.1:{s2.sockets[0].getsockname()[1]}"), \
                mock.patch.object(soniox, "usage", SimpleNamespace(Meter=lambda *_a: _NoMeter())), \
                mock.patch.object(soniox, "pitch", fake_pitch(case.get("pitch", {}))):
            try:
                await asyncio.wait_for(soniox.speak(
                    audio_in(), emit, api_key="test-key", src=case["src"], dst=case["dst"], voice=case["voice"],
                    live=live, diarize=case.get("diarize", False), translate=case.get("translate", True)), TIMEOUT_S)
                result = None
            except asyncio.TimeoutError:
                raise ValueError(f"{cid}: speak() did not end within {TIMEOUT_S} s") from None
            except Exception as e:
                result = str(e) or type(e).__name__
        await asyncio.sleep(0.05)
    if problems:
        raise ValueError(f"{cid}: " + "; ".join(problems))
    tts = [op for conn in sorted(tts_log) for op in tts_log[conn]]
    return config + tts + stt_events + voice_events + [["result", result]]


def _feed(case: dict) -> list:
    """`_Feed`: t0 after each put (on the case's clock), then what chunks() yields up to the end."""
    if not case["ops"] or case["ops"][-1].get("put", 0) is not None:
        raise ValueError(f"{case['id']}: a feed script ends with a put of null")
    clock, out = [0.0], []
    with mock.patch.object(soniox, "time", SimpleNamespace(monotonic=lambda: clock[0])):
        f = soniox._Feed()
        for op in case["ops"]:
            if set(op) - {"put", "clock"} or "put" not in op:
                raise ValueError(f"{case['id']}: unknown feed op {op!r}")
            clock[0] = op.get("clock", clock[0])
            p = op["put"]
            f.put(soniox.FINALIZE if p == "finalize" else None if p is None else b"\0" * p)
            out.append(["t0", f.t0])

    async def drain():
        return [c async for c in f.chunks()]
    chunks = asyncio.run(drain())
    return out + [["chunks", ["finalize" if c is soniox.FINALIZE else len(c) for c in chunks]]]


def _gate(case: dict) -> list:
    """`_Gate`: what each of two wrapped callbacks got, in order, with each release marked."""
    out = []
    g = soniox._Gate(case["open"])
    fns = {name: g.wrap(lambda *a, name=name: out.append(["got", name, *a])) for name in ("a", "b")}
    for op in case["ops"]:
        if op[:1] == ["call"] and op[1:2] and op[1] in fns:
            fns[op[1]](*op[2:])
        elif op == ["release"]:
            out.append(["release"])
            g.release()
        else:
            raise ValueError(f"{case['id']}: unknown gate op {op!r}")
    return out


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    for kind in KINDS:
        common.by_id(corpus[kind], kind)
    sessions = []
    for case in corpus["sessions"]:
        _check(case)
        sessions.append(dict(case, ops=asyncio.run(_session(case))))
    return {"source": "mt/soniox.py",
            "sessions": sessions,
            "feeds": [dict(c, out=_feed(c)) for c in corpus["feeds"]],
            "gates": [dict(c, out=_gate(c)) for c in corpus["gates"]]}


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/soniox.py produces
    now, naming its first differing step."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

"""Parity tier 3: `mt.soniox.speak()` unchanged while the languages change (`_Relay`) and lines are read again
(`_replay`, `Live.replayers`), and `replay_once` after it, against fake Soniox STT and TTS servers on 127.0.0.1.

A session (soniox_relay_cases.json) gives one STT script per connection, in the order the connections open (a step:
once this connection got n audio frames, the fake TTS server answered k streams and, with `finalized`, the client
finalized this connection, wait `wait_ms`, then send these messages); the language switches and the lines read again,
each at an audio frame (and once k streams were answered); the TTS streams answered with an error or dropped after
their audio; and the `replay_once` calls made after speak() ended. Per session one flat list: each STT connection's
configuration and what it got (audio frames, finalize messages), what the TTS server received on each connection,
the STT side's events in order (with each word the fake pitch source measured, `speech`), the voice's events in
order (tts_start, audio length, tts_end, voice_pick, error, replayed; then the replay_once calls'), and how speak()
ended. The fake pitch source is soniox_speak_golden's."""
import asyncio
import json
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

from websockets.asyncio.server import serve
from websockets.exceptions import ConnectionClosed

from golden import common
from golden.soniox_speak_golden import AUDIO_B64, CHUNK, EVERY_S, LIVE_FIELDS, TAIL, TTS_ERROR, _NoMeter, fake_pitch
from mt import soniox

HERE = Path(__file__).resolve().parent
CASES = HERE / "soniox_relay_cases.json"
EXPECTED = HERE / "soniox_relay.json"
KINDS = ("sessions",)
TIMEOUT_S = 20
STEP_TIMEOUT_S = 15  # all steps, within TIMEOUT_S, so a step that never comes is named
VOICE_KINDS = ("tts_start", "audio", "tts_end", "voice_pick", "error", "replayed")
CASE_FIELDS = {"id", "tags", "src", "dst", "voice", "diarize", "live", "pitch", "stt", "switches", "replays",
               "tts_errors", "tts_drops", "once"}
STEP_FIELDS = {"after", "after_said", "finalized", "wait_ms", "send"}
SWITCH_FIELDS = {"at", "after_said", "langs"}
REPLAY_FIELDS = {"at", "after_said", "text", "lang", "token"}
ONCE_FIELDS = {"voice", "text", "lang", "token", "live"}


def _ints(cid: str, what: str, d: dict, *keys: str):
    if any(type(d.get(k, 0)) is not int for k in keys):
        raise ValueError(f"{cid}: {what} {d!r}: {', '.join(keys)} are ints")


def _fields(cid: str, what: str, d: dict, allowed: set, required: set):
    unknown, missing = set(d) - allowed, required - set(d)
    if unknown or missing:
        raise ValueError(f"{cid}: {what}: unknown fields {sorted(unknown)}, missing {sorted(missing)}")


def _token(cid: str, t):
    if not (isinstance(t, list) and len(t) == 3 and type(t[0]) is int and type(t[1]) is int
            and isinstance(t[2], str)):
        raise ValueError(f"{cid}: token {t!r} is [count, entry id, language]")


def _check(case: dict):
    cid = case.get("id")
    _fields(cid, "session", case, CASE_FIELDS, {"id", "tags", "src", "dst", "voice", "live", "stt"})
    if set(case["live"]) - LIVE_FIELDS:
        raise ValueError(f"{cid}: unknown live fields {sorted(set(case['live']) - LIVE_FIELDS)}")
    if not case["stt"] or not all(isinstance(conn, list) and conn for conn in case["stt"]):
        raise ValueError(f"{cid}: stt is one non-empty list of steps per connection")
    for conn in case["stt"]:
        for step in conn:
            _fields(cid, f"STT step {step!r}", step, STEP_FIELDS, {"send"})
            _ints(cid, "STT step", step, "after", "after_said", "wait_ms")
            if type(step.get("finalized", False)) is not bool:
                raise ValueError(f"{cid}: STT step {step!r}: finalized is a bool")
    for sw in case.get("switches", []):
        _fields(cid, "switch", sw, SWITCH_FIELDS, {"at", "langs"})
        _ints(cid, "switch", sw, "at", "after_said")
        if not (isinstance(sw["langs"], list) and len(sw["langs"]) == 2):
            raise ValueError(f"{cid}: switch {sw!r}: langs is [source, target]")
    for r in case.get("replays", []):
        _fields(cid, "replay", r, REPLAY_FIELDS, {"at", "text", "lang", "token"})
        _ints(cid, "replay", r, "at", "after_said")
        _token(cid, r["token"])
    for o in case.get("once", []):
        _fields(cid, "once", o, ONCE_FIELDS, {"voice", "text", "lang", "token"})
        _token(cid, o["token"])
        if set(o.get("live", {})) - LIVE_FIELDS:
            raise ValueError(f"{cid}: once: unknown live fields {sorted(set(o['live']) - LIVE_FIELDS)}")
    for key in ("tts_errors", "tts_drops"):
        if any(type(k) is not int or k < 1 for k in case.get(key, [])):
            raise ValueError(f"{cid}: {key} are stream numbers from 1")


async def _session(case: dict) -> list:
    cid = case["id"]
    conns, tts_log, stt_events, voice_events, problems = [], {}, [], [], []
    answered = [0]
    finished = [0]  # STT scripts played to the end
    deadline = asyncio.get_running_loop().time() + STEP_TIMEOUT_S

    async def until(cond, step):
        while asyncio.get_running_loop().time() < deadline:
            if cond():
                return True
            await asyncio.sleep(0.005)
        problems.append(f"STT step {step!r} never came")
        return False

    async def stt(ws):
        k = len(conns)
        me = {"config": None, "frames": 0, "finalized": 0}
        conns.append(me)
        me["config"] = json.loads(await ws.recv())
        script = case["stt"][k] if k < len(case["stt"]) else []
        if k >= len(case["stt"]):
            problems.append(f"STT connection {k + 1} has no script")

        async def play():
            try:
                for step in script:
                    if not await until(lambda: me["frames"] >= step.get("after", 0)
                                       and answered[0] >= step.get("after_said", 0)
                                       and (me["finalized"] or not step.get("finalized")), step):
                        return
                    await asyncio.sleep(step.get("wait_ms", 0) / 1000)
                    for msg in step["send"]:
                        await ws.send(json.dumps(msg, ensure_ascii=False))
            finally:
                finished[0] += 1
        player = asyncio.create_task(play())
        try:
            async for msg in ws:
                if msg == "":
                    break
                if isinstance(msg, bytes):
                    me["frames"] += 1
                elif json.loads(msg).get("type") == "finalize":
                    me["finalized"] += 1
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
                n = answered[0] + 1
                if n in case.get("tts_errors", []):
                    await ws.send(json.dumps({"stream_id": sid, **TTS_ERROR}))
                elif n in case.get("tts_drops", []):
                    await ws.send(json.dumps({"stream_id": sid, "audio": AUDIO_B64}))
                    answered[0] += 1
                    await ws.close()
                    return
                else:
                    await ws.send(json.dumps({"stream_id": sid, "audio": AUDIO_B64}))
                    await ws.send(json.dumps({"stream_id": sid, "terminated": True}))
                answered[0] += 1
        except ConnectionClosed:
            return

    live = soniox.Live(**case["live"])
    switches = [dict(s) for s in case.get("switches", [])]
    replays = [dict(r) for r in case.get("replays", [])]

    # where each connection's audio starts (frame), and whether that frame is fixed by the script or by timing
    starts, fixed, sent = [0], [True], [0]

    def due(at: dict, i: int) -> bool:
        return not at.get("done") and i >= at["at"] and answered[0] >= at.get("after_said", 0)

    async def audio_in():
        i, langs = 0, (case["src"], case["dst"])
        while finished[0] < len(case["stt"]) and not problems:
            for sw in switches:
                if due(sw, i):
                    sw["done"] = True
                    live.langs = tuple(sw["langs"])
                    if live.langs != langs:
                        langs = live.langs
                        starts.append(i)
                        fixed.append("after_said" not in sw)
            for r in replays:
                if due(r, i):
                    r["done"] = True
                    if live.replayers:
                        live.replayers[-1](r["text"], r["lang"], r["token"])
                    else:
                        problems.append(f"no replayer for {r!r}")
            yield b"\0" * CHUNK
            await asyncio.sleep(EVERY_S)
            i += 1
        for _ in range(TAIL):
            yield b"\0" * CHUNK
            await asyncio.sleep(EVERY_S)
            i += 1
        sent[0] = i

    def emit(kind, payload):
        if kind == "audio":
            voice_events.append(["voice", kind, len(payload)])
        elif kind in VOICE_KINDS:
            voice_events.append(["voice", kind, payload])
        else:
            stt_events.append(["event", kind, payload])

    pitch = fake_pitch(case.get("pitch", {}))

    class Genders(pitch.Genders):
        def speech(self, speaker, start_ms, end_ms):
            stt_events.append(["speech", speaker, start_ms, end_ms])
            return super().speech(speaker, start_ms, end_ms)
    pitch.Genders = Genders

    async with serve(stt, "127.0.0.1", 0) as s1, serve(tts, "127.0.0.1", 0) as s2:
        with mock.patch.object(soniox, "STT_URL", f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"), \
                mock.patch.object(soniox, "TTS_URL", f"ws://127.0.0.1:{s2.sockets[0].getsockname()[1]}"), \
                mock.patch.object(soniox, "usage", SimpleNamespace(Meter=lambda *_a: _NoMeter())), \
                mock.patch.object(soniox, "pitch", pitch):
            try:
                await asyncio.wait_for(soniox.speak(
                    audio_in(), emit, api_key="test-key", src=case["src"], dst=case["dst"], voice=case["voice"],
                    live=live, diarize=case.get("diarize", False)), TIMEOUT_S)
                result = None
            except asyncio.TimeoutError:
                raise ValueError(f"{cid}: speak() did not end within {TIMEOUT_S} s") from None
            except Exception as e:
                result = str(e) or type(e).__name__
            if live.replayers:
                problems.append("a replayer is left after speak() ended")
            for o in case.get("once", []):
                for k, v in o.get("live", {}).items():
                    setattr(live, k, v)
                await asyncio.wait_for(soniox.replay_once(emit, "test-key", o["voice"], live, o["text"], o["lang"],
                                                          o["token"]), TIMEOUT_S)
        await asyncio.sleep(0.05)
    if len(conns) != len(case["stt"]):
        problems.append(f"{len(conns)} STT connections, the script has {len(case['stt'])}")
    if problems:
        raise ValueError(f"{cid}: " + "; ".join(problems))
    ends = starts[1:] + [sent[0]]
    stt_ops = []
    for k, c in enumerate(conns):
        if c["frames"] != ends[k] - starts[k]:
            problems.append(f"STT connection {k + 1} got {c['frames']} frames, not {ends[k] - starts[k]}")
        # a count that rests on when a stream was answered or when the script ended is checked, not recorded
        frames = c["frames"] if k + 1 < len(conns) and fixed[k] and fixed[k + 1] else "checked"
        stt_ops += [["stt", k + 1, "config", c["config"]],
                    ["stt", k + 1, "got", {"frames": frames, "finalized": c["finalized"]}]]
    if problems:
        raise ValueError(f"{cid}: " + "; ".join(problems))
    tts = [op for conn in sorted(tts_log) for op in tts_log[conn]]
    # as the golden file holds it: `target`'s pair is a tuple in Python, a list in JSON
    return json.loads(json.dumps(stt_ops + tts + stt_events + voice_events + [["result", result]]))


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    common.by_id(corpus["sessions"], "sessions")
    sessions = []
    for case in corpus["sessions"]:
        _check(case)
        sessions.append(dict(case, ops=asyncio.run(_session(case))))
    return {"source": "mt/soniox.py", "sessions": sessions}


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/soniox.py produces
    now, naming its first differing step."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

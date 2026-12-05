"""Parity tier 3, protocol: `main.py listen|speak --file` unchanged, run as a process the way tests/mock_test.py runs it,
against a fake Soniox STT server on 127.0.0.1 that plays a fictional script (cli_cases.json: once the client sent more
than n bytes of audio, send these messages; `finished` when the audio ends) and a fake Soniox TTS server that answers
every stream with 200 ms of PCM. The input WAV is written from the case. Per session: the Authorization header and
the STT configuration, the bytes of audio sent, what the TTS server was asked to read, the caption lines printed, the
JSONL log as [kind, text] (its `audio_start` lines counted apart: where they fall depends on timing), the saved WAV's
format and length, and the exit code.

A session with `"engine": "openai"` runs `--engine openai` against a fake OpenAI realtime server instead, which plays
its script (`stt`) once more than n bytes of decoded audio came and answers `session.close` with `session.closed`; a
`delta` of "<pcm_200ms>" is sent as 200 ms of PCM. It records the request path and the `session.update` in place of
the STT configuration and the TTS streams."""
import asyncio
import base64
import json
import os
import shutil
import subprocess
import sys
import tempfile
import wave
from pathlib import Path

from websockets.asyncio.server import serve

from golden import common

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
CASES = HERE / "cli_cases.json"
EXPECTED = HERE / "cli.json"
KINDS = ("sessions",)
PCM_200MS = b"\x01\x00" * 4800  # what the fake TTS server reads every stream as: 200 ms at 24 kHz
TIMEOUT_S = 60
CASE_FIELDS = {"id", "tags", "engine", "cmd", "args", "wav", "stt"}
OPTIONAL_FIELDS = {"tags", "engine"}
ENGINES = ("soniox", "openai")
PCM_MARK = "<pcm_200ms>"  # an OpenAI audio delta the harness fills with PCM_200MS
WAV_FIELDS = {"rate", "channels", "frames", "frame"}
STEP_FIELDS = {"after_bytes", "send"}
# The harness gives these; a case giving them too would test the harness, not the CLI.
HARNESS_ARGS = {"--file", "--log", "--save-wav", "--out", "--engine"}
# Settings of the developer's environment that would change what is sent.
CLEARED_ENV = ("SONIOX_STT_MODEL", "SONIOX_TTS_MODEL", "SONIOX_ENDPOINT_DELAY_MS", "OPENAI_RT_TRANSCRIBE_MODEL")
RT_PATH = "/v1/realtime/translations?model=gpt-realtime-translate"
CLEAR = "\r\x1b[2K"  # mt.text.Display wipes its live line with this before a permanent line


def _check(case: dict):
    cid = case.get("id")
    unknown, missing = set(case) - CASE_FIELDS, CASE_FIELDS - OPTIONAL_FIELDS - set(case)
    if unknown or missing:
        raise ValueError(f"{cid}: unknown session fields {sorted(unknown)}, missing {sorted(missing)}")
    if engine(case) not in ENGINES:
        raise ValueError(f"{cid}: engine is soniox or openai")
    if case["cmd"] not in ("listen", "speak"):
        raise ValueError(f"{cid}: cmd is listen or speak")
    if not all(isinstance(a, str) for a in case["args"]) or HARNESS_ARGS & set(case["args"]):
        raise ValueError(f"{cid}: args are strings, without {sorted(HARNESS_ARGS)} (the harness gives those)")
    w = case["wav"]
    if set(w) != WAV_FIELDS or len(w["frame"]) != w["channels"] or not all(
            type(w[k]) is int and w[k] > 0 for k in ("rate", "channels", "frames")):
        raise ValueError(f"{cid}: wav is rate, channels, frames (ints) and one frame of {w.get('channels')} samples")
    if not case["stt"]:
        raise ValueError(f"{cid}: a session with no STT step checks nothing")
    last = -1
    for step in case["stt"]:
        if set(step) != STEP_FIELDS or type(step["after_bytes"]) is not int:
            raise ValueError(f"{cid}: STT step {step!r}: after_bytes (an int) and send")
        if step["after_bytes"] <= last:
            raise ValueError(f"{cid}: STT steps come in order of after_bytes")
        last = step["after_bytes"]
    # mono PCM16 of the file at 16 kHz (Soniox) or 24 kHz (OpenAI), less what the resampler holds back, before the
    # 2 s silent tail
    per_s = 32000 if engine(case) == "soniox" else 48000
    if last >= w["frames"] * per_s // w["rate"] - per_s // 10:
        raise ValueError(f"{cid}: the last STT step must come while the file is still sent")


def engine(case: dict) -> str:
    return case.get("engine", "soniox")


def with_pcm(message: dict) -> dict:
    if message.get("delta") == PCM_MARK:
        return dict(message, delta=base64.b64encode(PCM_200MS).decode())
    return message


def write_wav(path: Path, wav: dict):
    with wave.open(str(path), "wb") as w:
        w.setnchannels(wav["channels"])
        w.setsampwidth(2)
        w.setframerate(wav["rate"])
        frame = b"".join(s.to_bytes(2, "little", signed=True) for s in wav["frame"])
        w.writeframes(frame * wav["frames"])


def caption_lines(stdout: str) -> list[str]:
    """The permanent lines Display printed: each line as it stands after its last wipe; the live line Display wipes
    at the end, which has no newline, is not one."""
    return [line.split(CLEAR)[-1] for line in stdout.split("\n")[:-1]]


async def _session(case: dict) -> dict:
    seen = {"auth": None, "path": None, "config": None, "bytes": 0, "tts": []}
    problems = []

    async def stt(ws):
        seen["auth"] = ws.request.headers.get("Authorization")
        seen["config"] = json.loads(await ws.recv())
        steps = list(case["stt"])
        async for msg in ws:
            if msg == "":
                break
            seen["bytes"] += len(msg)
            while steps and seen["bytes"] > steps[0]["after_bytes"]:
                for m in steps.pop(0)["send"]:
                    await ws.send(json.dumps(m, ensure_ascii=False))
        if steps:
            problems.append(f"STT steps never sent: {steps!r}")
        await ws.send(json.dumps({"tokens": [], "finished": True}))

    async def tts(ws):
        while True:
            try:
                cfg = json.loads(await ws.recv())
                while cfg.get("keep_alive"):  # connection-level, timing-dependent: not recorded
                    cfg = json.loads(await ws.recv())
                txt = json.loads(await ws.recv())
            except Exception:
                return
            sid = cfg.pop("stream_id")
            if txt.pop("stream_id") != sid:
                problems.append(f"text of another stream: {txt!r}")
            seen["tts"].append([cfg, txt])
            await ws.send(json.dumps({"stream_id": sid, "audio": base64.b64encode(PCM_200MS).decode(),
                                      "audio_end": False}))
            await ws.send(json.dumps({"stream_id": sid, "audio": "", "audio_end": True}))
            await ws.send(json.dumps({"stream_id": sid, "terminated": True}))

    async def rt(ws):
        seen["auth"] = ws.request.headers.get("Authorization")
        seen["path"] = ws.request.path
        seen["config"] = json.loads(await ws.recv())
        steps = list(case["stt"])
        async for msg in ws:
            ev = json.loads(msg)
            if ev["type"] == "session.close":
                break
            seen["bytes"] += len(base64.b64decode(ev["audio"]))
            while steps and seen["bytes"] > steps[0]["after_bytes"]:
                for m in steps.pop(0)["send"]:
                    await ws.send(json.dumps(with_pcm(m), ensure_ascii=False))
        if steps:
            problems.append(f"OpenAI steps never sent: {steps!r}")
        await ws.send(json.dumps({"type": "session.closed"}))

    tmp = Path(tempfile.mkdtemp())
    src, log, out_wav = tmp / "in.wav", tmp / "run.jsonl", tmp / "out.wav"
    write_wav(src, case["wav"])
    args = [case["cmd"], "--engine", engine(case), "--file", str(src), "--log", str(log), *case["args"]]
    if case["cmd"] == "speak":
        args += ["--out", "none", "--save-wav", str(out_wav)]
    # main.py reads the .env beside itself: an unchanged copy in the session's folder never sees the repo's real one
    shutil.copy(ROOT / "main.py", tmp / "main.py")
    assert not (tmp / ".env").exists()
    async with serve(stt, "127.0.0.1", 0) as s1, serve(tts, "127.0.0.1", 0) as s2, serve(rt, "127.0.0.1", 0) as s3:
        port = lambda s: s.sockets[0].getsockname()[1]
        env = {k: v for k, v in os.environ.items() if k not in CLEARED_ENV}
        env.update(SONIOX_API_KEY="test-key", OPENAI_API_KEY="test-key", PYTHONUTF8="1",
                   MT_USAGE_PATH=str(tmp / "usage.jsonl"),
                   SONIOX_STT_URL=f"ws://127.0.0.1:{port(s1)}", SONIOX_TTS_URL=f"ws://127.0.0.1:{port(s2)}",
                   OPENAI_RT_URL=f"ws://127.0.0.1:{port(s3)}{RT_PATH}",
                   PYTHONPATH=os.pathsep.join([str(ROOT), *filter(None, [os.environ.get("PYTHONPATH")])]))
        r = await asyncio.to_thread(subprocess.run, [sys.executable, str(tmp / "main.py"), *args], env=env,
                                    capture_output=True, timeout=TIMEOUT_S)
    if r.returncode != 0:
        raise ValueError(f"{case['id']}: main.py exited {r.returncode}: {r.stderr.decode('utf-8', 'replace')}")
    if problems:
        raise ValueError(f"{case['id']}: " + "; ".join(problems))
    records = [json.loads(line) for line in log.read_text(encoding="utf-8").splitlines()]
    saved = None
    if out_wav.exists():
        with wave.open(str(out_wav)) as w:
            saved = {"channels": w.getnchannels(), "sampwidth": w.getsampwidth(), "rate": w.getframerate(),
                     "frames": w.getnframes()}
    if engine(case) == "soniox":
        heard = {"auth": seen["auth"], "stt_config": seen["config"], "stt_bytes": seen["bytes"], "tts": seen["tts"]}
    else:
        heard = {"auth": seen["auth"], "path": seen["path"], "session": seen["config"], "audio_bytes": seen["bytes"]}
    return heard | {
        "lines": caption_lines(r.stdout.decode("utf-8").replace("\r\n", "\n")),
        "log": [[rec["kind"], rec["text"]] for rec in records if rec["kind"] != "audio_start"],
        "audio_starts": sum(rec["kind"] == "audio_start" for rec in records),
        "wav": saved,
        "exit": r.returncode,
    }


def _case(case: dict) -> dict:
    _check(case)
    return dict(case, run=asyncio.run(_session(case)))


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    common.by_id(corpus["sessions"], "sessions")
    for case in corpus["sessions"]:
        _check(case)
    return {"source": "main.py", "sessions": [_case(c) for c in corpus["sessions"]]}


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded run differs from what main.py gives now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

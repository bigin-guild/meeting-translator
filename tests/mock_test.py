"""Offline protocol test: runs main.py against local fake Soniox / OpenAI servers.

It checks the message flow as documented by the vendors (config, audio framing,
end-of-stream, event parsing, TTS chaining). It does NOT prove the real APIs
accept these messages - only a run with real keys does.

  python tests/mock_test.py
"""
import asyncio
import base64
import json
import os
import subprocess
import sys
import tempfile
import wave
from pathlib import Path
# AI use by the tests is counted in a file of its own, not the user's usage.jsonl (mt/usage.py)
os.environ.setdefault("MT_USAGE_PATH", str(Path(tempfile.mkdtemp()) / "usage.jsonl"))

from websockets.asyncio.server import serve

ROOT = Path(__file__).resolve().parent.parent
PCM_200MS = b"\x01\x00" * 4800  # 200 ms @ 24 kHz
seen = {}


async def soniox_stt(ws):
    assert ws.request.headers["Authorization"] == "Bearer test-key"
    cfg = json.loads(await ws.recv())
    seen["stt_cfg"] = cfg
    n_bytes, sent = 0, False
    async for msg in ws:
        if msg == "":
            break
        assert isinstance(msg, bytes)
        n_bytes += len(msg)
        if n_bytes > 16000 and not sent:  # after 0.5 s of audio
            sent = True
            tok = lambda t, st, fin=True: {"text": t, "is_final": fin, "translation_status": st}
            await ws.send(json.dumps({"tokens": [tok("Xin", "original"), tok(" chào", "original"),
                                                 tok(" mọi người.", "original"),
                                                 tok("Hello every", "translation", False)]}))
            await ws.send(json.dumps({"tokens": [tok("Hello everyone.", "translation"),
                                                 tok(" Version 3", "translation"), tok(".", "translation"),
                                                 tok("5 is ready", "translation"),
                                                 {"text": "<end>", "is_final": True}]}))
    seen["stt_bytes"] = n_bytes
    await ws.send(json.dumps({"tokens": [], "finished": True}))


async def soniox_tts(ws):
    seen.setdefault("tts_texts", [])
    while True:
        try:
            cfg = json.loads(await ws.recv())
            while cfg.get("keep_alive"):  # connection-level, may come between streams
                seen["tts_keepalive"] = True
                cfg = json.loads(await ws.recv())
            txt = json.loads(await ws.recv())
        except Exception:
            return
        seen["tts_speed"] = cfg.get("speed")
        assert cfg["audio_format"] == "pcm_s16le" and cfg["sample_rate"] == 24000 and cfg["voice"]
        assert txt["text_end"] is True and txt["stream_id"] == cfg["stream_id"]
        seen["tts_texts"].append(txt["text"])
        sid = cfg["stream_id"]
        await ws.send(json.dumps({"stream_id": sid, "audio": base64.b64encode(PCM_200MS).decode(), "audio_end": False}))
        await ws.send(json.dumps({"stream_id": sid, "audio": "", "audio_end": True}))
        await ws.send(json.dumps({"stream_id": sid, "terminated": True}))


async def openai_rt(ws):
    assert ws.request.headers["Authorization"] == "Bearer test-key"
    assert "model=gpt-realtime-translate" in ws.request.path
    upd = json.loads(await ws.recv())
    seen["oai_session"] = upd
    n, sent = 0, False
    async for msg in ws:
        ev = json.loads(msg)
        if ev["type"] == "session.close":
            break
        assert ev["type"] == "session.input_audio_buffer.append"
        n += len(base64.b64decode(ev["audio"]))
        if n > 24000 and not sent:
            sent = True
            for e in ({"type": "session.input_transcript.delta", "delta": "Xin chào mọi người. "},
                      {"type": "session.output_transcript.delta", "delta": "Hello "},
                      {"type": "session.output_transcript.delta", "delta": "everyone. "},
                      {"type": "session.output_audio.delta", "delta": base64.b64encode(PCM_200MS).decode()}):
                await ws.send(json.dumps(e))
    seen["oai_bytes"] = n
    await ws.send(json.dumps({"type": "session.closed"}))


def run_cli(*args, env):
    def _run():
        return subprocess.run([sys.executable, str(ROOT / "main.py"), *args], env=env,
                              capture_output=True, text=True, encoding="utf-8", timeout=60)
    return asyncio.to_thread(_run)


def wav_bytes(path):
    with wave.open(str(path)) as w:
        assert (w.getframerate(), w.getnchannels(), w.getsampwidth()) == (24000, 1, 2)
        return w.getnframes() * 2


async def main():
    tmp = Path(tempfile.mkdtemp())
    src = tmp / "in.wav"
    with wave.open(str(src), "wb") as w:  # 1.5 s, 48 kHz stereo -> exercises downmix + resampling
        w.setnchannels(2); w.setsampwidth(2); w.setframerate(48000)
        w.writeframes(b"\x10\x00\x20\x00" * 72000)

    async with serve(soniox_stt, "127.0.0.1", 0) as s1, serve(soniox_tts, "127.0.0.1", 0) as s2, \
            serve(openai_rt, "127.0.0.1", 0) as s3:
        port = lambda s: s.sockets[0].getsockname()[1]
        env = dict(os.environ, SONIOX_API_KEY="test-key", OPENAI_API_KEY="test-key", PYTHONUTF8="1",
                   SONIOX_STT_URL=f"ws://127.0.0.1:{port(s1)}", SONIOX_TTS_URL=f"ws://127.0.0.1:{port(s2)}",
                   OPENAI_RT_URL=f"ws://127.0.0.1:{port(s3)}/v1/realtime/translations?model=gpt-realtime-translate")

        # 1. Soniox captions
        r = await run_cli("listen", "--engine", "soniox", "--file", str(src), "--log", str(tmp / "a.jsonl"), env=env)
        assert r.returncode == 0, r.stderr
        cfg = seen["stt_cfg"]
        assert cfg["translation"] == {"type": "one_way", "target_language": "vi"}, cfg
        assert (cfg["audio_format"], cfg["sample_rate"], cfg["num_channels"]) == ("pcm_s16le", 16000, 1)
        # 1.5 s file + 2 s tail at 16 kHz mono 16-bit = 112000 bytes (resampler may hold back a little)
        assert 108000 <= seen["stt_bytes"] <= 112000, seen["stt_bytes"]
        assert "EN | Xin chào mọi người." in r.stdout and "VI | Hello everyone." in r.stdout, r.stdout
        assert "VI | Version 3.5 is ready" in r.stdout, r.stdout  # "3.5" must not be split
        kinds = [json.loads(l)["kind"] for l in (tmp / "a.jsonl").read_text(encoding="utf-8").splitlines()]
        assert "src" in kinds and "dst" in kinds and "endpoint" in kinds
        print("ok  soniox listen")

        # 2. Soniox cascade with TTS
        r = await run_cli("speak", "--engine", "soniox", "--file", str(src), "--out", "none",
                          "--save-wav", str(tmp / "s.wav"), "--terms", "BigIn, corBase", env=env)
        assert r.returncode == 0, r.stderr
        assert seen["stt_cfg"]["context"] == {"terms": ["BigIn", "corBase"]}
        assert seen["stt_cfg"]["language_hints"] == ["vi", "en"]
        assert seen["stt_cfg"]["max_endpoint_delay_ms"] == 1500
        assert seen["tts_speed"] == 1.1, seen.get("tts_speed")
        assert seen["tts_texts"] == ["Hello everyone.", "Version 3.5 is ready"], seen["tts_texts"]
        assert wav_bytes(tmp / "s.wav") == 2 * len(PCM_200MS)
        print("ok  soniox speak ->", seen["tts_texts"])

        # 3. OpenAI speech-to-speech
        r = await run_cli("speak", "--engine", "openai", "--file", str(src), "--out", "none",
                          "--save-wav", str(tmp / "o.wav"), "--log", str(tmp / "o.jsonl"), env=env)
        assert r.returncode == 0, r.stderr
        sess = seen["oai_session"]
        assert sess["type"] == "session.update" and sess["session"]["audio"]["output"]["language"] == "en"
        assert sess["session"]["audio"]["input"]["noise_reduction"] == {"type": "near_field"}
        assert 164000 <= seen["oai_bytes"] <= 168000, seen["oai_bytes"]  # ~3.5 s at 24 kHz
        assert "EN | Hello everyone." in r.stdout and "VI | Xin chào mọi người." in r.stdout, r.stdout
        assert wav_bytes(tmp / "o.wav") == len(PCM_200MS)
        assert "audio_start" in (tmp / "o.jsonl").read_text(encoding="utf-8")
        print("ok  openai speak")

        # 4. OpenAI captions: no noise reduction on system audio, audio output discarded
        r = await run_cli("listen", "--engine", "openai", "--file", str(src), env=env)
        assert r.returncode == 0, r.stderr
        assert seen["oai_session"]["session"]["audio"]["output"]["language"] == "vi"
        assert "noise_reduction" not in seen["oai_session"]["session"]["audio"]["input"]
        print("ok  openai listen")
    print("ALL PASSED")


if __name__ == "__main__":
    from runner import run
    sys.exit(run({"test_cli_engines": lambda: asyncio.run(main())}))

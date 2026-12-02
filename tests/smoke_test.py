"""Smoke test with the real Soniox API. Needs no microphone or sound card.

1. Generates test speech with Soniox TTS (EN and VI sentences, numbers included).
2. Streams it at real-time pace through STT + translation, like a live meeting.
3. Prints what was recognized, the translation, and how long after the speaker
   stopped the translation was complete.

  python tests/smoke_test.py

TTS audio is studio-clean, so recognition here is a best case: this checks that
the key and the protocol work and gives a first latency figure. Quality has to
be judged on a real recording (README, "Phép thử so sánh").
"""
import asyncio
import os
import sys
import time
import wave
import tempfile
from pathlib import Path
# AI use by the tests is counted in a file of its own, not the user's usage.jsonl (mt/usage.py)
os.environ.setdefault("MT_USAGE_PATH", str(Path(tempfile.mkdtemp()) / "usage.jsonl"))

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))

from main import load_env  # noqa: E402
from mt import audio, soniox  # noqa: E402

CASES = [
    ("listen", "en", "vi",
     "Good morning everyone. Revenue grew 12.5% this quarter, reaching 1.2 billion dollars. "
     "We plan to deploy the new payment service to staging on Friday."),
    ("speak", "vi", "en",
     "Chào mọi người. Doanh thu quý này tăng 12,5%, đạt 1.250 tỷ đồng. "
     "Tuần sau team sẽ deploy service thanh toán mới lên staging."),
]
OUT = ROOT / "smoke_out"


async def synth(api_key: str, lang: str, text: str, path: Path, voice: str) -> float:
    chunks = []
    errors = []

    def emit(kind, payload):
        if kind == "audio":
            chunks.append(payload)
        elif kind == "error":
            errors.append(payload)

    tts = soniox._TTS(emit, api_key, lang, voice)
    try:
        await tts.say(text)
    finally:
        await tts.close()
    if errors or not chunks:
        raise RuntimeError(f"TTS produced no audio: {errors}")
    pcm = b"".join(chunks)
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(soniox.OUT_RATE)
        w.writeframes(pcm)
    return len(pcm) / 2 / soniox.OUT_RATE


async def run_case(api_key: str, mode: str, src: str, dst: str, wav: Path, speech_s: float, voice: str):
    t0 = time.monotonic()
    ev = {"src": [], "dst": [], "first_dst": None, "last_dst": None,
          "first_audio": None, "audio": [], "errors": []}

    def emit(kind, payload):
        t = time.monotonic() - t0
        if kind == "src":
            ev["src"].append(payload)
        elif kind == "dst":
            ev["dst"].append(payload)
            ev["first_dst"] = ev["first_dst"] or t
            ev["last_dst"] = t
        elif kind == "audio":
            ev["first_audio"] = ev["first_audio"] or t
            ev["audio"].append(payload)
        elif kind == "error":
            ev["errors"].append(payload)

    source = audio.wav_source(str(wav), soniox.IN_RATE, tail_s=4.0)
    if mode == "listen":
        await soniox.translate(source, emit, api_key=api_key, src=src, dst=dst)
    else:
        await soniox.speak(source, emit, api_key=api_key, src=src, dst=dst, voice=voice)
        if ev["audio"]:
            out = OUT / f"{mode}_{src}-{dst}_translated.wav"
            with wave.open(str(out), "wb") as w:
                w.setnchannels(1)
                w.setsampwidth(2)
                w.setframerate(soniox.OUT_RATE)
                w.writeframes(b"".join(ev["audio"]))

    print(f"\n=== {mode}: {src} -> {dst}  (speech {speech_s:.1f}s)")
    print(f"recognized : {''.join(ev['src']).strip()}")
    print(f"translation: {''.join(ev['dst']).strip()}")
    if ev["first_dst"] is not None:
        print(f"first translated text at {ev['first_dst']:.1f}s, "
              f"complete {ev['last_dst'] - speech_s:+.1f}s after the speaker stopped")
    if mode == "speak":
        if ev["first_audio"] is not None:
            print(f"first translated audio at {ev['first_audio']:.1f}s "
                  f"(audio saved in {OUT.name}/)")
        else:
            print("no translated audio was produced")
    for e in ev["errors"]:
        print(f"ERROR: {e}")
    return bool(ev["dst"]) and not ev["errors"] and (mode == "listen" or bool(ev["audio"]))


async def main():
    load_env()
    key = os.environ.get("SONIOX_API_KEY")
    if not key:
        raise SystemExit("Missing SONIOX_API_KEY in .env")
    voice = os.environ.get("SMOKE_VOICE", "Adrian")
    OUT.mkdir(exist_ok=True)
    ok = True
    for mode, src, dst, text in CASES:
        wav = OUT / f"{mode}_{src}_source.wav"
        try:
            speech_s = await synth(key, src, text, wav, voice)
            ok &= await run_case(key, mode, src, dst, wav, speech_s, voice)
        except Exception as e:  # report and continue with the next case
            ok = False
            print(f"\n=== {mode}: {src} -> {dst}\nFAILED: {type(e).__name__}: {e}")
    print("\nRESULT:", "OK" if ok else "FAILED")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    asyncio.run(main())

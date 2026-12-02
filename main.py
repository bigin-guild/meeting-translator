"""Meeting translator PoC.

  python main.py devices
  python main.py listen [--engine soniox|openai]   system audio (EN) -> captions (VI)
  python main.py speak  [--engine soniox|openai]   mic (VI) -> English voice on the virtual mic

See README.md.
"""
from __future__ import annotations

import argparse
import asyncio
import json
import os
import sys
import time
import wave
from pathlib import Path

from mt import audio, openai_rt, soniox
from mt.text import Display


def load_env():
    f = Path(__file__).with_name(".env")
    if f.exists():
        for line in f.read_text(encoding="utf-8").splitlines():
            if "=" in line and not line.lstrip().startswith("#"):
                k, v = line.split("=", 1)
                os.environ.setdefault(k.strip(), v.strip().strip("\"'"))


def need(name: str) -> str:
    v = os.environ.get(name)
    if not v:
        raise SystemExit(f"Missing {name}. Put it in .env (see .env.example).")
    return v


class Sink:
    """Fans engine events out to console, JSONL log, WAV file and the output device."""

    def __init__(self, args, mode: str):
        self.t0 = time.monotonic()
        self.display = Display(args.src, args.dst)
        if args.log == "auto":
            Path(__file__).with_name("logs").mkdir(exist_ok=True)
            args.log = str(Path(__file__).with_name("logs") / f"{mode}-{time.strftime('%Y%m%d-%H%M%S')}.jsonl")
        self.log = open(args.log, "w", encoding="utf-8") if args.log else None
        if self.log:
            print(f"[log] {args.log}", file=sys.stderr)
        self.player = None
        self.wav = None
        self.last_audio = 0.0
        if mode == "speak":
            if args.out != "none":
                self.player = audio.Player(args.out, max_speed=args.max_speed, max_lag=args.max_lag)
            if args.save_wav:
                self.wav = wave.open(args.save_wav, "wb")
                self.wav.setnchannels(1)
                self.wav.setsampwidth(2)
                self.wav.setframerate(24000)

    def _write_log(self, kind: str, text: str = ""):
        if self.log:
            rec = {"t": round(time.monotonic() - self.t0, 3), "kind": kind, "text": text}
            self.log.write(json.dumps(rec, ensure_ascii=False) + "\n")
            self.log.flush()

    def emit(self, kind: str, payload):
        if kind in ("tts_start", "tts_end"):  # sentence boundaries for the player's pacing
            if self.player:
                (self.player.start_sentence if kind == "tts_start" else self.player.end_sentence)()
            return
        if kind == "audio":
            now = time.monotonic()
            if now - self.last_audio > 0.5:  # speech (re)starts: the latency marker
                self._write_log("audio_start")
            self.last_audio = now
            if self.player:
                self.player.write(payload)
            if self.wav:
                self.wav.writeframes(payload)
            return
        self.display.feed(kind, payload)
        if kind != "dst_partial" and (payload or kind == "endpoint"):
            self._write_log(kind, payload)

    def close(self, wait: bool):
        self.display.close()
        if self.player:
            self.player.close(wait=wait)
        if self.wav:
            self.wav.close()
        if self.log:
            self.log.close()


async def run(args, mode: str, sink: Sink):
    rate = soniox.IN_RATE if args.engine == "soniox" else openai_rt.IN_RATE
    if args.file:
        source = audio.wav_source(args.file, rate)
    elif mode == "listen":
        source = audio.capture("loopback", args.device, rate)
    else:
        source = audio.capture("mic", args.mic, rate)
    terms = [t.strip() for t in (args.terms or "").split(",") if t.strip()] or None

    if args.engine == "soniox":
        key = need("SONIOX_API_KEY")
        if mode == "listen":
            await soniox.translate(source, sink.emit, api_key=key, src=args.src, dst=args.dst, terms=terms)
        else:
            await soniox.speak(source, sink.emit, api_key=key, src=args.src, dst=args.dst,
                               voice=args.voice, terms=terms, speed=args.tts_speed)
    else:
        if terms:
            print("[warn] --terms is ignored: gpt-realtime-translate has no glossary.", file=sys.stderr)
        if getattr(args, "max_speed", 1.0) > 1.0 or getattr(args, "max_lag", 0.0) > 0:
            print("[warn] --max-speed/--max-lag need sentence boundaries: Soniox only.", file=sys.stderr)
        await openai_rt.translate(source, sink.emit, api_key=need("OPENAI_API_KEY"), dst=args.dst,
                                  want_audio=(mode == "speak"), near_field=(mode == "speak"))


def main():
    load_env()
    ap = argparse.ArgumentParser(description="Meeting translator PoC (Soniox vs gpt-realtime-translate)")
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("devices", help="list WASAPI devices")

    def common(p, src, dst):
        p.add_argument("--engine", choices=["soniox", "openai"], default="soniox")
        p.add_argument("--src", default=src, help=f"source language (default {src})")
        p.add_argument("--dst", default=dst, help=f"target language (default {dst})")
        p.add_argument("--file", help="16-bit PCM WAV instead of live audio (streamed in real time)")
        p.add_argument("--terms", help="comma-separated glossary terms (Soniox only)")
        p.add_argument("--log", nargs="?", const="auto", metavar="FILE",
                       help="write timestamped events to this JSONL file "
                            "(no FILE: logs/<mode>-<date>-<time>.jsonl)")

    p = sub.add_parser("listen", help="system audio -> translated captions")
    common(p, "en", "vi")
    p.add_argument("--device", help="loopback device idx/name (default: default speakers)")

    p = sub.add_parser("speak", help="microphone -> translated speech on an output device")
    common(p, "vi", "en")
    p.add_argument("--mic", help="mic idx/name (default: default mic)")
    p.add_argument("--out", default="CABLE Input",
                   help="output device idx/name, 'speakers', or 'none' (default: 'CABLE Input')")
    p.add_argument("--voice", default="Adrian", help="Soniox TTS voice (default Adrian)")
    p.add_argument("--tts-speed", type=float, default=1.1,
                   help="Soniox TTS speaking rate 0.7-1.3 (default 1.1: translations run longer than the source)")
    p.add_argument("--save-wav", help="also save the translated speech to this WAV")
    p.add_argument("--max-speed", type=float, default=1.0,
                   help="play a sentence that had to wait in the queue up to this much faster, e.g. 1.2 "
                        "(default 1.0 = never; on top of --tts-speed; Soniox only)")
    p.add_argument("--max-lag", type=float, default=0.0,
                   help="skip queued sentences once speech is this many seconds behind, e.g. 5 "
                        "(default 0 = never skip; Soniox only)")

    args = ap.parse_args()
    if args.cmd == "devices":
        return audio.list_devices()

    sink = Sink(args, args.cmd)
    interrupted = False
    try:
        asyncio.run(run(args, args.cmd, sink))
    except KeyboardInterrupt:
        interrupted = True
    finally:
        sink.close(wait=not interrupted)


if __name__ == "__main__":
    main()

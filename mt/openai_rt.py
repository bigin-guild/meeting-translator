"""OpenAI gpt-realtime-translate engine: one WebSocket, speech in -> translated
speech + transcripts out. No prompts, glossary or voice selection are available.

Docs: https://developers.openai.com/api/docs/guides/realtime-translation
"""
from __future__ import annotations

import asyncio
import base64
import json
import os
from typing import AsyncIterator, Callable

from websockets.asyncio.client import connect
from websockets.exceptions import ConnectionClosed

URL = os.environ.get("OPENAI_RT_URL", "wss://api.openai.com/v1/realtime/translations?model=gpt-realtime-translate")
TRANSCRIBE_MODEL = os.environ.get("OPENAI_RT_TRANSCRIBE_MODEL", "gpt-realtime-whisper")
IN_RATE = 24000
OUT_RATE = 24000

Emit = Callable[[str, object], None]


async def translate(audio: AsyncIterator[bytes], emit: Emit, *, api_key: str, dst: str,
                    want_audio: bool = True, near_field: bool = True, drain_s: float = 15.0):
    """Emits: src / dst (text deltas), audio (PCM16 mono 24 kHz), error.

    The source language is auto-detected. Audio must be sent continuously,
    silence included (the capture layer guarantees that).
    """
    audio_in: dict = {"transcription": {"model": TRANSCRIBE_MODEL}}  # source-language transcript
    if near_field:
        audio_in["noise_reduction"] = {"type": "near_field"}
    session = {"audio": {"input": audio_in, "output": {"language": dst}}}

    async with connect(URL, additional_headers={"Authorization": f"Bearer {api_key}"}, max_size=None) as ws:
        await ws.send(json.dumps({"type": "session.update", "session": session}))
        loop = asyncio.get_running_loop()

        async def send():
            try:
                async for chunk in audio:
                    await ws.send(json.dumps({"type": "session.input_audio_buffer.append",
                                              "audio": base64.b64encode(chunk).decode()}))
                await ws.send(json.dumps({"type": "session.close"}))
                # translated output may still be draining; give up after drain_s
                loop.call_later(drain_s, lambda: asyncio.ensure_future(ws.close()))
            except ConnectionClosed:
                pass
            except BaseException:
                await ws.close()
                raise

        sender = asyncio.create_task(send())
        try:
            async for msg in ws:
                ev = json.loads(msg)
                t = ev.get("type")
                if t == "session.output_audio.delta":
                    if want_audio:
                        emit("audio", base64.b64decode(ev["delta"]))
                elif t == "session.output_transcript.delta":
                    emit("dst", ev.get("delta", ""))
                elif t == "session.input_transcript.delta":
                    emit("src", ev.get("delta", ""))
                elif t == "error":
                    err = ev.get("error") or {}
                    emit("error", f"OpenAI {err.get('code')}: {err.get('message')}")
                elif t == "session.closed":
                    break
        finally:
            if not sender.done():
                sender.cancel()
            elif not sender.cancelled() and sender.exception():
                raise sender.exception()
    emit("endpoint", "")

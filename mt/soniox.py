"""Soniox engine.

translate(): one WebSocket doing speech-to-text + translation (text out).
speak():     translate() + Soniox TTS, sentence by sentence (cascade).

Docs: https://docs.soniox.com/api-reference/stt/websocket-api
      https://docs.soniox.com/api-reference/tts/websocket-api
"""
from __future__ import annotations

import asyncio
import base64
import json
import os
import re
import time
from typing import AsyncIterator, Callable

from websockets.asyncio.client import connect
from websockets.exceptions import ConnectionClosed

from . import fillers, pitch, usage
from .text import SentenceBuffer

STT_URL = os.environ.get("SONIOX_STT_URL", "wss://stt-rt.soniox.com/transcribe-websocket")
TTS_URL = os.environ.get("SONIOX_TTS_URL", "wss://tts-rt.soniox.com/tts-websocket")
STT_MODEL = os.environ.get("SONIOX_STT_MODEL", "stt-rt-v6")
TTS_MODEL = os.environ.get("SONIOX_TTS_MODEL", "tts-rt-v2")
IN_RATE = 16000   # what we send
OUT_RATE = 24000  # what TTS returns
ENDPOINT_DELAY_MS = int(os.environ.get("SONIOX_ENDPOINT_DELAY_MS", "1500"))  # 500..3000, API default 2000
KEEPALIVE_S = 25  # TTS closes idle connections after ~40 s

Emit = Callable[[str, object], None]
# on_tokens(finals, heard) per server message, before its events are emitted, for the original
# speech only (not translations): finals = [(text, start, end)] of the final tokens, heard =
# [(start, end)] of every token, unstable ones too. Times are when the audio was captured, on the
# time.monotonic() clock (the first audio sent = the start of the stream), not when Soniox answered.
OnTokens = Callable[[list, list], None]
# on_speech(speaker, start_ms, end_ms) for every final word of the original, with diarization: when
# each speaker spoke, in ms from the start of the audio sent (what mt.pitch measures)
OnSpeech = Callable[[str, float, float], None]
# repair(before, head, rest, langs, dst) -> the dst translation of it all (blocking, raises on failure):
# head = a sentence's first words heard as the target language although the same speaker goes on
# in another (langs), see _Mishear and mt/mishear.py
Repair = Callable[[str, str, str, list, str], str]
MISHEAR_MAX_WORDS = 5    # a longer run of target-language words was really said in it
MISHEAR_TIMEOUT_S = 2.0  # then Soniox's own translation of the rest is used (the AI takes ~1.5 s)
MISHEAR_CLIP_PAD_MS = 500  # the misheard sentence's audio is kept with this much around it
SENTENCE_ENDS = set(".?!…。？！")

PITCH_LOG_STEP_HZ = 5  # a speaker's pitch is logged again once it moved this much (or the verdict changed)

# a silence this long between two final original words is a pause ("pause" event, the gap in ms): a
# transcript or caption paragraph ends there if its text ends a sentence. Measured on a real meeting
# (2026-11-28, one speaker, 178 s of Vietnamese): 82 silences >= 0.3 s, 38 >= 0.5 s, 1 >= 1 s and none
# >= 1.5 s, so Soniox never sent <end> and the whole talk was one transcript line of 2,702 characters
PAUSE_BREAK_MS = 600

FINALIZE = b"<finalize>"  # yield this from an audio source to finalize the current utterance now


class Live:
    """Settings read for every sentence, so a UI can change them while running."""

    def __init__(self, voice: bool = True, tts_speed: float = 1.0, speak_same: bool = False,
                 voice_per_speaker: bool = False, voice_by_gender: bool = False):
        self.voice = voice          # False: captions only, nothing is spoken
        self.tts_speed = tts_speed  # Soniox TTS speed, 0.7..1.3
        # speech already in the target language: say it too? Yes for your own voice into the
        # meeting (the meeting only hears the virtual mic), no for listening (you heard it).
        self.speak_same = speak_same
        # with diarization: every speaker gets a voice of their own (see Voices)
        self.voice_per_speaker = voice_per_speaker
        # ... a man's or a woman's, by the pitch of their voice (mt.pitch)
        self.voice_by_gender = voice_by_gender
        # (source, target) languages now (None = the ones speak() was started with). Changed while
        # running, speak() moves to a new connection without stopping the audio or the voice (see _Relay)
        self.langs: tuple[str, str] | None = None
        # speak(): while its voice worker runs, the last of these puts a sentence to read after the one
        # being read (replay(text, lang, token), on the event loop's thread): Session.replay
        self.replayers: list[Callable[[str, str, object], None]] = []
        # listen: two speakers' translations read at the same time instead of one after the other
        # (see _Tracks): a new speaker's voice does not wait for the previous one to finish
        self.overlap = False


# Voices handed to the 2nd, 3rd... speaker, women and men in turn so neighbours sound apart.
# The 1st speaker keeps the chosen voice. Every Soniox voice speaks every language.
SPEAKER_VOICES = ("Maya", "Daniel", "Nina", "Owen", "Grace", "Noah", "Claire", "Jack")
# built-in voices (GET /v1/shared-voices); anything else must be a cloned voice's ID (a UUID)
BUILTIN_VOICES = ("Maya", "Daniel", "Noah", "Nina", "Emma", "Jack", "Adrian", "Claire", "Grace", "Owen",
                  "Mina", "Kenji", "Rafael", "Mateo", "Lucia", "Sofia", "Oliver", "Arthur", "Isla", "Victoria",
                  "Cooper", "Mason", "Ruby", "Elise", "Arjun", "Rohan", "Priya", "Meera")
_UUID = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}", re.I)


def voice_list(text: str) -> list[str]:
    """'Daniel, Maya' -> ['Daniel', 'Maya']: the voices for speaker 1, 2... in that order."""
    return [v.strip() for v in re.split(r"[,;]", text or "") if v.strip()]


def check_voice(name: str) -> str | None:
    """The voice as Soniox knows it ('maya' -> 'Maya', a cloned voice's ID as is), None if no such voice."""
    for v in BUILTIN_VOICES:
        if v.lower() == name.lower():
            return v
    return name if _UUID.fullmatch(name) else None


VOICE_GENDER = {v: "m" for v in ("Daniel", "Noah", "Jack", "Adrian", "Owen", "Kenji", "Rafael", "Mateo", "Oliver",
                                  "Arthur", "Cooper", "Mason", "Arjun", "Rohan")}
VOICE_GENDER |= {v: "f" for v in BUILTIN_VOICES if v not in VOICE_GENDER}
# by gender, when the chosen list runs out of that kind
GENDER_VOICES = {"m": ("Daniel", "Owen", "Noah", "Jack", "Adrian", "Oliver", "Arthur", "Mason"),
                 "f": ("Maya", "Nina", "Grace", "Claire", "Emma", "Isla", "Ruby", "Victoria")}


class Voices:
    """Which voice reads which speaker. `voices` is one voice or a list ('Daniel, Maya'): the first
    heard gets the first, the next speakers the rest of the list, then the pool, a voice nobody
    has first (round again once all are taken).

    With a speaker's gender ("m" / "f", from mt.pitch) the voice is one of that kind: the chosen
    list's first, then GENDER_VOICES. A speaker given a voice before their gender was known moves
    to one of the right kind once it is. Speaker numbers are only stable within one Soniox
    connection, so one Voices lives as long as one connection."""

    def __init__(self, voices: str, pool: tuple[str, ...] = SPEAKER_VOICES):
        self.order: list[str] = []
        for v in [*(voice_list(voices) or ["Adrian"]), *pool]:
            if v.lower() not in {o.lower() for o in self.order}:
                self.order.append(v)
        self.main = self.order[0]
        self.of: dict[str, str] = {}
        self.alt: dict[str, str] = {}  # "speaker:gender" -> voice, see other_kind()

    def _pick(self, speaker: str, candidates: list[str]) -> str:
        taken = {v for s, v in self.of.items() if s != speaker} | set(self.alt.values())
        free = [v for v in candidates if v not in taken]
        return free[0] if free else candidates[len(self.of) % len(candidates)]

    def get(self, speaker: str | None, gender: str | None = None) -> str:
        if speaker is None:
            return self.main
        cur = self.of.get(speaker)
        if gender is None:
            if cur is None:
                cur = self.of[speaker] = self._pick(speaker, self.order)
            return cur
        if cur is not None and VOICE_GENDER.get(cur) in (gender, None):
            return cur  # a voice of unknown gender (a cloned voice's ID) fits either: kept
        kind = [v for v in self.order if VOICE_GENDER.get(v) == gender]
        kind += [v for v in GENDER_VOICES[gender] if v not in kind]
        self.of[speaker] = self._pick(speaker, kind)
        return self.of[speaker]

    def other_kind(self, speaker: str | None, gender: str) -> str:
        """A voice of `gender` for one sentence of a speaker whose own voice is of the other kind
        (Soniox filed two people under one speaker). Always the same one for that speaker, one
        nobody else uses if any is free; the speaker keeps their voice for their other sentences."""
        key = f"{speaker}:{gender}"
        if key not in self.alt:
            kind = [v for v in self.order if VOICE_GENDER.get(v) == gender]
            kind += [v for v in GENDER_VOICES[gender] if v not in kind]
            taken = set(self.of.values()) | set(self.alt.values())
            free = [v for v in kind if v not in taken]
            self.alt[key] = free[0] if free else kind[len(self.alt) % len(kind)]
        return self.alt[key]


def _auth(api_key: str) -> dict:
    return {"Authorization": f"Bearer {api_key}"}


def _check(r: dict, what: str):
    if r.get("error_code"):
        raise RuntimeError(f"Soniox {what} {r['error_code']} {r.get('error_type', '')}: {r.get('error_message')}")


AUTO = "auto"  # source language: detect it


def language_hints(src: str, dst: str) -> list[str]:
    """Hints for recognition. With an automatic source, the target language and the
    two most common meeting languages."""
    out = [dst, "en", "vi"] if src == AUTO else [src, dst]
    return list(dict.fromkeys(out))


async def translate(audio: AsyncIterator[bytes], emit: Emit, *, api_key: str, src: str, dst: str,
                    hints: list[str] | None = None, terms: list[str] | None = None, translate: bool = True,
                    translation_terms: list[dict] | None = None, diarize: bool = False,
                    on_tokens: OnTokens | None = None, on_speech: OnSpeech | None = None,
                    t0: float | Callable[[], float | None] | None = None, repair: Repair | None = None):
    """Emits: src / dst (final text), src_partial / dst_partial (unstable tail), same_partial (the
    unstable tail of speech already in the target language, when translating; it is in dst_partial too),
    pause (the gap in ms before a final original word, when >= PAUSE_BREAK_MS), endpoint,
    fin (everything sent so far is final, after a FINALIZE: not a sentence end, unlike endpoint),
    and `same`: speech already in the target language. Soniox does not translate it
    (translation_status "none"), so it is passed on as is.

    translate=False sends no translation request at all (so none is billed): the recognized
    speech is passed on as `same` / `dst_partial`, i.e. shown as the caption itself.

    diarize=True tells the speakers apart: `speaker` ("1", "2"...) is emitted before the first
    final original of every new speaker. The numbers are only stable within one connection.

    `language` ("vi", "ko"...) is emitted before the first final original word heard in a
    different language than the one before (for the raw log).

    repair: a sentence whose first words were heard as the target language is translated again by
    it (see _Mishear, which also emits `mishear`). Not used with translate=False.

    on_tokens: see OnTokens (when each word was said, for telling the mic's echo of the meeting
    from your own speech). t0: time.monotonic() of the audio's first sample, when it was captured
    before the connection opened (default: when it is sent); or a function giving it, asked when the
    first sample is sent (it may not be known when the connection opens, see _Relay)."""
    cfg = {
        "model": STT_MODEL,
        "audio_format": "pcm_s16le",
        "sample_rate": IN_RATE,
        "num_channels": 1,
        "language_hints": hints or language_hints(src, dst),
        "enable_language_identification": True,
        "enable_endpoint_detection": True,
        # Low-latency endpointing (Soniox's suggested starting point for voice AI):
        # finals arrive sooner after a pause, at the cost of a few more segments.
        "max_endpoint_delay_ms": ENDPOINT_DELAY_MS,
        "endpoint_latency_adjustment_level": 2,
        "endpoint_sensitivity": 0.3,
    }
    if translate:
        cfg["translation"] = {"type": "one_way", "target_language": dst}
    if diarize:
        cfg["enable_speaker_diarization"] = True
    context = {}
    if terms:
        context["terms"] = terms
    if translate and translation_terms:  # how a term must be translated, e.g. keep "rent roll" in English
        context["translation_terms"] = translation_terms
    if context:
        cfg["context"] = context

    # billed: the audio sent (silence too) and the text tokens returned (transcript and translation)
    meter = usage.Meter("soniox", STT_MODEL)
    try:
        await _transcribe(cfg=cfg, audio=audio, emit=emit, api_key=api_key, translate=translate, meter=meter,
                          on_tokens=on_tokens, on_speech=on_speech, t0=t0,
                          mishear=_Mishear(emit, repair, dst) if repair and translate else None)
    except BaseException as e:
        meter.flush(None if isinstance(e, asyncio.CancelledError) else (str(e) or type(e).__name__))
        raise
    meter.flush()


async def _transcribe(*, cfg: dict, audio: AsyncIterator[bytes], emit: Emit, api_key: str, translate: bool,
                      meter: usage.Meter, on_tokens: OnTokens | None = None,
                      on_speech: OnSpeech | None = None, t0: float | Callable[[], float | None] | None = None,
                      mishear: _Mishear | None = None):
    t0_of = t0 if callable(t0) else None
    clock = {"t0": None if callable(t0) else t0}  # time.monotonic() of the stream's first audio sample

    async def final(kind, text, tok):  # final text, through the misheard-sentence check when on
        if mishear:
            await mishear.final(kind, text, tok)
        else:
            emit(kind, text)

    async def boundary():
        if mishear:
            await mishear.boundary()

    async with connect(STT_URL, additional_headers=_auth(api_key), max_size=None) as ws:
        await ws.send(json.dumps(cfg))

        async def send():
            try:
                async for chunk in audio:
                    if chunk is FINALIZE:
                        await ws.send(json.dumps({"type": "finalize"}))
                    else:
                        if clock["t0"] is None:  # told now, else captured just now: it starts one chunk ago
                            clock["t0"] = (t0_of() if t0_of else None) or time.monotonic() - len(chunk) / (2 * IN_RATE)
                        await ws.send(chunk)
                        meter.add(audio_s=len(chunk) / (2 * IN_RATE))
                await ws.send("")  # empty text frame = end of audio
            except ConnectionClosed:
                pass
            except BaseException:
                await ws.close()  # unblock the receive loop, error is re-raised below
                raise

        sender = asyncio.create_task(send())
        last_src_partial = last_same_partial = ""
        last_end = None  # end_ms of the last final original word: the gap before the next one is a pause
        speaker = dst_speaker = lang = None
        try:
            async for msg in ws:
                r = json.loads(msg)
                _check(r, "STT")
                partial = src_partial = same_partial = ""
                finals = sum(1 for t in r.get("tokens", []) if t.get("is_final")
                             and t.get("text") not in ("<end>", "<fin>"))
                if finals:
                    meter.add(output=finals)
                tokens = r.get("tokens", [])
                # one report per utterance: "Okay." <end> "Next" in one message must not time "Next"
                # as part of "Okay." (each report comes right before the events it times)
                reports = _split_at_end(tokens) if on_tokens and clock["t0"] is not None else {}
                for i, tok in enumerate(tokens):
                    if i in reports:
                        _report_tokens(reports[i], clock["t0"], on_tokens)
                    text = tok.get("text", "")
                    if text == "<end>":  # Soniox heard the speaker stop
                        await boundary()
                        emit("endpoint", "")
                        continue
                    if text == "<fin>":  # our finalize request: text is final, but may stop mid-sentence
                        await boundary()
                        emit("fin", "")
                        continue
                    status = tok.get("translation_status")
                    is_dst = status == "translation"
                    spk = tok.get("speaker")
                    if on_speech and spk and not is_dst and tok.get("is_final") and tok.get("start_ms") is not None:
                        on_speech(str(spk), tok["start_ms"], tok.get("end_ms", tok["start_ms"]))
                    if spk and not is_dst and tok.get("is_final") and spk != speaker:
                        speaker = spk
                        emit("speaker", str(spk))
                    # whose words a translation is: it can still be arriving after the next
                    # speaker's first words (speak() picks the voice by it)
                    if spk and is_dst and tok.get("is_final") and spk != dst_speaker:
                        dst_speaker = spk
                        emit("dst_speaker", str(spk))
                    # the language Soniox heard the original in, when it changes (raw log only):
                    # speech taken for the target language is not translated, this shows when
                    # e.g. Korean was heard as Vietnamese
                    tok_lang = tok.get("language")
                    if tok_lang and not is_dst and tok.get("is_final") and tok_lang != lang:
                        lang = tok_lang
                        emit("language", tok_lang)
                    # the speaker paused before this word (audio times): where a transcript paragraph or
                    # a caption paragraph may end (Soniox's own <end> needs ~1.5 s of silence)
                    if (not is_dst and tok.get("is_final") and tok.get("start_ms") is not None
                            and text.strip()):
                        if last_end is not None and tok["start_ms"] - last_end >= PAUSE_BREAK_MS:
                            emit("pause", tok["start_ms"] - last_end)
                        last_end = tok.get("end_ms", tok["start_ms"])
                    if status == "none" or not translate:  # no translation will follow: show as is
                        if tok.get("is_final"):
                            await final("same", text, tok)
                        else:
                            partial += text
                            if translate:
                                same_partial += text
                        continue
                    if tok.get("is_final"):
                        await final("dst" if is_dst else "src", text, tok)
                    elif is_dst:
                        partial += text
                    else:
                        src_partial += text
                if partial:
                    emit("dst_partial", partial)
                if src_partial != last_src_partial:  # each message repeats the whole unstable tail
                    emit("src_partial", src_partial)
                    last_src_partial = src_partial
                # speech already in the target language, its unstable tail alone (also in dst_partial):
                # Soniox makes it final much later than translated speech (measured 2026-11-28 on a real
                # meeting: ~5.4 s, in ~2 s batches, vs ~1.0 s), so captions show it before it is final
                if same_partial != last_same_partial:
                    emit("same_partial", same_partial)
                    last_same_partial = same_partial
                if r.get("finished"):
                    break
        finally:
            if not sender.done():
                sender.cancel()
            elif not sender.cancelled() and sender.exception():
                raise sender.exception()
    await boundary()
    emit("endpoint", "")


class _Mishear:
    """A sentence's first words heard as the target language, the rest in another: translated again.

    Soniox can take the first few words of a sentence for the target language when the speaker
    turns to another one (Korean right after Vietnamese: 아침에 메일 written "À, chị mê mấy"). Those
    are not translated, only the rest is. When at most max_words target-language words (`same`) are
    directly followed by the same speaker's original words in another language within one
    utterance, the translations from there are held back until the first translated sentence end
    (or the utterance's end: endpoint, fin, more target-language speech, another speaker), and
    repair() translates the whole of it instead. Its
    answer is emitted as the `dst` in their place, Soniox's own when it fails or takes over timeout.

    Extra emit: `mishear` {before, head, rest, langs, translation (None: Soniox's was kept), soniox
    (Soniox's translation of the rest), error, speaker, start_ms, end_ms (connection times of the head's first and the rest's last word), ms}."""

    def __init__(self, emit: Emit, repair: Repair, dst: str, max_words: int = MISHEAR_MAX_WORDS,
                 timeout: float = MISHEAR_TIMEOUT_S):
        self.emit, self.repair, self.dst = emit, repair, dst
        self.max_words, self.timeout = max_words, timeout
        self.head: list[tuple] = []   # (text, speaker, start_ms, end_ms) of target-language words in a row
        self.before = ""              # this utterance's originals before them, while none is translated yet
        self.translated = False       # a translation of this utterance was shown
        self.held: dict | None = None

    async def final(self, kind: str, text: str, tok: dict):
        spk = tok.get("speaker")
        if kind == "same":
            if self.held:  # back in the target language: the misheard sentence is over
                await self.resolve()
            if self.head and self.head[-1][1] != spk:
                self.head = []
            self.head.append((text, spk, tok.get("start_ms"), tok.get("end_ms")))
        elif kind == "src":
            if self.held and spk != self.held["speaker"]:  # someone else's words: not the same sentence
                await self.resolve()
            head = "".join(t for t, *_ in self.head)
            if (self.held is None and head.strip() and self.head[-1][1] == spk
                    and len(head.split()) <= self.max_words):
                self.held = {"before": "" if self.translated else self.before, "head": head, "rest": "",
                             "langs": [], "dst": [], "speaker": spk, "start_ms": self.head[0][2],
                             "end_ms": None}
            if self.held is not None:
                self.held["rest"] += text
                lang = tok.get("language")
                if lang and lang not in self.held["langs"]:
                    self.held["langs"].append(lang)
                if tok.get("end_ms") is not None:
                    self.held["end_ms"] = tok["end_ms"]
            else:
                self.before += text
            self.head = []
        elif kind == "dst":
            if self.held is not None:
                self.held["dst"].append(text)
                # Soniox translates a segment once its originals are all in: a translated sentence end
                # closes the part to translate again, the rest of a long utterance is not held
                if text.rstrip()[-1:] in SENTENCE_ENDS:
                    await self.resolve()
                return
            self.translated = True
        self.emit(kind, text)

    async def boundary(self):
        """The utterance ended (endpoint / fin / end of stream)."""
        if self.held:
            await self.resolve()
        self.head, self.before, self.translated = [], "", False

    async def resolve(self):
        h, self.held = self.held, None
        t = time.monotonic()
        out = err = None
        try:
            out = await asyncio.wait_for(asyncio.to_thread(self.repair, h["before"], h["head"], h["rest"],
                                                           h["langs"], self.dst), self.timeout)
            out = (out or "").strip() or None
        except asyncio.TimeoutError:
            err = f"quá {self.timeout:.0f} s"
        except Exception as e:  # the AI's failure never stops the translation
            err = str(e) or type(e).__name__
        self.emit("mishear", {"before": h["before"], "head": h["head"], "rest": h["rest"], "langs": h["langs"],
                              "translation": out, "soniox": "".join(h["dst"]), "error": err, "speaker": h["speaker"],
                              "start_ms": h["start_ms"], "end_ms": h["end_ms"],
                              "ms": round((time.monotonic() - t) * 1000)})
        if out:
            self.emit("dst", (" " if self.translated else "") + out)
        else:
            for piece in h["dst"]:
                self.emit("dst", piece)
        self.translated = True
        self.before = ""


def _split_at_end(tokens: list) -> dict[int, list]:
    """The tokens cut after each <end>: {index of a part's first token: the part}."""
    parts, start = {}, 0
    for i, tok in enumerate(tokens):
        if tok.get("text") == "<end>" or i == len(tokens) - 1:
            parts[start], start = tokens[start:i + 1], i + 1
    return parts


def _report_tokens(tokens: list, t0: float, on_tokens: OnTokens):
    finals, heard = [], []
    for tok in tokens:
        text = tok.get("text", "")
        if text in ("<end>", "<fin>") or tok.get("translation_status") == "translation":
            continue
        a, b = tok.get("start_ms"), tok.get("end_ms")
        if a is None or b is None:
            continue
        span = (t0 + a / 1000, t0 + b / 1000)
        heard.append(span)
        if tok.get("is_final"):
            finals.append((text, *span))
    if heard:
        on_tokens(finals, heard)


class _TTS:
    """One persistent TTS connection, one short stream per sentence.

    The connection is opened ahead of the first sentence and kept open with
    keep_alive messages (the server closes idle connections after ~40 s), so a
    sentence never pays for the WebSocket handshake.
    """

    def __init__(self, emit: Emit, api_key: str, language: str, voice: str, live: Live):
        self.emit, self.api_key, self.language, self.voice = emit, api_key, language, voice
        self.live = live
        self.ws = None
        self.n = 0
        self.lock = asyncio.Lock()  # one user of the connection at a time
        # billed: the speech made, and the text sent (its tokens estimated at ~4 characters each)
        self.meter = usage.Meter("soniox", TTS_MODEL)
        self.last_used = time.monotonic()
        self.keeper: asyncio.Task | None = None

    async def _ensure(self):
        if self.ws is None:
            self.ws = await connect(TTS_URL, additional_headers=_auth(self.api_key), max_size=None)
            self.last_used = time.monotonic()

    def start(self):
        """Open the connection in the background and keep it alive."""
        self.keeper = asyncio.create_task(self._keep())

    async def _keep(self):
        while True:
            async with self.lock:
                try:
                    if self.ws is None:
                        await self._ensure()
                    elif time.monotonic() - self.last_used >= KEEPALIVE_S:
                        await self.ws.send(json.dumps({"keep_alive": True}))
                        self.last_used = time.monotonic()
                except (ConnectionClosed, OSError):
                    self.ws = None  # retried on the next tick, or by say()
            await asyncio.sleep(2)

    async def say(self, text: str, voice: str | None = None, language: str | None = None) -> bool:
        """Emits tts_start / audio... / tts_end around each sentence. voice, language: this sentence's
        instead of the connection's (each stream picks its own; the connection is left as it is).
        False: the connection dropped and the sentence was not read in full (an "error" was emitted)."""
        self.emit("tts_start", text)
        try:
            async with self.lock:
                done = await self._say(text, voice or self.voice, language or self.language)
                self.last_used = time.monotonic()
                return done
        finally:
            self.emit("tts_end", "")

    async def _say(self, text: str, voice: str, language: str) -> bool:
        for attempt in (1, 2):
            got_audio = False
            try:
                await self._ensure()
                self.n += 1
                sid = f"s{self.n}"
                cfg = {"stream_id": sid, "model": TTS_MODEL, "language": language, "voice": voice,
                       "audio_format": "pcm_s16le", "sample_rate": OUT_RATE}
                speed = round(min(1.3, max(0.7, self.live.tts_speed)), 2)
                if speed != 1.0:
                    cfg["speed"] = speed
                await self.ws.send(json.dumps(cfg))
                await self.ws.send(json.dumps({"stream_id": sid, "text": text, "text_end": True}))
                self.meter.add(chars=len(text), input=max(1, round(len(text) / 4)))
                async for msg in self.ws:
                    r = json.loads(msg)
                    if r.get("stream_id") not in (None, sid):
                        continue
                    _check(r, "TTS")
                    if r.get("audio"):
                        got_audio = True
                        pcm = base64.b64decode(r["audio"])
                        self.meter.add(audio_out_s=len(pcm) / (2 * OUT_RATE))
                        self.emit("audio", pcm)
                    if r.get("terminated"):
                        return True
            except (ConnectionClosed, OSError):
                pass
            self.ws = None  # connection dropped mid-sentence
            if got_audio or attempt == 2:
                self.emit("error", f"TTS connection lost while speaking: {text!r}")
                return False
        return False

    async def close(self):
        self.meter.flush()
        if self.keeper:
            self.keeper.cancel()
        if self.ws is not None:
            await self.ws.close()


async def _replay(tts: _TTS, live: Live, emit: Emit, text: str, lang: str, token):
    """A transcript line read again in `lang` (Live.replayers), then the connection's own language
    again. Emits `replayed` {token, text, lang} or {token, error}."""
    if not live.voice:
        emit("replayed", {"token": token, "error": "Giọng dịch của chiều Nói đang tắt."})
        return
    try:  # in `lang` for this line only: a sentence of the connection waiting for it keeps its language
        if await tts.say(text, language=lang) is False:
            emit("replayed", {"token": token, "error": "Mất kết nối giọng đọc, câu chưa được đọc vào cuộc họp."})
            return
        emit("replayed", {"token": token, "text": text, "lang": lang})
    except RuntimeError as e:
        emit("replayed", {"token": token, "error": str(e)})


async def replay_once(emit: Emit, api_key: str, voice: str, live: Live, text: str, lang: str, token):
    """A line read again while no speak() runs (push-to-talk between presses): a TTS stream of its own."""
    tts = _TTS(emit, api_key, lang, Voices(voice).main, live)
    try:
        await _replay(tts, live, emit, text, lang, token)
    finally:
        await tts.close()


# Live.overlap (docs/goals/overlap-voices.md, measured on real meetings in overlap-voices.report.md):
OVERLAP_VOICES = 2  # voices at once: a 3rd gave almost nothing more (37% vs 36% of speaker changes)
# a speaker gets a voice of their own only after this many sentences in this connection: a label
# Soniox made up for a moment (13 of 144 labels had a single sentence) would read one person twice at
# once. With 2 the gain stays at 30% of speaker changes saving >= 1 s (36% with no check)
OVERLAP_MIN_SENTENCES = 2


class _Tracks:
    """Live.overlap: sentences go to up to OVERLAP_VOICES slots, each with a TTS connection and a
    Player track of its own (audio / tts_start / tts_end carry (track, payload) for tracks above 0), so
    the next speaker's voice starts while the previous one is still being read.

    A speaker keeps their slot while it has sentences to read (their own order is kept); a speaker with
    fewer than OVERLAP_MIN_SENTENCES read so far goes behind the voice read last, as without overlap;
    otherwise the free slot used least recently (a new speaker lands next to the one still playing).
    With every slot busy, the 3rd voice waits behind the slot with the least to read."""

    def __init__(self, main: _TTS, make: Callable[[int], _TTS], emit: Emit):
        self.make, self.emit = make, emit
        self.tts = [main]
        self.q: list[asyncio.Queue] = []
        self.tasks: list[asyncio.Task] = []
        self.saying: list[bool] = []
        self.used: list[float] = []
        self.of: dict = {}        # speaker -> slot
        self.count: dict = {}     # speaker -> sentences sent to read in this connection
        self.left: dict = {}      # speaker -> their sentences given to a slot and not read yet
        self.gen = 0              # the connection the speaker numbers belong to (language())
        self.last: int | None = None

    def started(self) -> bool:
        return bool(self.tasks)

    def warm(self):
        """Overlap on: every slot's TTS connection opened now and kept alive, so the first sentence a
        2nd voice reads does not wait for the handshake (measured on a real meeting: 1.5 s instead of
        0.5-0.7 s from the start of synthesis to playing). Costs nothing: keep-alives are not billed."""
        while len(self.tts) < OVERLAP_VOICES:
            t = self.make(len(self.tts))
            t.start()
            self.tts.append(t)

    def _open(self, k: int):
        if k >= len(self.tts):
            t = self.make(k)
            t.start()
            self.tts.append(t)
        self.q.append(asyncio.Queue())
        self.saying.append(False)
        self.used.append(0.0)
        self.tasks.append(asyncio.create_task(self._run(k)))

    def busy(self, k: int) -> bool:
        """Slot k still has a sentence to read (a slot whose task ended will never read it)."""
        if k >= len(self.q) or (k < len(self.tasks) and self.tasks[k].done()):
            return False
        return self.saying[k] or not self.q[k].empty()

    def choose(self, speaker) -> int:
        cur = self.of.get(speaker)
        if cur is not None and self.left.get(speaker, 0) > 0:  # still reading theirs: after it
            k = cur
        elif self.count.get(speaker, 0) < OVERLAP_MIN_SENTENCES:
            k = self.last if self.last is not None else 0
        else:
            free = [k for k in range(OVERLAP_VOICES) if not self.busy(k)]
            if free:
                k = cur if cur in free else min(free, key=lambda j: self.used[j] if j < len(self.used) else -1.0)
            else:
                k = min(range(OVERLAP_VOICES), key=lambda j: self.q[j].qsize())
        self.of[speaker] = k
        self.count[speaker] = self.count.get(speaker, 0) + 1
        self.last = k
        return k

    def say(self, speaker, sentence: str, voice: str | None):
        k = self.choose(speaker)
        while len(self.tasks) <= k:
            self._open(len(self.tasks))
        self.used[k] = time.monotonic()
        self.left[speaker] = self.left.get(speaker, 0) + 1
        self.q[k].put_nowait(("say", sentence, voice, (self.gen, speaker)))

    def language(self, lang: str):
        """A new connection in another language: each slot says what it has in the old one first;
        the speakers are numbered anew."""
        for qq in self.q:
            qq.put_nowait(("lang", lang))
        for t in self.tts[len(self.q):]:
            t.language = lang
        self.of.clear()
        self.count.clear()
        self.left.clear()  # the old numbers' sentences are still read, under the old generation
        self.gen += 1
        self.last = None

    async def idle(self):
        """Until every slot has read what it was given (overlap was switched off meanwhile)."""
        while any(self.busy(k) for k in range(len(self.q))):
            await asyncio.sleep(0.02)

    async def _run(self, k: int):
        tts = self.tts[k]
        while True:
            job = await self.q[k].get()
            if job is None:
                return
            if job[0] == "lang":
                tts.language = job[1]
                continue
            self.saying[k] = True
            try:
                await tts.say(job[1], job[2])
            except Exception as e:  # e.g. the TTS handshake refused (InvalidStatus): this sentence is
                self.emit("error", str(e))  # lost, the slot goes on with the next one
            finally:
                self.saying[k] = False
                gen, who = job[3]
                if gen == self.gen and self.left.get(who, 0) > 0:  # not a label of an older connection
                    self.left[who] -= 1

    async def finish(self):
        """Read what was given, then stop."""
        for qq in self.q:
            qq.put_nowait(None)
        await asyncio.gather(*self.tasks, return_exceptions=True)

    async def close(self):
        for t in self.tasks:
            t.cancel()
        await asyncio.gather(*self.tasks, return_exceptions=True)
        for t in self.tts[1:]:
            await t.close()


def _on_track(emit: Emit, k: int) -> Emit:
    """A track above 0: its audio and sentence marks say which track they are (see _Tracks)."""
    def tagged(kind, payload):
        emit(kind, (k, payload) if kind in ("audio", "tts_start", "tts_end") else payload)
    return tagged


_translate_stream = translate  # speak() has a parameter of the same name


class _Feed:
    """The audio of one connection: what _Relay hands it, None ending it."""

    def __init__(self):
        self.q: asyncio.Queue = asyncio.Queue()
        self.t0: float | None = None  # when its first sample was captured

    def put(self, chunk):
        if self.t0 is None and chunk is not FINALIZE and chunk is not None:
            self.t0 = time.monotonic() - len(chunk) / (2 * IN_RATE)
        self.q.put_nowait(chunk)

    async def chunks(self) -> AsyncIterator[bytes]:
        while (chunk := await self.q.get()) is not None:
            yield chunk


class _Gate:
    """Holds a connection's callbacks back until it may speak, then replays them in order."""

    def __init__(self, open_: bool):
        self.open, self.held = open_, []

    def wrap(self, fn):
        if fn is None:
            return None

        def call(*args):
            if self.open:
                fn(*args)
            else:
                self.held.append((fn, args))
        return call

    def release(self):
        self.open = True
        held, self.held = self.held, []
        for fn, args in held:
            fn(*args)


class _Relay:
    """Feeds the audio to one translate connection at a time and moves to a new one when the
    languages change (live.langs), without a gap: the new connection opens at once and gets every
    sample from the switch on (buffered while it connects); the old one is finalized and ends, so
    what was said before the switch is still translated, and read, in the old language. The new
    connection's results wait until the old one has finished, then `on_switch(langs)` and they follow.

    stream(chunks, langs, gate, t0, base_ms) runs one connection, its callbacks wrapped by gate;
    base_ms: where its audio starts in the whole audio (mark(), read at the switch), for the times
    the connection gives, which count from its own start."""

    def __init__(self, audio: AsyncIterator[bytes], first: tuple, want: Callable[[], tuple | None], stream,
                 on_switch, mark: Callable[[], float] = lambda: 0.0):
        self.audio, self.langs, self.want, self.stream = audio, first, want, stream
        self.on_switch, self.mark = on_switch, mark

    def _open(self, feed: _Feed, langs: tuple, gate: _Gate) -> asyncio.Task:
        return asyncio.create_task(self.stream(feed.chunks(), langs, gate, lambda: feed.t0, self.mark()))

    async def _after(self, old: asyncio.Task, new: asyncio.Task, langs: tuple, gate: _Gate):
        try:
            await old  # its last words, translated in the old language
        except BaseException:
            new.cancel()
            await asyncio.gather(new, return_exceptions=True)
            raise
        self.on_switch(langs)
        gate.release()
        await new

    async def run(self):
        feed = _Feed()
        task = self._open(feed, self.langs, _Gate(True))
        try:
            async for chunk in self.audio:
                want = self.want()
                if want and tuple(want) != self.langs and chunk is not FINALIZE:
                    feed.put(FINALIZE)
                    feed.put(None)
                    self.langs, feed, gate = tuple(want), _Feed(), _Gate(False)
                    new = self._open(feed, self.langs, gate)  # now: mark() is where this chunk starts
                    task = asyncio.create_task(self._after(task, new, self.langs, gate))
                feed.put(chunk)
                if task.done():  # the connection ended (or failed) by itself
                    break
            feed.put(None)
            await task
        except BaseException:
            task.cancel()
            await asyncio.gather(task, return_exceptions=True)
            raise


def _tail_span(toks: list, words: int = 12) -> tuple[float, float] | None:
    """When the last `words` words of these final tokens [(text, start, end)] were said (the part an
    echo check judges: EchoGuard.tail_words)."""
    if not toks:
        return None
    i, n = len(toks) - 1, 0
    while i > 0:
        if toks[i][0][:1].isspace():  # a token starting a word
            n += 1
            if n >= words:
                break
        i -= 1
    return toks[i][1], toks[-1][2]


async def speak(audio: AsyncIterator[bytes], emit: Emit, *, api_key: str, src: str, dst: str,
                voice: str = "Adrian", terms: list[str] | None = None, speed: float = 1.0,
                live: Live | None = None, idle_flush: float = 1.2, end_flush: float = 0.2,
                burst_flush: float = 0.15, min_chunk: int = 12, translate: bool = True,
                translation_terms: list[dict] | None = None, echo: Callable[..., bool] | None = None,
                diarize: bool = False, on_tokens: OnTokens | None = None, repair: Repair | None = None):
    """translate() plus spoken output. Extra emit: audio (PCM16 mono 24 kHz), and `echo` (text
    not spoken because `echo(original, span=(start, end))` says it is the meeting heard through
    the mic, see echoguard.py; span: when its last words were said, None if Soniox gave no times).
    With diarization, live.voice_per_speaker and live.voice_by_gender, also `pitch`: a speaker's pitch measured, their
    man/woman verdict and voice ({speaker, hz, frames, gender, voice}), when it moved
    PITCH_LOG_STEP_HZ or the verdict changed, and `voice_pick` for every sentence read
    ({speaker, gender, voice, by, text}): both for the pitch log.

    With repair, `mishear` (see _Mishear) also carries `pcm`: the sentence's audio (PCM16 mono
    16 kHz, MISHEAR_CLIP_PAD_MS more on each side; b"" when it is no longer kept), for checking by ear.

    Only finalized translation text is spoken: speech cannot be taken back the
    way a caption can be corrected.

    Soniox sends a translation one segment (a clause or so) at a time, in a quick
    burst. Waiting for the whole sentence made the voice lag ~6 s, so a segment
    is spoken as soon as its burst is over (burst_flush s without new text) once
    it is at least min_chunk characters; a shorter tail waits up to idle_flush.
    A burst arrives within ~40 ms, so 0.15 s is enough (0.35 s measured 0.2 s slower
    on a real meeting, with as many pieces).
    A finished sentence is spoken end_flush s after its final punctuation (the
    short wait keeps "1." + "2" from being cut), everything pending at an endpoint.

    What is said is tidied first (fillers.clean; and a cut-off fragment repeated within seconds is read once, fillers.Repeats): "um", "uh" and stammered repeats
    ("việc, việc, việc quản lý") are not read out. Captions keep the words as recognized.
    """
    live = live or Live(tts_speed=speed)
    q: asyncio.Queue = asyncio.Queue()
    # the original of what is being said, since the last endpoint: what the echo check compares,
    # and its final tokens with when they were said
    utt = {"text": "", "unit_echo": None, "toks": []}  # unit_echo: verdict for the segment's translation

    def timed(finals, heard):
        utt["toks"] += finals
        if on_tokens:
            on_tokens(finals, heard)

    def said():
        """The original so far and when its last words were said (what echo() judges)."""
        return utt["text"], _tail_span(utt["toks"])

    # whose words are being read (live.voice_per_speaker): by the translation's own speaker when
    # Soniox gives one, else by the original's (announced before their words, so close enough)
    who = {"by_dst": False}
    voices = Voices(voice)  # voice may list one per speaker: the first is the voice otherwise
    # each speaker's pitch (live.voice_by_gender): a man's or a woman's voice, and a log line
    # ("pitch" events) every time it is measured, to check the verdicts against who really spoke
    tape = pitch.Tape()
    genders = pitch.Genders(tape)

    logged: dict[str, tuple] = {}  # speaker -> (hz, gender) last reported: the log shows changes only

    def report(changed):
        for spk in changed:
            st = genders.stats(spk)
            prev = logged.get(spk)
            if (prev and prev[1] == st["gender"] and None not in (prev[0], st["hz"])
                    and abs(st["hz"] - prev[0]) < PITCH_LOG_STEP_HZ):
                continue
            logged[spk] = (st["hz"], st["gender"])
            emit("pitch", {**st, "voice": voices.of.get(spk)})

    # when the original of each translation was said: Soniox sends a segment's original words, then
    # its translation, then the next segment's original, so the words heard since the last
    # translation are what the next one translates. A sentence read later is judged by that audio,
    # however late it is read and whoever has spoken since.
    seg = {"open": None, "dst": None}  # (start_ms, end_ms) of the words awaiting / under translation

    def heard(speaker, start_ms, end_ms):
        o = seg["open"]
        seg["open"] = (start_ms, end_ms) if o is None else (o[0], max(o[1], end_ms))
        if live.voice_per_speaker and live.voice_by_gender:  # measured only when it picks the voice
            report(genders.speech(speaker, start_ms, end_ms))

    at = {"ms": 0.0}  # where the chunk being handed on starts in the tape (a new connection's time 0)

    async def taped(source):
        async for chunk in source:
            if chunk is not FINALIZE:
                at["ms"] = tape.total * 1000 / tape.rate
                tape.write(chunk)
            yield chunk

    def tap(kind, payload):
        if kind == "mishear":  # its audio, for checking by ear (times: already the tape's, see stream)
            a, b = payload.get("start_ms"), payload.get("end_ms")
            pcm = b""
            if a is not None and b is not None:
                pcm = tape.get(max(0.0, a - MISHEAR_CLIP_PAD_MS), b + MISHEAR_CLIP_PAD_MS).astype("<i2").tobytes()
            payload = {**payload, "pcm": pcm}
        if kind == "dst_speaker":  # picks the voice; also tells the captions whose a translation is
            who["by_dst"] = True
            q.put_nowait(("speaker", payload, None))
        if kind == "speaker" and not who["by_dst"]:
            q.put_nowait(("speaker", payload, None))
        emit(kind, payload)
        if kind in ("src", "same"):
            utt["text"] += payload
            utt["unit_echo"] = None  # a new segment's original: its translation is judged anew
        if kind == "dst":
            if echo and utt["unit_echo"] is None:
                text, span = said()
                utt["unit_echo"] = echo(text, span=span)
                if utt["unit_echo"]:
                    emit("echo", text.strip())
            if seg["open"] is not None:  # the first translation of new words: they are its original
                seg["dst"], seg["open"] = seg["open"], None
            if not utt["unit_echo"]:
                q.put_nowait(("dst", payload, seg["dst"]))  # third: when its original was said
        elif kind == "same" and live.speak_same:
            q.put_nowait(("same", payload, said()))  # judged when it is about to be said
        elif kind == "endpoint":
            report(genders.flush())
            q.put_nowait(("endpoint", payload, said()))
            utt["text"], utt["unit_echo"], utt["toks"] = "", None, []

    def pick(speaker, sentence, span):
        """The voice for a sentence of this speaker's (None: the connection's own). By gender: the
        pitch of the sentence's own original (span: when it was said) when clear, else the speaker's
        verdict. Each choice is reported (`voice_pick`): whose the worker took the sentence to be and
        how it knew (the translation's own speaker label, or the original's), the sentence's pitch
        and which of the two decided, for the log."""
        if not live.voice_per_speaker:
            return None
        if not live.voice_by_gender:
            return voices.get(speaker)
        report(genders.flush())  # their latest words count too
        label = genders.gender(speaker)
        v = voices.get(speaker, label)
        own, hz, frames = pitch.sentence_gender(tape.get(*span)) if span else (None, None, 0)
        if own and genders.settled(speaker):  # a settled speaker: one sentence's pitch does not overrule them
            own = None
        if own and own != VOICE_GENDER.get(v):  # a sentence of someone else filed under this speaker
            v = voices.other_kind(speaker, own)
        emit("voice_pick", {"speaker": speaker, "gender": own or label, "voice": v, "hz": hz, "frames": frames,
                            "from": "sentence" if own else "speaker",
                            "by": "dst" if who["by_dst"] else "src", "text": sentence})
        return v

    first = tuple(live.langs or (src, dst))  # live.langs: changed while running, see _Relay
    lang = first[1]

    def replay(text, lang_, token):  # Live.replayers: a transcript line read again (Session.replay)
        q.put_nowait(("say", (text, lang_, token), None))

    async def worker():
        tts = _TTS(emit, api_key, lang, voices.main, live)
        tts.start()
        live.replayers.append(replay)
        cur_lang = lang  # what the sentences being released now are in (a new slot starts in it)
        tracks = _Tracks(tts, lambda k: _TTS(_on_track(emit, k), api_key, cur_lang, voices.main, live), emit)
        buf = SentenceBuffer()
        same_of = None  # the buffer holds speech already in the target language: its original so far
        speaker = None  # whose words the buffer holds
        held = None  # when the originals of the buffered translation were said (start, end)
        repeats = fillers.Repeats()  # a cut-off fragment said again at once is read once
        try:
            while True:
                if buf.at_sentence_end():
                    wait = end_flush
                elif len(buf.pending.strip()) >= min_chunk:
                    wait = burst_flush
                else:
                    wait = idle_flush
                if live.overlap:
                    tracks.warm()  # (at once, or as soon as it is switched on)
                try:
                    item = await asyncio.wait_for(q.get(), wait)
                except asyncio.TimeoutError:
                    item = ("endpoint", "", None)  # translation went quiet: say what we have
                next_speaker = next_lang = again = None
                span, rest = held, held  # the sentences now ready were said then; what stays pending
                if item is None:
                    ready = buf.flush()
                elif item[0] == "say":  # a line read again: after the sentence being read, yours stay pending
                    again, ready = item[1], []
                elif item[0] == "speaker":  # what is pending was the previous speaker's: said in their voice
                    next_speaker = item[1] if item[1] != speaker else None
                    # (and on their track, with overlap)
                    ready = buf.flush() if next_speaker and (live.voice_per_speaker or live.overlap) else []
                elif item[0] == "lang":  # a new target language: what is pending is said in the old one
                    next_lang, same_of = item[1], None
                    ready = buf.flush()
                else:
                    kind, text, original = item
                    if kind == "same":
                        same_of = original
                    elif kind == "dst":
                        same_of = None
                        if original:
                            # a sentence this piece releases is mostly the text already waiting (often only
                            # the next segment's first word confirms its end): its original is the waiting
                            # text's, not mixed with the next segment's audio (another person's, maybe)
                            span = held or original
                            rest = original  # a tail left pending began in this piece
                    elif original and original[0] and same_of is not None:  # endpoint: the whole utterance
                        same_of = original
                    ready = buf.flush() if kind == "endpoint" else buf.push(text)
                if not buf.pending.strip():
                    held = None
                elif ready or held is None:
                    held = rest
                elif rest is not None and rest != held:  # nothing finished: the pending text covers both
                    held = (min(held[0], rest[0]), max(held[1], rest[1]))
                if ready and same_of is not None and echo and echo(same_of[0], span=same_of[1]):
                    emit("echo", " ".join(ready))
                    ready = []
                for sentence in ready if live.voice else ():
                    sentence = fillers.clean(sentence)
                    if not sentence or fillers.backchannel(sentence):  # nothing but "um", or only "Ừ."
                        continue
                    if repeats.again(sentence, time.monotonic()):  # "Let me—" cut off and said again
                        continue
                    if live.overlap:  # read on the speaker's own track, this loop goes on at once
                        tracks.say(speaker, sentence, pick(speaker, sentence, span))
                        continue
                    if tracks.started():  # overlap was just switched off: what the tracks hold comes first
                        await tracks.idle()
                    try:
                        await tts.say(sentence, pick(speaker, sentence, span))
                    except RuntimeError as e:
                        emit("error", str(e))
                if again:
                    await _replay(tts, live, emit, *again)
                if next_speaker:
                    speaker = next_speaker
                if next_lang:
                    cur_lang = next_lang
                    # each track says what it holds in the old language first; a connection not
                    # reading anything (the main one, one opened ahead) changes now
                    tracks.language(next_lang)
                if item is None:
                    await tracks.finish()
                    return
        finally:
            await tracks.close()
            if replay in live.replayers:
                live.replayers.remove(replay)
            while not q.empty():  # lines asked for but not read: say so, the window must not wait forever
                item = q.get_nowait()
                if item and item[0] == "say":
                    emit("replayed", {"token": item[1][2], "error": "Chiều Nói đã dừng trước khi kịp đọc."})
            await tts.close()

    def stream(chunks, langs, gate, t0, base_ms):
        # pitch times: a connection counts from its own first sample, the tape from the first of all
        on_speech = (lambda spk, a, b: heard(spk, a + base_ms, b + base_ms)) if diarize else None

        def tap_here(kind, payload):
            if kind == "mishear":  # this connection's times on the tape
                payload = {**payload, **{k: payload[k] + base_ms for k in ("start_ms", "end_ms")
                                         if payload.get(k) is not None}}
            tap(kind, payload)
        return _translate_stream(chunks, gate.wrap(tap_here), api_key=api_key, src=langs[0], dst=langs[1],
                                 terms=terms, translation_terms=translation_terms, translate=translate,
                                 diarize=diarize, on_tokens=gate.wrap(timed), on_speech=gate.wrap(on_speech),
                                 t0=t0, repair=repair)  # asked at the first sample: feed.t0 is set by then

    def switched(langs):
        nonlocal voices, genders
        seg["open"] = seg["dst"] = None  # the old connection's audio times mean nothing to the new one
        if diarize:  # the new connection numbers the speakers anew: as after a restart
            voices, genders = Voices(voice), pitch.Genders(tape)
            logged.clear()
            who["by_dst"] = False
        q.put_nowait(("lang", langs[1], None))
        emit("target", tuple(langs))

    task = asyncio.create_task(worker())
    try:
        await _Relay(taped(audio) if diarize or repair else audio, first, lambda: live.langs, stream, switched,
                     mark=lambda: at["ms"]).run()
    except BaseException:  # cancelled or failed: stop speaking instead of reading out the backlog
        task.cancel()
        await asyncio.gather(task, return_exceptions=True)
        raise
    q.put_nowait(None)
    await task

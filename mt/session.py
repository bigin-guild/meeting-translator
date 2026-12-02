"""Runs the two translation directions in the background for the desktop app.

  listen: meeting audio (speaker loopback) -> captions, optionally a voice
  speak:  your microphone -> captions, optionally a voice on the virtual mic

One asyncio loop in a daemon thread runs both. Events go to `on_event(direction,
kind, payload)` from that thread; the UI must hand them to its own thread.
Voice on/off and speeds are read live; device changes need a restart().
"""
from __future__ import annotations

import asyncio
import threading
import time
from collections import deque
from dataclasses import dataclass, field
from typing import AsyncIterator, Awaitable, Callable

from . import audio, echo, proc_capture, soniox, usage
from .echoguard import EchoGuard, words

OnEvent = Callable[[str, str, object], None]
SELF_ECHO_TAIL_S = 1.5  # after our voice ends, what the capture still hears of it is not the meeting
SELF_ECHO_KEEP_S = 15.0  # how long a sentence our voice read can still come back as an echo
SELF_ECHO_SHORT = 2  # words: what is left of our voice comes back as a "Vâng." / "Dạ." more than as its words
SELF_ECHO_SHARE = 0.6  # share of a longer phrase's words our voice just read for it to be our own voice


def self_echo(text: str, spoken: list[str]) -> bool:
    """Is `text`, heard in the target language while our voice plays, our own voice and not the meeting?
    Only a scrap of a word or two, or a phrase most of whose words our voice just read (`spoken`, the
    sentences it read lately): a participant saying something else in the target language is kept."""
    said = words(text)
    if len(said) <= SELF_ECHO_SHORT:
        return True
    read = {w for s in spoken for w in words(s)}
    return sum(w in read for w in said) >= SELF_ECHO_SHARE * len(said)


class SelfEchoFilter:
    """The listen direction's speech in the target language while our voice plays on the device it
    captures: judged a whole phrase at a time (Soniox sends final words one token at a time, and one
    word alone always looks like a scrap). Final words heard then are held until the next boundary,
    and the phrase goes on as "same", or as "same_echo" (raw log only) when it is our own voice."""

    BOUNDARY = frozenset(("src", "dst", "endpoint", "fin", "pause", "speaker", "target"))

    def __init__(self):
        self.held: list[str] = []
        self.spoken: deque = deque(maxlen=50)  # (time.monotonic(), sentence) our voice began reading

    def read(self, sentence: str):
        self.spoken.append((time.monotonic(), sentence))

    def _recent(self) -> list[str]:
        while self.spoken and time.monotonic() - self.spoken[0][0] > SELF_ECHO_KEEP_S:
            self.spoken.popleft()
        return [s for _, s in self.spoken]

    def flush(self) -> list[tuple[str, object]]:
        if not self.held:
            return []
        text = "".join(self.held)
        self.held.clear()
        return [("same_echo" if self_echo(text, self._recent()) else "same", text)]

    def feed(self, kind: str, payload, hearing: bool) -> list[tuple[str, object]]:
        """What to pass on for one event, in order. hearing: our voice plays (or just did) on the
        device the capture listens to."""
        if kind == "same" and (hearing or self.held):
            self.held.append(str(payload or ""))
            return []
        if kind == "same_partial" and hearing:  # the unstable tail: already the whole phrase so far
            return [("same_echo" if self_echo(str(payload or ""), self._recent()) else kind, payload)]
        out = self.flush() if kind in self.BOUNDARY else []
        return out + [(kind, payload)]


TRANSLATE_WAIT_S = 10.0  # hold-to-translate: longest your own voice stays off waiting for a translation


@dataclass
class Plan:
    """Everything a direction needs to start (a snapshot of the settings)."""
    src: str
    dst: str
    capture: str             # 'mic' | 'loopback' (a device) | 'system' (all but us) | 'app' (one app)
    #                          | 'cable' (the recording end of a virtual cable an app plays into)
    device: str | None       # device name ('mic'/'loopback'/'cable'), exe name ('app'); None = default
    voice_out: str           # device spec or 'none'
    voice_name: str = "Adrian"
    terms: list[str] | None = None
    translation_terms: list[dict] | None = None  # [{source, target}]
    live: soniox.Live = field(default_factory=soniox.Live)
    catch_up: float = 1.0
    ptt: Callable[[], bool] | None = None  # push-to-talk: audio passes only while this returns True
    passthrough: bool = False  # with ptt: your own voice goes to voice_out while the key is up
    own_voice: bool = False    # no translation at all: your own voice goes to voice_out, Soniox is not used
    voice_gain: float = 1.0                # translated-voice volume (1.0 = as synthesized)
    own: audio.OwnVoice | None = None      # how your own voice sounds (shared: changes apply while running)
    capture_gain: Callable[[], float] | None = None  # make up for the original voice being turned down
    # 'cable': how loud the original is played on to the speakers (0..1, "Giọng gốc"), read live
    original: Callable[[], float] | None = None
    finalize_pause: float = 0.0            # >0: close a phrase after this many s of quiet (lower latency)
    translate: bool = True                 # False: no translation requested, originals shown as captions
    record_path: str | None = None         # also save the audio sent to Soniox as a 16 kHz mono WAV
    voice_record_path: str | None = None   # also save the translated voice played, 16 kHz mono WAV (VoiceRecorder)
    diarize: bool = False                  # tell the speakers apart (listen: the meeting has many)
    repair: soniox.Repair | None = None    # translates a sentence again when its start was misheard
    # test hook: replaces live capture
    source: Callable[[], AsyncIterator[bytes]] | None = None


async def finalize_on_pause(source: AsyncIterator[bytes], pause_s: float = 0.3,
                            loud_rms: float = 200.0) -> AsyncIterator[bytes]:
    """Ask Soniox to finalize at every short pause after speech.

    Soniox otherwise waits for a long pause (max_endpoint_delay_ms) before it
    translates a phrase, so a long run-on sentence was shown up to ~4 s late.
    Measured on a 57 s talk: worst caption lag 3.9 s -> 2.1 s with no loss in
    translation quality (a shorter endpoint delay instead chopped it to pieces)."""
    import numpy as np
    quiet, spoke = 0.0, False
    async for chunk in source:
        yield chunk
        if chunk is soniox.FINALIZE or not chunk:
            spoke = spoke and chunk is not soniox.FINALIZE
            continue
        x = np.frombuffer(chunk, np.int16).astype(np.float32)
        if float(np.sqrt(np.mean(x * x))) > loud_rms:
            quiet, spoke = 0.0, True
        else:
            quiet += len(x) / soniox.IN_RATE
        if spoke and quiet >= pause_s:
            spoke = False
            yield soniox.FINALIZE


async def mark_finalize(source: AsyncIterator[bytes], on_finalize: Callable[[], None]) -> AsyncIterator[bytes]:
    """Report every finalize request sent to Soniox (for the raw event log)."""
    async for chunk in source:
        if chunk is soniox.FINALIZE:
            on_finalize()
        yield chunk


def own_voice_gate(held: Callable[[], bool], playing: Callable[[], bool], translating: dict,
                   wait_s: float | None = None) -> Callable[[], bool]:
    """Hold-to-translate: True (your own voice off) while the key is held, while what you said is
    still being translated (translating["n"] > 0), and while the translated voice plays, so the
    two never overlap. A translation stuck for wait_s no longer keeps you muted."""
    def off() -> bool:
        now = time.monotonic()
        if held():
            translating["held_at"] = now
            return True
        if playing():
            return True
        limit = TRANSLATE_WAIT_S if wait_s is None else wait_s
        return translating["n"] > 0 and now - translating["held_at"] < limit
    return off


class Recorder:
    """16 kHz mono WAV of what Soniox hears. A write error stops the recording only,
    never the translation."""

    def __init__(self, path: str, on_error: Callable[[str], None] | None = None):
        import wave
        self.on_error = on_error
        try:
            self.w = wave.open(path, "wb")
            self.w.setnchannels(1)
            self.w.setsampwidth(2)
            self.w.setframerate(soniox.IN_RATE)
        except OSError as e:
            self.w = None
            self._fail(f"Không lưu được file âm thanh: {e}")

    def _fail(self, msg: str):
        if self.on_error:
            self.on_error(msg)

    def write(self, chunk: bytes):
        if self.w and chunk and chunk is not soniox.FINALIZE:
            try:
                self.w.writeframesraw(chunk)
            except OSError as e:
                self.w = None
                self._fail(f"Ngừng lưu file âm thanh: {e}")

    def close(self):
        if self.w:
            try:
                self.w.close()  # writes the final sizes into the header
            except OSError:
                pass
            self.w = None


class VoiceRecorder:
    """16 kHz mono WAV of the translated voice, as the player plays it (at the device's rate, voices
    that overlap mixed, sped up when catching up, before the volume setting). The time the app is not speaking is kept as silence, so the file
    runs on the same clock as the recording of what was heard: second 75 in both is the same moment.
    write() is called from the player's thread; a write error stops the recording only."""

    RATE = soniox.IN_RATE
    MIN_GAP_S = 0.05  # shorter gaps are timing jitter between chunks, not a pause

    def __init__(self, path: str, in_rate: int, on_error: Callable[[str], None] | None = None,
                 clock: Callable[[], float] = time.monotonic):
        self.rec = Recorder(path, on_error)
        self.rs = audio.Resampler(in_rate, 1, self.RATE)
        self.clock = clock
        self.t0 = clock()
        self.frames = 0  # written so far
        self.closed = False
        self.lock = threading.Lock()

    def _pad_to_now(self):
        gap = int((self.clock() - self.t0) * self.RATE) - self.frames
        if gap < self.MIN_GAP_S * self.RATE:
            return  # playing back to back: the device buffer keeps the voice ahead of the clock
        self.frames += gap
        second = bytes(2 * self.RATE)
        while gap > 0:  # a long pause in one-second pieces, not one huge buffer
            n = min(gap, self.RATE)
            self.rec.write(second[:2 * n])
            gap -= n

    def write(self, pcm: bytes):
        with self.lock:
            if self.closed:  # the player's thread may still play a moment after the stop
                return
            out = self.rs.process(pcm)
            self._pad_to_now()
            self.rec.write(out)
            self.frames += len(out) // 2

    def close(self):
        with self.lock:
            if self.closed:
                return
            self.closed = True
            tail = self.rs.flush()  # the end of the last sentence, held by the resampler
            self.rec.write(tail)
            self.frames += len(tail) // 2
            self._pad_to_now()  # as long as the run: it ends with the recording of what was heard
            self.rec.close()


async def recorded(source: AsyncIterator[bytes], path: str,
                   on_error: Callable[[str], None] | None = None) -> AsyncIterator[bytes]:
    """Save exactly what Soniox hears to a WAV file (to compare engines offline)."""
    rec = Recorder(path, on_error)
    try:
        async for chunk in source:
            rec.write(chunk)
            yield chunk
    finally:
        rec.close()


async def on_demand(source: AsyncIterator[bytes], held: Callable[[], bool],
                    run: Callable[[AsyncIterator[bytes]], Awaitable[None]], *,
                    preroll_s: float = 0.3, tail_s: float = 0.3,
                    sent: Callable[[bytes], None] | None = None):
    """Push-to-translate that connects only while needed: every press of the key becomes
    one utterance, an audio stream from just before the press (preroll, so the first word
    is not lost while connecting) to tail_s after release. run(utterance) translates one
    (it opens a connection, ends when the stream ends). Utterances run one after another,
    so the translated voice keeps their order; audio of a later one waits in its queue.
    sent(chunk) sees the audio that is sent, silence for what is not (for the recording)."""
    from collections import deque
    utterances: asyncio.Queue = asyncio.Queue()

    async def stream(q: asyncio.Queue) -> AsyncIterator[bytes]:
        while (chunk := await q.get()) is not None:
            yield chunk

    async def worker():
        while True:
            q = await utterances.get()
            await run(stream(q))

    task = asyncio.create_task(worker())
    pre: deque = deque()
    pre_len = 0
    cur: asyncio.Queue | None = None
    released = 0.0
    try:
        async for chunk in source:
            if chunk is soniox.FINALIZE or not chunk:
                continue
            if task.done():  # a failure inside run() that it did not handle
                task.result()
            now = time.monotonic()
            if held():
                if cur is None:
                    cur = asyncio.Queue()
                    for c in pre:
                        cur.put_nowait(c)
                    pre.clear()
                    pre_len = 0
                    utterances.put_nowait(cur)
                cur.put_nowait(chunk)
                released = 0.0
                if sent:
                    sent(chunk)
                continue
            if cur is not None:
                released = released or now
                if now - released < tail_s:
                    cur.put_nowait(chunk)
                    if sent:
                        sent(chunk)
                    continue
                cur.put_nowait(None)  # end of this utterance: Soniox finalizes and the connection closes
                cur = None
            pre.append(chunk)
            pre_len += len(chunk)
            while pre and pre_len - len(pre[0]) >= preroll_s * soniox.IN_RATE * 2:
                pre_len -= len(pre.popleft())
            if sent:
                sent(b"\0" * len(chunk))
    finally:
        if cur is not None:
            cur.put_nowait(None)
        task.cancel()
        await asyncio.gather(task, return_exceptions=True)


async def push_to_talk(source: AsyncIterator[bytes], held: Callable[[], bool],
                       tail_s: float = 0.3) -> AsyncIterator[bytes]:
    """Pass audio only while the key is held (plus a short tail so the last word
    is not clipped), then ask Soniox to finalize at once instead of waiting for
    an endpoint."""
    talking, released, pending = False, 0.0, False
    async for chunk in source:
        if held():
            talking, pending = True, False
            yield chunk
            continue
        if talking:  # just released
            talking, released, pending = False, time.monotonic(), True
        if pending and time.monotonic() - released < tail_s:
            yield chunk
            continue
        yield b"\0" * len(chunk)
        if pending:
            pending = False
            yield soniox.FINALIZE


async def amplified(source: AsyncIterator[bytes], gain: Callable[[], float]) -> AsyncIterator[bytes]:
    """Scale the captured audio before recognition: the user's input volume, and for
    the meeting, undoing our own turning-down of the app (what is captured is the
    app's output after its Volume Mixer level, so recognition would get a quiet signal)."""
    import numpy as np
    async for chunk in source:
        g = gain()
        if chunk is soniox.FINALIZE or abs(g - 1.0) < 0.01:
            yield chunk
        else:
            x = np.frombuffer(chunk, np.int16).astype(np.float32) * g
            yield np.clip(x, -32768, 32767).astype(np.int16).tobytes()


# ~ -60 dBFS RMS, judged at the level the capture is used at (after undoing our own turning-down of
# the original, see with_fallback): process loopback hears nothing. Was 0.003 on the raw capture:
# with "Giọng gốc" at 25% a quiet stretch of a YouTube video measured ~0.001 raw (2026-11-29 logs) and
# was taken for a hidden stream, so the app moved to the speaker loopback and heard its own voice
CAPTURE_SILENT = 0.001
APP_AUDIBLE = 0.03      # ~ -30 dB mixer peak: the app is clearly playing sound


async def with_fallback(source: AsyncIterator[bytes], app_playing: Callable[[], bool],
                        fallback: Callable[[], AsyncIterator[bytes]],
                        every_s: float = 1.0, need: int = 3,
                        gain: Callable[[], float] | None = None) -> AsyncIterator[bytes]:
    """Process loopback cannot hear some streams: Teams call audio stays silent to
    it even while the Windows mixer shows Teams playing loudly. When that happens
    for `need` checks in a row, switch to `fallback` (the speaker loopback).

    gain(): what the capture is multiplied by afterwards. We turn the other apps down ourselves
    ("Giọng gốc"), and process loopback hears them after their volume: a quiet passage at 25% must
    not look like a stream it cannot hear."""
    import numpy as np
    hits, rms, last = 0, 0.0, time.monotonic()
    async for chunk in source:
        yield chunk
        if chunk:
            x = np.frombuffer(chunk, np.int16).astype(np.float32)
            rms = max(rms, float(np.sqrt(np.mean(x * x))) / 32768)
        if time.monotonic() - last >= every_s:
            g = gain() if gain else 1.0
            hidden = rms * g < CAPTURE_SILENT and await asyncio.to_thread(app_playing)
            hits = hits + 1 if hidden else 0
            rms, last = 0.0, time.monotonic()
            if hits >= need:
                break
    else:
        return
    await source.aclose()
    async for chunk in fallback():
        yield chunk


async def cable_watch(source: AsyncIterator[bytes], app_playing: Callable[[], bool], warn: Callable[[], None],
                      every_s: float = 1.0, need: int = 5) -> AsyncIterator[bytes]:
    """'cable': the cable stays silent while some app plays on the speakers for `need` checks in a
    row: it was not set to play into the cable. Said once (the sound itself is passed on unchanged)."""
    import numpy as np
    hits, rms, last, told = 0, 0.0, time.monotonic(), False
    async for chunk in source:
        yield chunk
        if told:
            continue
        if chunk:
            x = np.frombuffer(chunk, np.int16).astype(np.float32)
            rms = max(rms, float(np.sqrt(np.mean(x * x))) / 32768)
        if time.monotonic() - last >= every_s:
            hits = hits + 1 if rms < CAPTURE_SILENT and await asyncio.to_thread(app_playing) else 0
            rms, last = 0.0, time.monotonic()
            if hits >= need:
                told = True
                warn()


QUIET_APP = 0.5  # a meeting app's mixer level on the cable below this: said (not changed: it may be yours)


def cable_level_notes(relay) -> list[str]:
    """'cable': what to tell about the Volume Mixer levels on the way from the meeting app to your
    ears: our own level, put back to 100% by the relay, and a meeting app playing into the cable
    turned down (Teams' own speaker slider sets it too). Runs in a worker thread (COM)."""
    out = []
    if relay.raised is not None:
        out.append(f"Âm lượng của app trong Volume Mixer của Windows đang ở {round(relay.raised * 100)}%, "
                   f"làm tiếng cuộc họp nhỏ đi: đã đưa về 100%.")
    try:
        from . import approute, volume
        cable = approute.endpoint_id(audio.cable_input(relay.names[0]))
        quiet = {exe: v for exe, v in volume.app_levels(cable, set(proc_capture.MEETING_APPS)).items()
                 if v < QUIET_APP}
    except Exception:
        return out
    for exe, v in sorted(quiet.items()):
        who = proc_capture.MEETING_APPS.get(exe, exe)
        out.append(f"{who} đang phát vào cáp ở {round(v * 100)}% nên tiếng cuộc họp nhỏ: kéo {who} lên 100% "
                   f"trong Volume Mixer của Windows" + (" và thanh âm lượng loa trong Teams (mũi tên cạnh nút "
                                                        "Mic)" if "teams" in exe else "") + ".")
    return out


async def follow_default(relay, ev, every_s: float = 2.0):
    """'cable' with the default device: every few seconds, the original moves to a new Windows default
    device (headphones put on after translating started), and says so."""
    while True:
        await asyncio.sleep(every_s)
        try:
            res = await asyncio.to_thread(relay.follow_default)
        except Exception as e:  # the new device refused to open: back on the old one, said once
            ev("warning", f"Không phát được tiếng gốc ra thiết bị mặc định mới ({e}), vẫn phát ra "
                          f"“{relay.names[1]}”. Chọn hẳn loa / tai nghe ở mục “Phát giọng dịch vào” (tab Thiết bị).")
            continue
        if res is None:
            continue
        what, name = res
        if what == "moved":
            ev("warning", f"Tiếng gốc chuyển sang phát ra “{name}” (thiết bị mặc định mới của Windows).")
            if relay.raised is not None:
                ev("warning", f"Âm lượng của app trên “{name}” trong Volume Mixer đang ở "
                              f"{round(relay.raised * 100)}%: đã đưa về 100%.")
        else:
            ev("warning", f"Windows vừa chọn “{name}” làm thiết bị phát mặc định nhưng app chưa thấy thiết bị "
                          f"này (kết nối sau khi app mở): tiếng gốc vẫn phát ra “{relay.names[1]}”. Thoát hẳn "
                          f"app rồi mở lại để dùng “{name}”.")


def app_playing(exe: str | None) -> Callable[[], bool]:
    """Mixer check: is `exe` (None = any app but us) audibly playing right now?"""
    import os

    from . import volume

    def check() -> bool:
        p = volume.peaks()
        pids = volume.app_pids(exe) if exe else set(p) - {os.getpid()}
        return any(p.get(pid, 0.0) > APP_AUDIBLE for pid in pids)
    return check


async def metered(source: AsyncIterator[bytes], report: Callable[[float], None],
                  every_s: float = 0.1) -> AsyncIterator[bytes]:
    """Report the input level (0..1, from -60 dBFS to 0 dBFS) about every_s seconds."""
    import math

    import numpy as np
    peak, last = 0.0, 0.0
    async for chunk in source:
        if chunk is not soniox.FINALIZE and chunk:
            x = np.frombuffer(chunk, np.int16).astype(np.float32)
            rms = float(np.sqrt(np.mean(x * x))) if len(x) else 0.0
            level = max(0.0, min(1.0, (20 * math.log10(max(rms, 1.0) / 32768) + 60) / 60))
            peak = max(peak, level)
            now = time.monotonic()
            if now - last >= every_s:
                report(peak)
                peak, last = 0.0, now
        yield chunk


def same_device(loopback_name: str, out_name: str) -> bool:
    return loopback_name.replace(" [Loopback]", "").strip() == out_name.strip()


async def _settle(aw):
    """Wait until a close is done, even when cancelled meanwhile. A close that fails is dropped (a device
    or connection that fails to close is already gone): what comes after it in a cleanup still runs."""
    fut = asyncio.ensure_future(aw)
    while not fut.done():
        try:
            await asyncio.shield(fut)
        except asyncio.CancelledError:
            pass
        except Exception:
            break  # shield re-raises the close's own error: fut is done
    if not fut.cancelled():
        fut.exception()  # retrieved, so asyncio does not warn about it


async def _finish(fn, *args):
    """Run a blocking close in a thread and wait until it is done, even when cancelled meanwhile."""
    await _settle(asyncio.to_thread(fn, *args))


class Session:
    def __init__(self, api_key: str, on_event: OnEvent):
        self.api_key, self.on_event = api_key, on_event
        self.loop = asyncio.new_event_loop()
        self.tasks: dict[str, asyncio.Task] = {}
        self.players: dict[str, audio.Player] = {}
        self.plans: dict[str, Plan] = {}  # each direction's latest plan (replay reads its voice and Live)
        # per direction: the sentences each Player track is about to play (the "played" event's text)
        self.playing: dict[str, dict] = {}
        # push-to-talk runs: a TTS connection kept open for lines read again between presses
        self.replay_tts: dict[str, soniox._TTS] = {}
        self._replay_lock = asyncio.Lock()  # lines read alone (push-to-talk between presses): one at a time
        # what the listen direction recognized: the speak direction drops it when the mic hears it again
        self.echo_guard = EchoGuard()
        self.thread = threading.Thread(target=self.loop.run_forever, daemon=True, name="session")
        self.thread.start()

    # -- called from any thread

    def start(self, name: str, plan: Plan):
        plan.live.langs = (plan.src, plan.dst)  # languages switched to while running are the plan's own now
        self.loop.call_soon_threadsafe(self._start, name, plan)

    def stop(self, name: str):
        self.loop.call_soon_threadsafe(self._stop, name)

    def replay(self, name: str, text: str, lang: str, token):
        """Read `text` into the meeting in `lang` with this direction's voice (a transcript line read
        again): after the sentence being read. The outcome comes back as a `replayed` event,
        {token, text, lang} or {token, error}."""
        self.loop.call_soon_threadsafe(self._replay, name, text, lang, token)

    def set_catch_up(self, value: float):
        for p in list(self.players.values()):
            p.max_speed = value

    def set_voice_gain(self, name: str, value: float):
        if p := self.players.get(name):
            p.gain = value

    def speaking(self, name: str) -> bool:
        """The translated voice of this direction is playing now."""
        p = self.players.get(name)
        return bool(p and p.active())

    def running(self, name: str) -> bool:
        t = self.tasks.get(name)
        return bool(t and not t.done())

    def shutdown(self):
        async def stop_all():
            for name in list(self.tasks):
                self._stop(name)
            await asyncio.gather(*self.tasks.values(), return_exceptions=True)
        try:
            asyncio.run_coroutine_threadsafe(stop_all(), self.loop).result(timeout=5)
        except Exception:
            pass
        self.loop.call_soon_threadsafe(self.loop.stop)

    # -- loop thread

    @staticmethod
    def _cancel(task: asyncio.Task | None):
        # Cancel once only: a second cancel would land in _run's cleanup and skip closing the devices.
        if task and not task.done() and not task.cancelling():
            task.cancel()

    def _start(self, name: str, plan: Plan):
        self.plans[name] = plan
        old = self.tasks.get(name)
        self._cancel(old)
        self.tasks[name] = self.loop.create_task(self._run(name, plan, old))

    def _stop(self, name: str):
        self._cancel(self.tasks.get(name))

    def _replay(self, name: str, text: str, lang: str, token):
        plan, player = self.plans.get(name), self.players.get(name)
        if not self.running(name) or plan is None or player is None:
            self.on_event(name, "replayed", {"token": token, "error": "Chiều Nói không chạy, hoặc chưa chọn nơi "
                                                                       "phát giọng dịch (tab Thiết bị)."})
            return
        if plan.live.replayers:  # speak() is running: its voice worker reads it in turn
            plan.live.replayers[-1](text, lang, token)
            return
        # push-to-talk between presses: nothing is reading, a TTS stream of its own on the same player
        self.loop.create_task(self._replay_alone(name, plan, player, text, lang, token))

    def _replay_emit(self, name: str, player):
        """What a TTS reading a line again (outside speak()) emits: onto the direction's player."""
        ev = lambda kind, payload="": self.on_event(name, kind, payload)  # noqa: E731

        def emit(kind, payload):
            if kind == "audio":
                player.write(payload)
            elif kind == "tts_start":
                # its "played" event names it, as for every sentence of the direction's own run
                self.playing.setdefault(name, {}).setdefault(0, deque()).append(payload)
                player.start_sentence()
                ev("speaking", payload)
            elif kind == "tts_end":
                player.end_sentence()
            else:
                ev(kind, payload)
        return emit

    async def _replay_alone(self, name: str, plan: Plan, player, text: str, lang: str, token):
        """Push-to-talk between presses. On the connection the run keeps open for it (replay_tts): a new
        one each time cost ~1 s more (measured 2026-11-28: 1.4-1.9 s from synthesis to playing instead of
        0.6 s), else on one of its own."""
        usage.set_feature("line_replay")
        emit = self._replay_emit(name, player)
        async with self._replay_lock:  # two lines asked for at once: one after the other
            try:
                tts = self.replay_tts.get(name)
                if tts is not None:
                    await soniox._replay(tts, plan.live, emit, text, lang, token)
                else:
                    await soniox.replay_once(emit, self.api_key, plan.voice_name, plan.live, text, lang, token)
            except Exception as e:
                emit("replayed", {"token": token, "error": f"{type(e).__name__}: {e}"})

    async def _run(self, name: str, plan: Plan, previous: asyncio.Task | None):
        if previous:  # let the old run release its devices first
            await asyncio.gather(previous, return_exceptions=True)
        usage.set_feature(f"meeting_{name}")  # this task's Soniox use is counted for the direction
        ev = lambda kind, payload="": self.on_event(name, kind, payload)
        player = passthrough = relay = relay_follow = None
        translating = {"n": 0, "held_at": 0.0}  # utterances not done yet; when the key was last held
        own_voice_off = own_voice_gate(plan.ptt or (lambda: False),
                                       lambda: player is not None and player.active(), translating)

        try:
            if plan.own_voice:  # "Giọng thật": a straight line from the mic to the meeting
                if plan.voice_out == "none":
                    raise SystemExit("Giọng thật cần chọn nơi phát (CABLE Input) ở tab Thiết bị, "
                                     "mục “Phát giọng dịch vào”.")
                if plan.source is None:
                    passthrough = await asyncio.to_thread(audio.Passthrough, plan.device, plan.voice_out,
                                                          lambda: False, own=plan.own)
                    source = audio.capture("mic", plan.device, soniox.IN_RATE)
                else:
                    source = plan.source()
                ev("started", "giọng thật")
                async for _ in metered(source, lambda v: ev("level", v)):  # the level meter keeps working
                    pass
                return
            if plan.voice_out != "none" and plan.source is None:
                player = await asyncio.to_thread(audio.Player, plan.voice_out, max_speed=plan.catch_up)
                player.gain = plan.voice_gain
                if plan.voice_record_path:
                    rate = getattr(player, "rate", player.in_rate)  # the recorder gets what the device plays
                    player.recorder = VoiceRecorder(plan.voice_record_path, rate, lambda m: ev("warning", m))
                self.players[name] = player
                if plan.capture == "cable" and audio.cable_key(player.name) == audio.cable_key(plan.device or ""):
                    # e.g. "speakers" while Windows' default output is the cable itself: the translated
                    # voice would go into the cable and be translated again
                    why = ("loa mặc định của Windows đang là cáp này: vào Cài đặt Windows → Âm thanh → Đầu ra, chọn "
                           "loa hoặc tai nghe thật" if plan.voice_out == "speakers" else
                           "chọn loa hoặc tai nghe thật ở mục “Phát giọng dịch vào” (tab Thiết bị)")
                    raise SystemExit(f"Giọng dịch không thể phát vào chính cáp đang thu ({player.name}): {why}.")
                if plan.ptt:  # lines read again between presses: on a connection already open
                    rt = soniox._TTS(self._replay_emit(name, player), self.api_key, plan.dst,
                                     soniox.Voices(plan.voice_name).main, plan.live)
                    rt.start()  # keep-alives only (not billed) until a line is read
                    self.replay_tts[name] = rt
                if plan.ptt and plan.passthrough:
                    try:  # the meeting hears you as you are, except while translating (see own_voice_off)
                        passthrough = await asyncio.to_thread(audio.Passthrough, plan.device, plan.voice_out,
                                                              own_voice_off, own=plan.own)
                    except (Exception, SystemExit) as e:
                        ev("warning", f"Không chuyển được giọng gốc vào {plan.voice_out}: {e}")

            # the languages the app was last told of (captions, transcript labels): with push-to-talk a
            # press opens its own connection in live.langs, a switch between presses is told before it
            shown = {"langs": (plan.src, plan.dst)}
            # the sentences each Player track is about to play, in order: the "played" event (raw log)
            # says which one went out and when, to measure the real wait (tools/measure_overlap.py)
            playing: dict[int, deque] = self.playing.setdefault(name, {})
            playing.clear()
            if player:
                def on_played(track, tempo, at):  # Player's thread
                    texts = playing.get(track)
                    text = texts.popleft() if texts else ""
                    ev("played", {"track": track, "tempo": round(tempo, 3), "text": text,
                                  "delay": round(max(0.0, at - time.monotonic()), 3)})
                player.on_played = on_played

            # our voice plays on the device the capture listens to: what is left of it after the echo
            # subtraction is heard by Soniox as speech in the target language (a "Vâng." after nearly
            # every sentence, "same"). Set by loopback() below.
            self_heard = {"on": False}
            self_filter = SelfEchoFilter()

            def hearing_self() -> bool:
                return bool(self_heard["on"] and player and (
                    player.active() or time.monotonic() - getattr(player, "busy_until", 0.0) < SELF_ECHO_TAIL_S))

            def emit(kind, payload):
                if name == "listen" and self_heard["on"]:
                    hearing = kind in ("same", "same_partial") and hearing_self()
                    for k, p in self_filter.feed(kind, payload, hearing):
                        deliver(k, p)
                    return
                deliver(kind, payload)

            def deliver(kind, payload):
                if kind == "target":
                    shown["langs"] = tuple(payload)
                track = 0
                if kind in ("audio", "tts_start", "tts_end") and isinstance(payload, tuple):
                    track, payload = payload  # a voice of its own (soniox._Tracks, Live.overlap)
                if kind == "audio":
                    if player:
                        player.write(payload, track)
                elif kind == "tts_start":
                    if player:
                        player.overlap = plan.live.overlap  # mixing and left / right, read live
                        playing.setdefault(track, deque()).append(payload)
                        self_filter.read(str(payload or ""))
                        player.start_sentence(track)
                    ev("speaking", payload)
                elif kind == "tts_end":
                    if player:
                        player.end_sentence(track)
                else:
                    if name == "listen":
                        if kind in ("src", "same") and not timed["on"]:  # no audio times: as it arrives
                            self.echo_guard.heard(payload)
                        elif kind in ("src_partial", "dst_partial") and payload and not timed["on"]:
                            self.echo_guard.activity()  # someone in the meeting is speaking now
                        elif kind == "endpoint":
                            self.echo_guard.boundary()
                    ev(kind, payload)

            # when each word was said (soniox.OnTokens): the echo check compares audio times
            timed = {"on": False}

            def on_tokens(finals, heard):
                timed["on"] = True
                if name == "listen":
                    for text, a, b in finals:
                        self.echo_guard.heard(text, start=a, end=b)
                    for a, b in heard:  # unstable words too: someone in the meeting is speaking
                        self.echo_guard.heard_speech(a, b)
                elif finals:  # the speak direction: captions and transcript judge its words by these times
                    ev("span", (min(a for _, a, _ in finals), max(b for _, _, b in finals)))

            echo_check = self.echo_guard.is_echo if name == "speak" else None

            async def loopback(spec, note: str = ""):
                """Speaker loopback. When our own voice plays on that same device, it is
                subtracted from the capture (mt/echo.py), so the meeting stays audible."""
                src = audio.capture("loopback", spec, soniox.IN_RATE)
                cap_name = await asyncio.to_thread(audio.device_name, "loopback", spec)
                if player and same_device(cap_name, player.name):
                    player.echo_ref = echo.Reference()
                    self_heard["on"] = True
                    src = echo.cancel_echo(src, player.echo_ref)
                if note.strip():
                    ev("warning", note.strip())
                async for c in src:
                    yield c

            if plan.source is not None:
                source = plan.source()
            elif plan.capture in ("system", "app"):
                exe = plan.device if plan.capture == "app" else None
                source = proc_capture.capture(soniox.IN_RATE, app=exe)
                who = proc_capture.MEETING_APPS.get(exe or "", exe or "Ứng dụng họp")
                source = with_fallback(
                    source, app_playing(exe),
                    lambda: loopback(None, f"{who} không cho thu riêng âm thanh cuộc gọi, app đã chuyển "
                                           "sang nghe từ loa mặc định của Windows."),
                    gain=plan.capture_gain)
            elif plan.capture == "loopback":
                source = loopback(plan.device)
            elif plan.capture == "cable":
                # the app plays into the cable, nothing of it reaches the speakers: the relay plays it on
                # (turned down by us, not by Windows), Soniox gets the cable at full volume
                out = plan.voice_out if plan.voice_out != "none" else "speakers"
                relay = await asyncio.to_thread(audio.Relay, plan.device, out, plan.original or (lambda: 1.0))
                ev("warning", f"Tiếng gốc của cuộc họp phát ra “{relay.names[1]}”"
                              + (" (thiết bị mặc định của Windows, đổi theo khi bạn đổi thiết bị mặc định)."
                                 if relay.follow else "."))
                for note in await asyncio.to_thread(cable_level_notes, relay):
                    ev("warning", note)
                if relay.follow:
                    relay_follow = asyncio.create_task(follow_default(relay, ev))
                source = cable_watch(audio.capture("mic", plan.device, soniox.IN_RATE), app_playing(None),
                                     lambda: ev("warning", f"Cáp ảo chưa có tiếng trong khi máy đang phát âm thanh: "
                                                           f"đặt đầu ra của ứng dụng họp / trình duyệt là "
                                                           f"“{audio.cable_input(relay.names[0])}” (Teams: chọn "
                                                           f"loa này trong Cài đặt → Thiết bị, hoặc mũi tên cạnh "
                                                           f"nút Mic khi đang họp; chọn tai nghe ở đó thì app "
                                                           f"không nghe được cuộc họp)."))
            else:
                source = audio.capture(plan.capture, plan.device, soniox.IN_RATE)
            if plan.capture_gain:
                source = amplified(source, plan.capture_gain)
            source = metered(source, lambda v: ev("level", v))  # before push-to-talk: the mic shows even when muted
            if plan.ptt:  # connect to Soniox only while the key is held: nothing is billed in between
                rec = Recorder(plan.record_path, lambda m: ev("warning", m)) if plan.record_path else None
                failed = False

                async def one(utterance):
                    nonlocal failed
                    ev("connect", "")  # raw log: a connection per press
                    langs = tuple(plan.live.langs or (plan.src, plan.dst))
                    if langs != shown["langs"]:  # switched since the last press: say so, as a switch mid-press does
                        emit("target", langs)
                    translating["n"] += 1
                    try:
                        await soniox.speak(utterance, emit, api_key=self.api_key, src=plan.src, dst=plan.dst,
                                           voice=plan.voice_name, terms=plan.terms, live=plan.live,
                                           translate=plan.translate, translation_terms=plan.translation_terms,
                                           echo=echo_check, diarize=plan.diarize, on_tokens=on_tokens,
                                           repair=plan.repair)
                    except Exception as e:  # this press failed; the next one tries again
                        failed = True
                        ev("error", f"{type(e).__name__}: {e}")
                        return
                    finally:
                        translating["n"] -= 1
                    if failed:
                        failed = False
                        ev("started", plan.src + "→" + plan.dst)  # working again
                ev("started", plan.src + "→" + plan.dst)
                try:
                    await on_demand(source, plan.ptt, one, sent=rec.write if rec else None)
                finally:
                    if rec:
                        rec.close()
                return
            if plan.finalize_pause > 0:
                source = finalize_on_pause(source, plan.finalize_pause)
            if plan.record_path:
                source = recorded(source, plan.record_path, lambda m: ev("warning", m))
            source = mark_finalize(source, lambda: ev("finalize"))
            ev("started", plan.src + "→" + plan.dst)
            await soniox.speak(source, emit, api_key=self.api_key, src=plan.src, dst=plan.dst,
                               voice=plan.voice_name, terms=plan.terms, live=plan.live, translate=plan.translate,
                               translation_terms=plan.translation_terms, echo=echo_check, diarize=plan.diarize,
                               on_tokens=on_tokens, repair=plan.repair)
        except asyncio.CancelledError:
            pass
        except SystemExit as e:  # device lookup errors from mt.audio
            ev("error", str(e))
        except Exception as e:
            ev("error", f"{type(e).__name__}: {e}")
        finally:
            # A cancel can still arrive here (a run that ended by itself is cancelled once by Stop/Start):
            # it must not skip closing the devices, and the next run waits for this task to finish.
            try:
                await asyncio.sleep(0.1)  # let the capture generator's cleanup run
            except asyncio.CancelledError:
                pass
            if passthrough:
                await _finish(passthrough.close)
            if relay_follow:  # stopped before the relay closes: it may be moving the relay's output
                relay_follow.cancel()
                await asyncio.gather(relay_follow, return_exceptions=True)
            if relay:
                await _finish(relay.close)
            rt = self.replay_tts.pop(name, None)
            if rt is not None:  # closed even when a cancel arrives meanwhile, or when closing fails
                await _settle(rt.close())
            if player:
                self.players.pop(name, None)
                await _finish(player.close, False)
                if player.recorder is not None:
                    player.recorder.close()
            ev("stopped")

"""Audio I/O.

Live capture/playback uses PyAudioWPatch (Windows, WASAPI incl. loopback).
WAV file input works on any OS, which is what the offline comparison uses.
All audio leaving this module is PCM16 mono at the rate the engine asks for.
"""
from __future__ import annotations

import asyncio
import queue
import sys
import threading
import time
import wave
from collections import deque
from typing import AsyncIterator, Callable

import numpy as np
import soxr


def _pa():
    try:
        import pyaudiowpatch as pyaudio
    except ImportError as e:  # pragma: no cover - Windows only
        raise SystemExit(
            "Live audio needs PyAudioWPatch (Windows only): pip install PyAudioWPatch\n"
            "On other systems use --file <wav> and --out none."
        ) from e
    return pyaudio


# PortAudio's Pa_Initialize / Pa_Terminate (PyAudio() / terminate()) are not thread-safe. Start opens
# several devices at once from worker threads (players, passthrough, capture), and two of these
# running together crashed the whole app (access violation inside PyAudio()).
_PA_LOCK = threading.RLock()


def _new_pa():
    pyaudio = _pa()
    com_init()
    with _PA_LOCK:
        return pyaudio.PyAudio()


def com_init():
    """Initialize COM for this thread before WASAPI is used (PortAudio here, mt.volume, ...).

    Worker threads join the multithreaded apartment: otherwise a device opened from one thread
    (the passthrough's mic) could not be opened again from another (the session's mic capture):
    "Unanticipated host error" (-9999). The main (Tk) thread stays apartment-threaded: Tk's file
    dialogs need that, and under MTA askdirectory never showed and hung the app. Audio streams
    are only opened on worker threads. A thread already initialized keeps its mode (harmless)."""
    if sys.platform == "win32":
        import ctypes
        main = threading.current_thread() is threading.main_thread()
        ctypes.windll.ole32.CoInitializeEx(None, 0x2 if main else 0x0)  # APARTMENTTHREADED / MULTITHREADED


def _end_pa(p):
    with _PA_LOCK:
        p.terminate()


class Resampler:
    """Streaming int16 converter: any rate / channel count -> mono at out_rate."""

    def __init__(self, in_rate: int, in_channels: int, out_rate: int):
        self.ch = in_channels
        self.rs = None if in_rate == out_rate else soxr.ResampleStream(in_rate, out_rate, 1, dtype="int16")

    def process(self, data: bytes) -> bytes:
        x = np.frombuffer(data, dtype=np.int16)
        if self.ch > 1:
            x = x[: len(x) // self.ch * self.ch].reshape(-1, self.ch)
            x = x.astype(np.int32).mean(axis=1).astype(np.int16)
        if self.rs is not None:
            x = self.rs.resample_chunk(x)
        return x.tobytes()

    def flush(self) -> bytes:
        """What the resampler still holds (a few ms): call once, at the end of the stream."""
        if self.rs is None:
            return b""
        return self.rs.resample_chunk(np.zeros(0, dtype=np.int16), last=True).tobytes()


# ---------------------------------------------------------------- devices

def _wasapi_devices(p, pyaudio):
    api = p.get_host_api_info_by_type(pyaudio.paWASAPI)
    devs = [p.get_device_info_by_index(i) for i in range(p.get_device_count())]
    return api, [d for d in devs if d["hostApi"] == api["index"]]


def devices() -> dict[str, list[str]]:
    """WASAPI device names by kind ('mic', 'loopback', 'out'), default first."""
    pyaudio = _pa()
    p = _new_pa()
    try:
        api, devs = _wasapi_devices(p, pyaudio)
        out: dict[str, list[str]] = {"mic": [], "loopback": [], "out": []}
        for d in devs:
            if d.get("isLoopbackDevice"):
                kind = "loopback"
            elif d["maxInputChannels"] > 0:
                kind = "mic"
            else:
                kind = "out"
            default = d["index"] in (api["defaultInputDevice"], api["defaultOutputDevice"])
            (out[kind].insert(0, d["name"]) if default else out[kind].append(d["name"]))
        return out
    finally:
        _end_pa(p)


def device_name(kind: str, spec: str | None) -> str:
    """Resolve a spec the way capture()/Player do, without opening a stream."""
    pyaudio = _pa()
    p = _new_pa()
    try:
        return find_device(p, pyaudio, kind, None if spec == "speakers" else spec)["name"]
    finally:
        _end_pa(p)


def list_devices():
    pyaudio = _pa()
    p = _new_pa()
    try:
        api, devs = _wasapi_devices(p, pyaudio)
        print(f"{'idx':>4}  {'kind':<9} {'rate':>6}  name")
        for d in devs:
            if d.get("isLoopbackDevice"):
                kind = "loopback"
            elif d["maxInputChannels"] > 0:
                kind = "mic"
            else:
                kind = "out"
            mark = " *" if d["index"] in (api["defaultInputDevice"], api["defaultOutputDevice"]) else ""
            print(f"{d['index']:>4}  {kind:<9} {int(d['defaultSampleRate']):>6}  {d['name']}{mark}")
        print("\n* = default device. Pass idx or part of the name to --device / --mic / --out.")
    finally:
        _end_pa(p)


def best_match(names: list[str], spec: str) -> int | None:
    """Index of the name a saved device spec means: the same name, else one starting with it, else
    one containing it (case-insensitive). "CABLE Input" must find "CABLE Input (VB-Audio Virtual
    Cable)", not "Hi-Fi Cable Input (VB-Audio Hi-Fi Cable)" listed before it."""
    s = spec.lower()
    low = [n.lower() for n in names]
    for test in (lambda n: n == s, lambda n: n.startswith(s), lambda n: s in n):
        for i, n in enumerate(low):
            if test(n):
                return i
    return None


def find_device(p, pyaudio, kind: str, spec: str | None) -> dict:
    """kind: 'mic' | 'loopback' | 'out'. spec: None (default), index, or name substring."""
    api, devs = _wasapi_devices(p, pyaudio)

    def ok(d):
        loop = bool(d.get("isLoopbackDevice"))
        if kind == "loopback":
            return loop
        if kind == "mic":
            return d["maxInputChannels"] > 0 and not loop
        return d["maxOutputChannels"] > 0

    cands = [d for d in devs if ok(d)]
    if spec and spec.isdigit():
        for d in cands:
            if d["index"] == int(spec):
                return d
        raise SystemExit(f"Device #{spec} is not a WASAPI '{kind}' device. Run: python main.py devices")
    if spec:
        i = best_match([d["name"] for d in cands], spec)
        if i is not None:
            return cands[i]
        raise SystemExit(f"No '{kind}' device matching '{spec}'. Run: python main.py devices")
    if kind == "mic":
        return p.get_device_info_by_index(api["defaultInputDevice"])
    speakers = p.get_device_info_by_index(api["defaultOutputDevice"])
    if kind == "out":
        return speakers
    for d in cands:  # loopback twin of the default speakers
        if speakers["name"] in d["name"]:
            return d
    raise SystemExit("No loopback device found for the default speakers.")


# ---------------------------------------------------------------- sources

async def capture(kind: str, spec: str | None, out_rate: int, chunk_ms: int = 100) -> AsyncIterator[bytes]:
    """Live capture from a mic or from system audio (loopback).

    WASAPI loopback delivers nothing while the system is silent, so gaps are
    filled with silence: both APIs expect a continuous stream.
    """
    pyaudio = _pa()
    p = _new_pa()
    loop = asyncio.get_running_loop()
    q: asyncio.Queue[bytes] = asyncio.Queue()

    def cb(data, frames, tinfo, status):
        loop.call_soon_threadsafe(q.put_nowait, data)
        return (None, pyaudio.paContinue)

    try:
        dev = find_device(p, pyaudio, kind, spec)
        rate, ch = int(dev["defaultSampleRate"]), int(dev["maxInputChannels"])
        rs = Resampler(rate, ch, out_rate)
        stream = p.open(format=pyaudio.paInt16, channels=ch, rate=rate, input=True,
                        input_device_index=dev["index"],
                        frames_per_buffer=rate * chunk_ms // 1000, stream_callback=cb)
    except BaseException:
        _end_pa(p)
        raise
    print(f"[audio] {kind}: {dev['name']} ({rate} Hz, {ch} ch)", file=sys.stderr)
    silence = b"\0" * (out_rate * 2 * 250 // 1000)
    try:
        while True:
            try:
                data = await asyncio.wait_for(q.get(), 0.25)
            except asyncio.TimeoutError:
                yield silence
                continue
            yield rs.process(data)
    finally:
        stream.stop_stream()
        stream.close()
        _end_pa(p)


async def wav_source(path: str, out_rate: int, chunk_ms: int = 100, tail_s: float = 2.0) -> AsyncIterator[bytes]:
    """Streams a PCM16 WAV at real-time pace, then a short silent tail so the
    last sentence gets endpointed before the stream is closed."""
    with wave.open(path, "rb") as w:
        if w.getsampwidth() != 2:
            raise SystemExit("WAV must be 16-bit PCM (ffmpeg -i in.m4a -ac 1 -ar 16000 -c:a pcm_s16le out.wav)")
        rate, ch = w.getframerate(), w.getnchannels()
        rs = Resampler(rate, ch, out_rate)
        step = chunk_ms / 1000
        t0, n = time.monotonic(), 0
        while data := w.readframes(rate * chunk_ms // 1000):
            yield rs.process(data)
            n += 1
            if (delay := t0 + n * step - time.monotonic()) > 0:
                await asyncio.sleep(delay)
    silence = b"\0" * (out_rate * 2 * chunk_ms // 1000)
    for _ in range(int(tail_s / step)):
        yield silence
        await asyncio.sleep(step)


# ---------------------------------------------------------------- passthrough

class Gate:
    """Smooth on/off gain for the original voice: a short fade instead of a click,
    and it stays closed for `hold_s` after `closed()` was last true (the end of a word
    spoken while the key was held must not leak out untranslated)."""

    def __init__(self, closed, rate: int, fade_s: float = 0.015, hold_s: float = 0.3):
        self.closed, self.rate, self.hold_s = closed, rate, hold_s
        self.step = 1.0 / max(1, int(fade_s * rate))
        self.g, self.last_closed = 1.0, -1e9

    def apply(self, x: np.ndarray) -> np.ndarray:
        """x: float32 mono samples; returns them with the gate's gain applied."""
        now = time.monotonic()
        if self.closed():
            self.last_closed = now
        target = 0.0 if now - self.last_closed < self.hold_s else 1.0
        if self.g == target:
            return x if target else np.zeros_like(x)
        ramp = self.g + np.arange(1, len(x) + 1) * (self.step if target > self.g else -self.step)
        ramp = np.clip(ramp, 0.0, 1.0)
        self.g = float(ramp[-1])
        return x * ramp


class VoiceGate:
    """Keeps sounds from the rest of the room out of your own voice before AutoLevel raises it.

    Measured: what the mic picks up besides you is mostly other voices, a TV or the meeting from a
    speaker (speech-like, ~150-2000 Hz, swinging 30 dB), which no spectral noise filter can take
    out without hurting your voice. What separates them is distance: your voice at the mic is much
    louder. So the gate follows your voice level and turns down by `cut_db` whatever stays more than
    `below_db` under it (far sounds, the gaps between your words); it opens at once when you speak
    and holds `hold_s` so the ends of words are kept. Not a full mute: the sound does not chop."""

    FLOOR = 10 ** (-60 / 20)  # never treat anything quieter than this as voice
    RELAX_AFTER_S, RELAX_DB_S = 5.0, 0.5  # shut longer than this: the voice estimate drifts down 0.5 dB/s

    def __init__(self, rate: int, below_db: float = 14.0, cut_db: float = 24.0, hold_s: float = 0.15,
                 open_s: float = 0.005, close_s: float = 0.08):
        self.rate, self.hold_s = rate, hold_s
        self.below = 10 ** (-below_db / 20)
        self.cut = 10 ** (-cut_db / 20)
        self.voice = 10 ** (-35 / 20)  # your voice level: a first guess, learned while you speak
        self.heard: deque[float] = deque(maxlen=600)  # levels of the last ~6 s that opened the gate
        self.open_step = 1.0 / max(1, int(open_s * rate))
        self.close_step = 1.0 / max(1, int(close_s * rate))
        self.g, self.t, self.last_voice = 1.0, 0.0, -1e9
        self.open = True

    def apply(self, x: np.ndarray) -> np.ndarray:
        """x: float32 mono samples of one block."""
        if len(x) == 0:
            return x
        dt = len(x) / self.rate
        self.t += dt
        rms = float(np.sqrt(np.mean(x * x)))
        threshold = max(self.FLOOR, self.voice * self.below)
        if rms > threshold:
            self.last_voice = self.t
            # your level: a percentile of what opened the gate lately, so a knock or a cough (a few
            # blocks among hundreds) barely moves it; it used to jump to the knock's level and keep
            # normal speech shut out for good. Silence never lowers it to the room's level...
            self.heard.append(rms)
            if len(self.heard) >= 20:
                # 80th: high enough that far voices stay under the bar (-24 dB when 20 dB quieter than
                # you), low enough that a 300 ms cough (5% of the window) does not lift it (90th did)
                self.voice = max(self.FLOOR / self.below, float(np.percentile(self.heard, 80)))
        elif self.t - self.last_voice > self.RELAX_AFTER_S:
            # ...except slowly after a long while shut: whatever happened, it can never stay stuck
            self.voice = max(self.FLOOR / self.below, self.voice * 10 ** (-self.RELAX_DB_S * dt / 20))
        self.open = self.t - self.last_voice < self.hold_s
        target = 1.0 if self.open else self.cut
        if self.g == target:
            return x if target == 1.0 else x * target
        step = self.open_step if target > self.g else -self.close_step
        ramp = np.clip(self.g + np.arange(1, len(x) + 1, dtype=np.float32) * step,
                       min(self.g, target), max(self.g, target))
        self.g = float(ramp[-1])
        return x * ramp


class AutoLevel:
    """Brings a quiet mic up to the loudness of the translated voice (Soniox TTS speaks at about
    -18 dBFS; a USB mic often gives -35). Only speech moves the gain, so silence and pauses
    never pump the noise up; a mic that is loud enough is left alone (gain >= 1); a peak
    limiter keeps the result from clipping."""

    TARGET = 10 ** (-14 / 20)   # for the voiced parts: speech then averages about -20 dBFS, like the TTS
    MAX_GAIN = 10 ** (20 / 20)  # +20 dB at most
    SPEECH = 10 ** (-50 / 20)   # quieter blocks are pauses / room noise: the gain stays put
    LIMIT = 0.9

    def __init__(self, block_s: float = 0.01):
        self.level = self.TARGET          # running loudness of the voiced parts of speech
        self.gain = 1.0
        # rises in ~100 ms, falls in ~1.5 s: follows the voiced parts, not the tails of words
        self.k_up, self.k_down = min(1.0, block_s / 0.1), min(1.0, block_s / 1.5)
        self.k_gain = min(1.0, block_s / 0.2)   # ~200 ms to change the gain

    def apply(self, x: np.ndarray, learn: bool = True) -> np.ndarray:
        """x: float32 mono samples (-1..1) of one block. learn=False (the VoiceGate is closed: not
        your voice) applies the gain without letting that sound change it."""
        if len(x) == 0:
            return x
        rms = float(np.sqrt(np.mean(x * x)))
        if learn and rms > self.SPEECH:
            self.level += (rms - self.level) * (self.k_up if rms > self.level else self.k_down)
            want = min(self.MAX_GAIN, max(1.0, self.TARGET / max(self.level, 1e-6)))
            self.gain += (want - self.gain) * self.k_gain
        y = x * self.gain
        peak = float(np.abs(y).max())
        return y * (self.LIMIT / peak) if peak > self.LIMIT else y


class OwnVoice:
    """How your own voice sounds in the meeting (settings: Giọng dịch tab). One shared object that
    every Passthrough reads in each audio callback, so a change applies at once while running."""

    def __init__(self, volume: float = 1.0, auto_level: bool = True, reduce_room: bool = True):
        self.volume = volume            # 0..2, after the automatic level
        self.auto_level = auto_level    # AutoLevel: as loud as the translated voice
        self.reduce_room = reduce_room  # VoiceGate: the rest of the room stays down


class Passthrough:
    """Your own voice, straight from the mic to the output device (the virtual cable),
    while `closed()` is False. Kept separate from the 16 kHz stream sent to Soniox:
    full quality and ~30 ms of delay, so talking normally in the meeting feels normal."""

    MAX_LAG_S = 0.12  # a slow output drops old audio instead of drifting behind

    def __init__(self, mic: str | None, out: str | None, closed, gain: float = 1.0, own: OwnVoice | None = None):
        self.own = own or OwnVoice()
        pyaudio = _pa()
        self.p = _new_pa()
        try:
            src = find_device(self.p, pyaudio, "mic", mic)
            dst = find_device(self.p, pyaudio, "out", None if out == "speakers" else out)
            in_rate, self.in_ch = int(src["defaultSampleRate"]), int(src["maxInputChannels"])
            self.rate, self.out_ch = int(dst["defaultSampleRate"]), int(dst["maxOutputChannels"])
            self.rs = None if in_rate == self.rate else soxr.ResampleStream(in_rate, self.rate, 1, dtype="float32")
            self.gate = Gate(closed, self.rate)
            self.gain = gain
            self.voice_gate = VoiceGate(self.rate)  # the rest of the room stays down...
            self.level = AutoLevel()                # ...when your voice is raised to the translated one's level
            self.buf = np.zeros(0, np.float32)
            self.lock = threading.Lock()
            frames = self.rate // 100  # 10 ms
            self.out = self.p.open(format=pyaudio.paInt16, channels=self.out_ch, rate=self.rate, output=True,
                                   output_device_index=dst["index"], frames_per_buffer=frames,
                                   stream_callback=self._play)
            self.inp = self.p.open(format=pyaudio.paInt16, channels=self.in_ch, rate=in_rate, input=True,
                                   input_device_index=src["index"], frames_per_buffer=in_rate // 100,
                                   stream_callback=self._heard)
        except Exception:
            _end_pa(self.p)
            raise
        self.names = (src["name"], dst["name"])
        print(f"[audio] passthrough: {src['name']} -> {dst['name']}", file=sys.stderr)

    def _heard(self, data, frames, tinfo, status):
        x = np.frombuffer(data, np.int16).astype(np.float32) / 32768
        if self.in_ch > 1:
            x = x[: len(x) // self.in_ch * self.in_ch].reshape(-1, self.in_ch).mean(axis=1)
        if self.rs is not None:
            x = self.rs.resample_chunk(x)
        own, learn = self.own, True
        if own.reduce_room:
            x = self.voice_gate.apply(x)
            learn = self.voice_gate.open
        if own.auto_level:
            x = self.level.apply(x, learn=learn)
        with self.lock:
            self.buf = np.concatenate([self.buf, x])[-int(self.MAX_LAG_S * self.rate):]
        return (None, _pa().paContinue)

    def _play(self, data, frames, tinfo, status):
        with self.lock:
            x, self.buf = self.buf[:frames], self.buf[frames:]
        if len(x) < frames:
            x = np.concatenate([x, np.zeros(frames - len(x), np.float32)])
        x = self.gate.apply(x) * (self.gain * self.own.volume)
        peak = float(np.abs(x).max()) if len(x) else 0.0
        if peak > AutoLevel.LIMIT:  # a volume above 100% must not clip
            x = x * (AutoLevel.LIMIT / peak)
        pcm = np.clip(x * 32767, -32768, 32767).astype(np.int16)
        return (np.repeat(pcm[:, None], self.out_ch, axis=1).tobytes(), _pa().paContinue)

    def close(self):
        for s in (self.inp, self.out):
            try:
                s.stop_stream()
                s.close()
            except Exception:
                pass
        _end_pa(self.p)


def cable_key(name: str) -> str:
    """The two ends of one virtual cable share a name but for Input / Output:
    "CABLE-A Output (VB-Audio Cable A)" and "CABLE-A Input (VB-Audio Cable A)" -> one key."""
    import re
    return " ".join(re.sub(r"\b(input|output)\b", " ", name.lower()).split())


def cable_input(name: str) -> str:
    """The playback end of the cable whose recording end is `name` (what an app must play into)."""
    import re
    return re.sub(r"\bOutput\b", "Input", name, count=1)


def _windows_default_out() -> str:
    """The Windows default output device's name now (mt.approute asks Windows through COM)."""
    from .approute import default_device
    return default_device()


def _raise_own() -> float | None:
    """Our Volume Mixer level back to 100% (mt.volume.raise_own); never fails the sound."""
    try:
        from .volume import raise_own
        return raise_own()
    except Exception:
        return None


class Relay:
    """The original sound, from the recording end of a virtual cable to the speakers, at a volume
    of the app's own ("Giọng gốc"). The meeting app or browser plays into the cable instead of the
    speakers: the 16 kHz stream for Soniox is taken from the same cable at full volume (a capture
    of its own), and the translated voice never goes into the cable, so it cannot be heard back.

    Keeps the channels (stereo video sound stays stereo), ~30 ms of delay like Passthrough, and
    follows level() block by block with a short ramp: turning down while the translated voice
    speaks has no click and no pumping. level() runs on the audio thread: it must be quick.

    out None / "speakers": the Windows default device, asked of Windows (PortAudio keeps the one it
    saw when it started), and follow_default() moves the sound to a new default while it runs: the
    Bluetooth headphones put on after translating started."""

    MAX_LAG_S = 0.12  # a slow output drops old audio instead of drifting behind
    RAMP_S = 0.05     # ~50 ms from one level to the next

    def __init__(self, cable: str, out: str | None, level: Callable[[], float],
                 default_name: Callable[[], str] | None = None):
        pyaudio = _pa()
        self.p = _new_pa()
        self.level_fn = level
        self.follow = out in (None, "speakers")
        self.default_name = default_name or _windows_default_out
        try:
            src = find_device(self.p, pyaudio, "mic", cable)
            self.cable = src["name"]
            dst = self._default_dst() if self.follow else None
            dst = dst or find_device(self.p, pyaudio, "out", None if self.follow else out)
            if cable_key(src["name"]) == cable_key(dst["name"]):
                raise SystemExit(f"Âm thanh gốc không thể phát lại vào chính cáp {dst['name']}: chọn loa hoặc "
                                 "tai nghe thật ở mục “Phát giọng dịch vào” (tab Thiết bị).")
            self.in_rate, self.in_ch = int(src["defaultSampleRate"]), int(src["maxInputChannels"])
            self.ch = 2 if self.in_ch >= 2 else 1  # what is carried in between (stereo kept)
            self.g = float(level())
            self.lock = threading.Lock()
            self.out = None
            self._open_out(dst)
            self.inp = self.p.open(format=pyaudio.paInt16, channels=self.in_ch, rate=self.in_rate, input=True,
                                   input_device_index=src["index"], frames_per_buffer=self.in_rate // 100,
                                   stream_callback=self._heard)
        except BaseException:
            if getattr(self, "out", None) is not None:
                self.out.close()
            _end_pa(self.p)
            raise
        self.names = (src["name"], dst["name"])
        self._dst = dst
        self._switch = threading.Lock()  # follow_default() and close() never run at the same time
        self._closed = False
        self.raised = _raise_own()  # our mixer level was below 100% (that level), or None
        self._unknown = ""  # a default device not to try again (follow_default): said once
        print(f"[audio] relay: {src['name']} -> {dst['name']} ({self.ch} ch)", file=sys.stderr)

    def _default_dst(self, name: str | None = None) -> dict | None:
        """The PortAudio output device that is the Windows default now (None: not among them)."""
        try:
            name = self.default_name() if name is None else name
        except OSError:
            return None
        if not name:
            return None
        outs = [d for d in _wasapi_devices(self.p, _pa())[1]
                if d["maxOutputChannels"] > 0 and not d.get("isLoopbackDevice")]
        return next((d for d in outs if d["name"] == name), None)

    def _close_out(self):
        if self.out is not None:
            try:
                self.out.stop_stream()
                self.out.close()
            except Exception:
                pass
            self.out = None

    def _open_out(self, dst: dict):
        """Play on dst from now on: its rate and channels, the resampler to it, an empty buffer."""
        pyaudio = _pa()
        rate, out_ch = int(dst["defaultSampleRate"]), int(dst["maxOutputChannels"])
        with self.lock:  # _heard (the cable's thread) resamples to self.rate under the same lock
            self.rate, self.out_ch = rate, out_ch
            self.rs = (None if self.in_rate == rate
                       else soxr.ResampleStream(self.in_rate, rate, self.ch, dtype="float32"))
            self.step = 1.0 / max(1, int(self.RAMP_S * rate))
            self.buf = np.zeros((0, self.ch), np.float32)
        self.out = self.p.open(format=pyaudio.paInt16, channels=out_ch, rate=rate, output=True,
                               output_device_index=dst["index"], frames_per_buffer=rate // 100,
                               stream_callback=self._play)

    def follow_default(self) -> tuple[str, str] | None:
        """With the default device: the Windows default changed since the last call, so play there.
        Returns ("moved", name), ("unknown", name) when PortAudio does not know that device (connected
        after the app started: only a new start sees it; said once), or None (nothing to do). The
        cable itself as the default is not followed (the sound would go round in it)."""
        if not self.follow:
            return None
        with self._switch:
            return None if self._closed else self._follow_default()

    def _follow_default(self):
        try:
            name = self.default_name()
        except OSError:
            return None
        if (not name or name == self.names[1] or name == self._unknown
                or cable_key(name) == cable_key(self.cable)):
            return None
        dst = self._default_dst(name)
        if dst is None:
            self._unknown = name  # said once; a device that fails to open below is not tried again either
            return ("unknown", name)
        self._close_out()
        try:
            self._open_out(dst)
        except Exception:
            self._unknown = name
            self._close_out()
            self._open_out(self._dst)  # back where it played
            raise
        self._dst, self._unknown = dst, ""
        self.names = (self.names[0], dst["name"])
        self.raised = _raise_own()  # Windows keeps our mixer level per device: the new one's too
        print(f"[audio] relay: now -> {dst['name']}", file=sys.stderr)
        return ("moved", dst["name"])

    def _heard(self, data, frames, tinfo, status):
        x = np.frombuffer(data, np.int16).astype(np.float32) / 32768
        x = x[: len(x) // self.in_ch * self.in_ch].reshape(-1, self.in_ch)
        x = x[:, :2] if self.ch == 2 else x.mean(axis=1, keepdims=True)
        with self.lock:
            if self.rs is not None:
                x = self.rs.resample_chunk(np.ascontiguousarray(x if self.ch == 2 else x[:, 0]))
                x = x.reshape(-1, self.ch)
            self.buf = np.concatenate([self.buf, x])[-int(self.MAX_LAG_S * self.rate):]
        return (None, _pa().paContinue)

    def _gains(self, n: int) -> np.ndarray:
        """n per-sample gains from the level now to the level asked for, at most RAMP_S per full swing."""
        try:
            target = min(1.0, max(0.0, float(self.level_fn())))
        except Exception:  # a broken level must not stop the sound
            target = self.g
        if target == self.g:
            return np.full(n, self.g, np.float32)
        step = self.step if target > self.g else -self.step
        ramp = np.clip(self.g + np.arange(1, n + 1, dtype=np.float32) * step,
                       min(self.g, target), max(self.g, target))
        self.g = float(ramp[-1])
        return ramp

    def _play(self, data, frames, tinfo, status):
        with self.lock:
            x, self.buf = self.buf[:frames], self.buf[frames:]
        if len(x) < frames:
            x = np.concatenate([x, np.zeros((frames - len(x), self.ch), np.float32)])
        x = x * self._gains(frames)[:, None]
        pcm = np.clip(x * 32767, -32768, 32767).astype(np.int16)
        out_ch = self.out_ch
        if out_ch != self.ch:  # mono to every channel, stereo into the first two, or stereo to mono
            pcm = (np.repeat(pcm, out_ch, axis=1) if self.ch == 1
                   else pcm.mean(axis=1, keepdims=True).astype(np.int16) if out_ch == 1
                   else np.concatenate([pcm, np.zeros((frames, out_ch - 2), np.int16)], axis=1))
        return (pcm.tobytes(), _pa().paContinue)

    def close(self):
        with self._switch:
            self._closed = True
        for s in (self.inp, self.out):
            if s is None:
                continue
            try:
                s.stop_stream()
                s.close()
            except Exception:
                pass
        _end_pa(self.p)


# ---------------------------------------------------------------- playback

_SENT_START, _SENT_END = "sentence-start", "sentence-end"


class _Track:
    """One voice's queue inside the Player (Player.write(..., track=k)): its own resampler, the audio
    ready to go out (at the device's rate), and how loud it is now (ducked under a newer voice)."""

    def __init__(self, rs):
        self.rs = rs
        self.items: deque = deque()   # bytes / _SENT_START / _SENT_END, in order, not taken yet
        self.buf = np.zeros(0, np.int16)  # resampled, waiting to be written
        self.marks: list[list] = []   # [sample offset in buf, tempo]: a sentence starts there
        self.gain, self.target = 1.0, 1.0  # ducking: the gain now, and where it goes over the next block

    def busy(self) -> bool:
        return bool(len(self.buf) or self.items)


class Player:
    """Plays PCM16 mono audio on an output device (e.g. the virtual cable) from a
    background thread, so the event loop never blocks on the sound card.

    With max_speed > 1 or max_lag > 0, sentences (marked by start_sentence /
    end_sentence) are sped up or skipped so the spoken backlog stays short;
    see mt/pace.py. A sentence counts as behind when it was fully synthesized
    before its turn came (it had to wait); a sentence still being synthesized
    streams at normal speed, so pacing never adds a wait. target_lag is the
    backlog pace.decide() aims for. Audio written outside sentence markers is played as is.

    Tracks (write(..., track=k)): with `overlap` on, several voices play at once (two meeting speakers
    translated in parallel, mt.soniox speak with Live.overlap). Each track is paced on its own and mixed;
    on a device with two channels or more, track 0 leans left and track 1 right (PAN); a voice still
    playing when another track starts a sentence goes down to DUCK until its own next sentence. With
    only track 0 used and overlap off, what is written is exactly what a single queue would play.
    on_played(track, tempo, at): a sentence's first sample is going out (at: time.monotonic()).
    """

    BLOCK_S = 0.02  # mixing: written in blocks this long, so a new voice starts within one
    DUCK = 0.6      # an older voice under a newer one (~-4.4 dB): still followed, the newer one stands out
    # (left, right) gain per track: leaning, not hard-panned, so one voice alone is heard by both ears
    PAN = {0: (1.0, 0.35), 1: (0.35, 1.0)}

    overlap = False  # mixing mode: blocks, pan (read live; the session sets it from Live.overlap)
    on_played = None
    _drop = False

    def __init__(self, spec: str | None, in_rate: int = 24000, *,
                 max_speed: float = 1.0, max_lag: float = 0.0, target_lag: float = 0.0):
        pyaudio = _pa()
        self.p = _new_pa()
        try:
            dev = find_device(self.p, pyaudio, "out", None if spec == "speakers" else spec)
            rate, self.ch = int(dev["defaultSampleRate"]), int(dev["maxOutputChannels"])
            self.in_rate, self.rate = in_rate, rate
            self.rs = Resampler(in_rate, 1, rate)
            self.stream = self.p.open(format=pyaudio.paInt16, channels=self.ch, rate=rate,
                                      output=True, output_device_index=dev["index"])
        except BaseException:
            _end_pa(self.p)
            raise
        self.name = dev["name"]
        print(f"[audio] out: {dev['name']} ({rate} Hz, {self.ch} ch)", file=sys.stderr)
        self.max_speed, self.max_lag, self.target_lag = max_speed, max_lag, target_lag
        self.lock = threading.Lock()
        self.queued = 0   # samples (at in_rate) waiting in self.q
        self.pending = 0  # sentences waiting in self.q, not started yet
        self.ended = 0    # sentence-end markers waiting in self.q
        self.q: queue.Queue = queue.Queue()
        self.t = threading.Thread(target=self._run, daemon=True)
        self.t.start()

    # -- producer side (event loop)

    def write(self, pcm: bytes, track: int = 0):
        with self.lock:
            self.queued += len(pcm) // 2
        self.q.put(pcm if track == 0 else (track, pcm))

    def start_sentence(self, track: int = 0):
        with self.lock:
            self.pending += 1
        self.q.put(_SENT_START if track == 0 else (track, _SENT_START))

    def end_sentence(self, track: int = 0):
        with self.lock:
            self.ended += 1
        self.q.put(_SENT_END if track == 0 else (track, _SENT_END))

    # -- playback thread

    gain = 1.0  # translated-voice volume, may change while playing
    echo_ref = None  # mt.echo.Reference: told what is played, so a capture can subtract it
    recorder = None  # mt.session.VoiceRecorder: what is played (mixed, before the volume), or None

    def _record(self, x: np.ndarray):
        if self.recorder is not None:
            self.recorder.write(x.tobytes())

    def _play(self, pcm: bytes):
        """PCM at in_rate, through the main track's resampler, out as is."""
        self._out(np.frombuffer(self.rs.process(pcm), dtype=np.int16))

    def _out(self, x: np.ndarray):
        """Mono samples at the device's rate: volume, echo reference, every channel."""
        self._record(x)
        if abs(self.gain - 1.0) > 0.01:
            x = np.clip(x.astype(np.float32) * self.gain, -32768, 32767).astype(np.int16)
        if self.echo_ref is not None:
            self.echo_ref.add(x, getattr(self, "rate", self.in_rate))
        self.stream.write(np.repeat(x[:, None], self.ch, axis=1).tobytes())
        self.busy_until = time.monotonic() + 0.4  # what was just written is still in the device buffer

    def active(self) -> bool:
        """True while translated speech is queued or still audible."""
        return self.queued > 0 or time.monotonic() < getattr(self, "busy_until", 0.0)

    def _track(self, tracks: dict, k: int) -> _Track:
        t = tracks.get(k)
        if t is None:
            rs = self.rs if k == 0 else Resampler(self.in_rate, 1, getattr(self, "rate", self.in_rate))
            t = tracks[k] = _Track(rs)
        return t

    def _sort(self, item, tracks: dict) -> bool:
        """An item from the queue into its track; False for the end of the queue (None)."""
        if item is None:
            return False
        k, item = item if isinstance(item, tuple) else (0, item)
        self._track(tracks, k).items.append(item)
        return True

    def _taken(self, item):
        if isinstance(item, bytes):
            with self.lock:
                self.queued -= len(item) // 2
        elif item == _SENT_START:
            with self.lock:
                self.pending -= 1
        elif item == _SENT_END:
            with self.lock:
                self.ended -= 1

    def _step(self, k: int, t: _Track, tracks: dict):
        """Take this track's next item(s) until some audio is ready to go out or nothing is left: the
        same decisions, at the same moment (its audio before is out), as a single queue made them."""
        from . import pace
        while t.items and not len(t.buf):
            item = t.items.popleft()
            self._taken(item)
            if isinstance(item, bytes):
                self._add(t, item)
                continue
            if item != _SENT_START:
                continue  # an end marker: the sentence was streamed
            for j, o in tracks.items():  # a voice still going on: under this new sentence
                if j != k and len(o.buf):
                    o.target = self.DUCK
            t.target = 1.0
            complete = _SENT_END in t.items  # its end marker is already queued: it waited
            if not complete or not (self.max_speed > 1.0 or self.max_lag > 0):
                t.marks.append([len(t.buf), 1.0])
                continue  # pacing off, or still being synthesized: stream it as it arrives
            # Behind: this sentence is (mostly) synthesized already, take all of it.
            parts = []
            while t.items:
                nxt = t.items.popleft()
                self._taken(nxt)
                if nxt == _SENT_END:
                    break
                if isinstance(nxt, bytes):
                    parts.append(nxt)
            pcm = b"".join(parts)
            sentence_s = len(pcm) / 2 / self.in_rate
            later = sum(len(x) // 2 for x in t.items if isinstance(x, bytes))
            backlog = sentence_s + later / self.in_rate
            newer = sum(1 for x in t.items if x == _SENT_START)
            tempo = pace.decide(sentence_s, backlog, newer, target_lag=self.target_lag,
                                max_speed=self.max_speed, max_lag=self.max_lag)
            if tempo is None:
                print(f"\n[pace] behind {backlog:.1f}s: skipped a sentence", file=sys.stderr)
            elif pcm:
                x = np.frombuffer(pcm, dtype=np.int16)
                t.marks.append([len(t.buf), tempo])
                self._add(t, pace.stretch(x, tempo, self.in_rate).tobytes())

    @staticmethod
    def _add(t: _Track, pcm: bytes):
        x = np.frombuffer(t.rs.process(pcm), dtype=np.int16)
        t.buf = x if not len(t.buf) else np.concatenate([t.buf, x])

    def _played(self, k: int, t: _Track, n: int):
        """n samples of track k are going out now: report the sentences that start in them."""
        rate = getattr(self, "rate", self.in_rate)
        now = time.monotonic()
        for m in t.marks:
            if m[0] < n and self.on_played:
                try:
                    self.on_played(k, m[1], now + m[0] / rate)
                except Exception:  # a report must never stop the voice
                    pass
        t.marks = [[m[0] - n, m[1]] for m in t.marks if m[0] >= n]

    def _mix(self, tracks: dict):
        """One block of every track with audio, mixed: leaning left / right by track (overlap on, two
        channels or more), the older voice ducked."""
        rate = getattr(self, "rate", self.in_rate)
        live = [(k, t) for k, t in sorted(tracks.items()) if len(t.buf)]
        n = min(max(1, int(rate * self.BLOCK_S)), max(len(t.buf) for _, t in live))
        two = self.ch >= 2 and self.overlap
        left = np.zeros(n, np.float32)
        right = np.zeros(n, np.float32) if two else left
        for k, t in live:
            x = t.buf[:n].astype(np.float32)
            if len(x) < n:
                x = np.concatenate([x, np.zeros(n - len(x), np.float32)])
            g = np.linspace(t.gain, t.target, n, dtype=np.float32) if t.gain != t.target else t.gain
            t.gain = t.target
            if two:
                lg, rg = self.PAN.get(k % 2, (1.0, 1.0))
                left += x * g * lg
                right += x * g * rg
            else:
                left += x * g
            self._played(k, t, n)
            t.buf = t.buf[n:]
        if self.recorder is not None:  # mono, as mixed, before the volume
            self._record(np.clip(left if not two else (left + right) / 2, -32768, 32767).astype(np.int16))
        if abs(self.gain - 1.0) > 0.01:
            left = left * self.gain
            right = right * self.gain if two else left
        lo = np.clip(left, -32768, 32767).astype(np.int16)
        ro = np.clip(right, -32768, 32767).astype(np.int16) if two else lo
        if self.echo_ref is not None:  # what the device plays, as the loopback hears it (mono)
            mono = lo if not two else ((lo.astype(np.int32) + ro) // 2).astype(np.int16)
            self.echo_ref.add(mono, rate)
        if two:
            frame = np.empty((n, self.ch), np.int16)
            frame[:, 0], frame[:, 1] = lo, ro
            if self.ch > 2:
                frame[:, 2:] = ((lo.astype(np.int32) + ro) // 2).astype(np.int16)[:, None]
        else:
            frame = np.repeat(lo[:, None], self.ch, axis=1)
        self.stream.write(frame.tobytes())
        self.busy_until = time.monotonic() + 0.4

    def _run(self):
        tracks: dict[int, _Track] = {}
        self._track(tracks, 0)
        open_ = True  # the end of the queue (None) not reached yet
        while True:
            if self._drop:  # closed without waiting: stop now
                return
            while open_:  # everything that has arrived, without waiting: a sentence's end marker
                try:      # may already be there (it waited, see _step)
                    open_ = self._sort(self.q.get_nowait(), tracks)
                except queue.Empty:
                    break
            for k, t in list(tracks.items()):
                if not len(t.buf):
                    self._step(k, t, tracks)
            busy = [t for t in tracks.values() if len(t.buf)]
            if not busy:
                if not open_:
                    if not any(t.items for t in tracks.values()):
                        return  # everything before the end was played
                    continue
                open_ = self._sort(self.q.get(), tracks)  # nothing to play: wait for something
                continue
            if not self.overlap and len(busy) == 1 and not any(
                    t.items or len(t.buf) for t in tracks.values() if t is not busy[0]):
                # one voice: all of its ready audio at once, as a single queue does
                t = busy[0]
                k = next(j for j, o in tracks.items() if o is t)
                x, t.buf = t.buf, np.zeros(0, np.int16)
                t.gain = t.target = 1.0
                self._played(k, t, len(x))
                self._out(x)
            else:
                self._mix(tracks)

    def close(self, wait: bool = True):
        """wait=True plays what is queued first; wait=False drops it and stops now."""
        if not wait:
            self._drop = True
            try:
                while True:
                    self.q.get_nowait()
            except queue.Empty:
                pass
        self.q.put(None)
        self.t.join(None if wait else 2.0)
        self.stream.stop_stream()
        self.stream.close()
        _end_pa(self.p)

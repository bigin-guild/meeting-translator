"""Tell a man's voice from a woman's by its pitch (F0), so each meeting speaker can be read in a
voice of the same kind (soniox.Voices, by_gender).

Soniox says who is speaking ("1", "2"...) but not whether it is a man or a woman. Adult men speak
at about 85-155 Hz, women at about 165-255 Hz: the median pitch of a speaker's voiced frames,
against THRESHOLD_HZ, gets most adults right. Children sound like women (there are no child voices
to give them anyway); a deep woman's or a high man's voice near the threshold can come out wrong.

Plain numpy autocorrelation: no model, nothing to download, a few ms of CPU per second of speech.
"""
from __future__ import annotations

from collections import deque

import numpy as np

RATE = 16000
FRAME = 640            # 40 ms: at least two periods of the lowest pitch looked for
HOP = 320              # 20 ms
F0_MIN, F0_MAX = 60.0, 400.0
MIN_RMS = 150.0        # quieter frames are pauses or noise (int16 scale)
MIN_CLARITY = 0.45     # normalized autocorrelation peak: below it the frame is not voiced
THRESHOLD_HZ = 160.0   # median below: a man's voice
HYSTERESIS_HZ = 5.0    # a verdict already given flips only this far past the threshold
MIN_FRAMES = 20        # voiced frames (~0.4 s of voice) before a sentence's own verdict
SPEAKER_MIN_FRAMES = 40  # ... and before a speaker's (~0.8 s): 31 frames at 129 Hz made a woman "male" for good
# a speaker heard this long (~6 s of voice) with a verdict is trusted over any single sentence: a woman's
# falling sentence ends (120 Hz) and a man's octave jumps (210 Hz) were read in the other gender's voice
SETTLED_FRAMES = 300
KEEP_FRAMES = 1500     # per speaker: the latest ~30 s of voice

# one sentence's own original audio (sentence_gender): trusted over the speaker's verdict only when
# clearly on one side, since Soniox sometimes files a man and a woman under one speaker
SENTENCE_MALE_HZ = 125.0
SENTENCE_FEMALE_HZ = 190.0
# ... and a short one (fewer than MIN_FRAMES) when far from the threshold: 113 Hz over 10 frames is a
# man's voice whatever the speaker's verdict says. Measured on the 2026-11-29 logs: of the 19 short
# sentences this decides, 16 agreed with the speaker's verdict and the 3 others were a man's lines
# read in a woman's voice ("quan điểm của bà về việc này." 113 Hz, "Trump sai." 120 Hz) because
# Soniox had filed him with a woman under one speaker
SHORT_FRAMES = 8
SHORT_MALE_HZ = 130.0
SHORT_FEMALE_HZ = 200.0

MERGE_GAP_MS = 300     # tokens closer than this are one stretch of speech, measured at once
MEASURE_MS = 1500      # ... measured already once this long


def f0_frames(samples: np.ndarray, rate: int = RATE) -> list[float]:
    """The pitch (Hz) of every voiced 40 ms frame of int16 mono audio."""
    x = np.asarray(samples, dtype=np.float64)
    lo, hi = int(rate / F0_MAX), int(rate / F0_MIN)
    out = []
    for i in range(0, len(x) - FRAME + 1, HOP):
        fr = x[i:i + FRAME]
        fr = fr - fr.mean()
        if np.sqrt(np.mean(fr * fr)) < MIN_RMS:
            continue
        spec = np.fft.rfft(fr, 2 * FRAME)
        r = np.fft.irfft(spec * np.conj(spec))[:FRAME]
        if r[0] <= 0:
            continue
        r = r / r[0]
        # a real period is a peak of the autocorrelation; noise, breath or music decays from lag 0, and
        # its largest value in range sits on the edge (measured: a run of "400 Hz" frames in a hall)
        w = r[lo - 1:hi + 2]
        peaks = np.flatnonzero((w[1:-1] > w[:-2]) & (w[1:-1] >= w[2:]))
        if not len(peaks):
            continue
        lag = lo + int(peaks[np.argmax(w[1:-1][peaks])])
        if r[lag] < MIN_CLARITY:
            continue
        half = lag // 2  # the peak at twice the period can win: prefer the true one when nearly as strong
        if half >= lo and r[half] > 0.85 * r[lag]:
            lag = half
        out.append(rate / lag)
    return out


def sentence_gender(samples: np.ndarray, rate: int = RATE) -> tuple[str | None, int | None, int]:
    """(gender, median Hz, voiced frames) of one sentence's original audio. The gender is None when
    there is too little voice (a short "Yes.") or the pitch sits between SENTENCE_MALE_HZ and
    SENTENCE_FEMALE_HZ (e.g. a stretch mixing two voices): the speaker's verdict decides then. A
    short sentence (SHORT_FRAMES or more) decides only when clearly low or high (SHORT_*_HZ)."""
    hz = f0_frames(samples, rate)
    if not hz:
        return None, None, 0
    med = float(np.median(hz))
    gender = None
    if len(hz) >= MIN_FRAMES:
        gender = "m" if med < SENTENCE_MALE_HZ else "f" if med > SENTENCE_FEMALE_HZ else None
    elif len(hz) >= SHORT_FRAMES:
        gender = "m" if med < SHORT_MALE_HZ else "f" if med > SHORT_FEMALE_HZ else None
    return gender, round(med), len(hz)


class Tape:
    """The latest audio sent to Soniox, addressable by Soniox's token times (ms from the stream's start)."""

    def __init__(self, keep_s: float = 30.0, rate: int = RATE):
        self.rate = rate
        self.buf = np.zeros(int(keep_s * rate), dtype=np.int16)  # a ring: sample n sits at n % len
        self.total = 0  # samples written since the stream began

    def write(self, chunk: bytes):
        x = np.frombuffer(chunk, dtype=np.int16)[-len(self.buf):]
        skipped = len(chunk) // 2 - len(x)
        i = (self.total + skipped) % len(self.buf)
        head = min(len(x), len(self.buf) - i)
        self.buf[i:i + head] = x[:head]
        self.buf[:len(x) - head] = x[head:]
        self.total += len(chunk) // 2

    def get(self, start_ms: float, end_ms: float) -> np.ndarray:
        """The samples between two stream times; what has left the ring (or not come yet) is missing."""
        a = max(int(start_ms * self.rate / 1000), self.total - len(self.buf), 0)
        b = min(int(end_ms * self.rate / 1000), self.total)
        if b <= a:
            return np.zeros(0, dtype=np.int16)
        idx = np.arange(a, b) % len(self.buf)
        return self.buf[idx]


class Genders:
    """Per speaker: the pitch heard so far and the verdict, "m" / "f" (None until enough voice).
    Feed it the times of each speaker's final words (speech()); flush() at a pause."""

    def __init__(self, tape: Tape):
        self.tape = tape
        self.f0: dict[str, deque] = {}
        self.verdict: dict[str, str] = {}
        self.pending: tuple[str, float, float] | None = None  # (speaker, start, end): words not measured yet

    def speech(self, speaker: str, start_ms: float, end_ms: float) -> list[str]:
        """A final word: measured with its neighbours. Returns the speakers whose numbers changed."""
        p = self.pending
        if p and p[0] == speaker and start_ms - p[2] <= MERGE_GAP_MS:
            self.pending = (speaker, p[1], max(p[2], end_ms))
            # a long stretch is measured as it goes: a new speaker's verdict is there for their first sentence
            return self.flush() if self.pending[2] - self.pending[1] >= MEASURE_MS else []
        changed = self.flush()
        self.pending = (speaker, start_ms, end_ms)
        return changed

    def flush(self):
        """Measure the words waiting; returns the speakers whose numbers changed."""
        if not self.pending:
            return []
        spk, a, b = self.pending
        self.pending = None
        hz = f0_frames(self.tape.get(a, b), self.tape.rate)
        if not hz:
            return []
        self.f0.setdefault(spk, deque(maxlen=KEEP_FRAMES)).extend(hz)
        self._judge(spk)
        return [spk]

    def _judge(self, spk: str):
        frames = self.f0[spk]
        if len(frames) < SPEAKER_MIN_FRAMES:
            return
        med = float(np.median(frames))
        was = self.verdict.get(spk)
        if was == "m" and med < THRESHOLD_HZ + HYSTERESIS_HZ:
            return
        if was == "f" and med > THRESHOLD_HZ - HYSTERESIS_HZ:
            return
        self.verdict[spk] = "m" if med < THRESHOLD_HZ else "f"

    def gender(self, speaker: str | None) -> str | None:
        return self.verdict.get(speaker) if speaker else None

    def settled(self, speaker: str | None) -> bool:
        """The speaker's verdict rests on enough voice that one sentence's pitch does not overrule it."""
        return bool(speaker) and speaker in self.verdict and len(self.f0.get(speaker) or ()) >= SETTLED_FRAMES

    def stats(self, speaker: str) -> dict:
        """What the log shows: median pitch, voiced frames measured, verdict."""
        frames = self.f0.get(speaker) or ()
        return {"speaker": speaker, "hz": round(float(np.median(frames))) if frames else None,
                "frames": len(frames), "gender": self.verdict.get(speaker)}

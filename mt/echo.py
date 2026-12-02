"""Remove our own translated voice from a speaker loopback capture.

When the meeting can only be heard through the speaker loopback (Teams calls are
invisible to per-app capture) and the translated voice plays on that same
device, the capture contains both. Muting the capture while we speak loses
whatever the meeting says meanwhile. But the loopback is digital: it holds our
voice almost sample for sample, so it can be subtracted instead.

  Player --(what it writes, with the time)--> Reference
  capture --> cancel_echo(source, ref) --> capture minus our voice

For every chunk: find where our voice sits in the recent capture (cross
correlation), fit a short FIR filter by least squares (covers fractional delay,
resampling and volume), subtract. Uncorrelated meeting speech is left alone.
"""
from __future__ import annotations

import threading
import time
from typing import AsyncIterator

import numpy as np
import soxr

RATE = 16000


class Reference:
    """What the player sent to the device, resampled to RATE and placed on a
    wall-clock timeline (sample index = monotonic time x RATE)."""

    def __init__(self, seconds: float = 12.0):
        self.n = int(seconds * RATE)
        self.buf = np.zeros(self.n, np.float32)
        self.end = 0           # absolute index just after the last sample written
        self.run_t0 = -1.0     # wall time of the current contiguous run's first sample
        self.run_len = 0
        self.rs: soxr.ResampleStream | None = None
        self.rs_rate = 0
        self.run_id = 0        # changes whenever playback restarts after a pause
        self.lock = threading.Lock()

    def add(self, x: np.ndarray, rate: int, t: float | None = None):
        """x: mono int16 at the device rate, about to be written to the device at t."""
        t = time.monotonic() if t is None else t
        with self.lock:
            # A new run when playback had drained (the device went quiet meanwhile).
            if self.rs is None or rate != self.rs_rate or t > self.run_t0 + self.run_len / RATE + 0.1:
                self.rs = soxr.ResampleStream(rate, RATE, 1, dtype="float32")
                self.rs_rate = rate
                self.run_t0, self.run_len = t, 0
                self.run_id += 1
                self.end = max(self.end, int(t * RATE))
            y = self.rs.resample_chunk(x.astype(np.float32))
            self._put(self.end, y)
            self.end += len(y)
            self.run_len += len(y)

    def _put(self, pos: int, y: np.ndarray):
        for i in range(0, len(y), self.n):
            part = y[i:i + self.n]
            idx = (pos + i + np.arange(len(part))) % self.n
            self.buf[idx] = part

    def get(self, start: int, n: int) -> np.ndarray:
        """Samples [start, start+n) on the timeline; zeros where nothing was played."""
        with self.lock:
            out = np.zeros(n, np.float32)
            lo, hi = max(start, self.end - self.n), min(start + n, self.end)
            if hi > lo:
                out[lo - start:hi - start] = self.buf[np.arange(lo, hi) % self.n]
            return out


def _lag(y: np.ndarray, r: np.ndarray) -> tuple[int, float]:
    """Offset k maximizing correlation of y with r[k:k+len(y)], and its strength."""
    n = len(r) + len(y)
    m = 1 << (n - 1).bit_length()
    xc = np.fft.irfft(np.fft.rfft(r, m) * np.conj(np.fft.rfft(y, m)), m)[:len(r) - len(y) + 1]
    k = int(np.argmax(np.abs(xc)))
    norm = np.sqrt(float(y @ y) * float(r[k:k + len(y)] @ r[k:k + len(y)])) + 1e-9
    return k, abs(float(xc[k])) / norm


async def cancel_echo(source: AsyncIterator[bytes], ref: Reference, *, window_s: float = 0.5,
                      max_delay_s: float = 0.9, taps: int = 8, memory: float = 0.97,
                      recheck_chunks: int = 10, stats: dict | None = None) -> AsyncIterator[bytes]:
    """`source`: PCM16 mono at RATE from the speaker loopback our voice plays on.

    Within one playback run the capture and our voice keep a fixed offset (same
    device clock), so the offset is found once by cross correlation and only
    re-checked now and then, and the filter is fitted on everything heard so
    far (normal equations with slow forgetting): the meeting talking over us
    then barely disturbs the fit."""
    win = int(window_s * RATE)
    search = int(max_delay_s * RATE)
    T = 2 * taps + 1
    hist = np.zeros(0, np.float32)
    captured = 0                     # capture samples so far: the capture's own clock
    offset = None                    # ref timeline index - capture clock index
    run_id, since_check = -1, 0
    A, b = np.zeros((T, T)), np.zeros(T)
    st = stats if stats is not None else {}
    async for chunk in source:
        if not isinstance(chunk, bytes) or not chunk:
            yield chunk
            continue
        y = np.frombuffer(chunk, np.int16).astype(np.float32)
        n = len(y)
        hist = np.concatenate([hist, y])[-win:]
        captured += n
        end = int(time.monotonic() * RATE)
        region = ref.get(end - len(hist) - search - taps, len(hist) + search + 2 * taps)
        if float(region @ region) < 1e3 * len(region):
            yield chunk  # we were silent lately: nothing to remove
            continue
        if ref.run_id != run_id:  # playback restarted: the offset may have moved
            run_id, offset = ref.run_id, None
        since_check += 1
        if (offset is None or since_check >= recheck_chunks) and len(hist) >= 4 * T:
            since_check = 0
            k, strength = _lag(hist, region[taps:len(region) - taps])
            if strength >= 0.05:
                new = (end - len(hist) - search - taps) + taps + k - (captured - len(hist))
                if new != offset:
                    offset = new
                    A[:], b[:] = 0.0, 0.0
                st["strength"] = strength
        if offset is None:
            yield b"\0" * len(chunk)  # our voice is playing but not located yet: mute as before
            continue
        r = ref.get(captured - n + offset - taps, n + 2 * taps)
        X = np.lib.stride_tricks.sliding_window_view(r, T)[:n].astype(np.float64)
        A *= memory
        b *= memory
        A += X.T @ X
        b += X.T @ y
        h = np.linalg.solve(A + np.eye(T) * (1e-6 * np.trace(A) / T + 1e-9), b)
        e = y - X @ h
        st["offset"] = offset
        yield np.clip(e, -32768, 32767).astype(np.int16).tobytes()

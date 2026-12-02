"""Keep translated speech close to live: speed up or skip sentences when a backlog builds.

Live translation can only follow the source, never match it: each sentence is
spoken after it was heard. What can be controlled is that the delay does not
pile up (Vietnamese is often longer than the English it translates).

decide() picks what to do with the next queued sentence; stretch() changes the
tempo of PCM audio without changing pitch (WSOLA).
"""
from __future__ import annotations

import numpy as np


def decide(sentence_s: float, backlog_s: float, newer: int, *,
           target_lag: float, max_speed: float, max_lag: float) -> float | None:
    """Return the tempo for this sentence (1.0 = normal), or None to skip it.

    sentence_s: length of this sentence's audio.
    backlog_s:  all speech waiting to be played, this sentence included.
    newer:      sentences queued after this one (a sentence is skipped only if a
                newer one exists, so the last thing said is never dropped).
    """
    if max_lag > 0 and backlog_s > max_lag and newer > 0:
        return None
    excess = backlog_s - target_lag
    if excess <= 0 or max_speed <= 1.0 or sentence_s <= 0:
        return 1.0
    # tempo that would absorb the whole excess within this sentence
    need = sentence_s / (sentence_s - excess) if excess < sentence_s else max_speed
    return min(max_speed, max(1.0, need))


def stretch(x: np.ndarray, tempo: float, rate: int) -> np.ndarray:
    """Time-stretch mono int16 audio by `tempo` (>1 = faster), keeping pitch."""
    if abs(tempo - 1.0) < 0.01 or len(x) < rate // 10:
        return x
    n = int(rate * 0.030)            # frame
    hs = n // 2                      # output hop
    tol = int(rate * 0.010)          # search range for the best splice point
    win = np.hanning(n)
    src = x.astype(np.float64)
    pad = n + hs + 2 * tol
    xp = np.concatenate([np.zeros(tol), src, np.zeros(pad)])  # xp[i + tol] == src[i]
    n_out = int(len(src) / tempo)
    out = np.zeros(n_out + n)
    norm = np.zeros(n_out + n)
    prev = 0
    k = 0
    while k * hs < n_out:
        nominal = int(k * hs * tempo)
        if k == 0:
            start = 0
        else:
            natural = xp[prev + hs + tol: prev + hs + tol + n]  # what would follow the last frame
            seg = xp[nominal: nominal + n + 2 * tol]           # candidates nominal-tol .. nominal+tol
            corr = np.correlate(seg, natural, "valid")
            start = nominal - tol + int(np.argmax(corr))
        pos = k * hs
        out[pos: pos + n] += xp[start + tol: start + tol + n] * win
        norm[pos: pos + n] += win
        prev = start
        k += 1
    out, norm = out[:n_out], norm[:n_out]
    y = np.where(norm > 0.1, out / np.maximum(norm, 1e-9), out)
    return np.clip(np.round(y), -32768, 32767).astype(np.int16)

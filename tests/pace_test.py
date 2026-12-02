"""Offline test of speech pacing (mt/pace.py and Player's sentence handling).

  python tests/pace_test.py
"""
import queue
import sys
import threading
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from mt import audio, pace  # noqa: E402

RATE = 24000


def tone(seconds: float, hz: float = 220.0) -> np.ndarray:
    t = np.arange(int(RATE * seconds)) / RATE
    return (8000 * np.sin(2 * np.pi * hz * t)).astype(np.int16)


def dominant_hz(x: np.ndarray) -> float:
    spec = np.abs(np.fft.rfft(x.astype(np.float64)))
    return np.fft.rfftfreq(len(x), 1 / RATE)[int(np.argmax(spec))]


def test_decide():
    kw = dict(target_lag=1.0, max_speed=1.3, max_lag=5.0)
    assert pace.decide(3.0, 0.5, 0, **kw) == 1.0                 # keeping up
    assert abs(pace.decide(3.0, 1.5, 0, **kw) - 3.0 / 2.5) < 1e-9  # absorb 0.5 s excess
    assert pace.decide(3.0, 4.0, 0, **kw) == 1.3                 # capped
    assert pace.decide(3.0, 6.0, 1, **kw) is None                # too far behind, newer exists
    assert pace.decide(3.0, 6.0, 0, **kw) == 1.3                 # never drop the latest sentence
    assert pace.decide(3.0, 4.0, 0, target_lag=1.0, max_speed=1.0, max_lag=0) == 1.0  # off


def test_stretch():
    x = tone(2.0)
    y = pace.stretch(x, 1.25, RATE)
    assert abs(len(y) - len(x) / 1.25) < 2, len(y)
    assert abs(dominant_hz(y) - 220.0) < 3, dominant_hz(y)        # pitch kept
    assert pace.stretch(x, 1.0, RATE) is x


class FakeStream:
    def __init__(self):
        self.frames = 0

    def write(self, b: bytes):
        self.frames += len(b) // 2  # mono


def make_player(**kw) -> audio.Player:
    p = object.__new__(audio.Player)
    p.ch, p.in_rate = 1, RATE
    p.rs = type("Id", (), {"process": staticmethod(lambda b: b)})()
    p.stream = FakeStream()
    p.max_speed, p.max_lag, p.target_lag = kw.get("max_speed", 1.0), kw.get("max_lag", 0.0), 0.0
    p.lock, p.queued, p.pending, p.ended, p.q = threading.Lock(), 0, 0, 0, queue.Queue()
    return p


def feed(p: audio.Player, sentences_s):
    for s in sentences_s:
        p.start_sentence()
        p.write(tone(s).tobytes())
        p.end_sentence()
    p.q.put(None)
    p._run()  # synchronously, the whole queue is already there
    return p.stream.frames / RATE


def test_player_streaming_sentence_not_slowed():
    # The sentence is still being synthesized (no end marker yet): play as it comes.
    p = make_player(max_speed=1.3)
    p.start_sentence()
    p.write(tone(1.0).tobytes())
    p.q.put(None)
    p._run()
    assert abs(p.stream.frames / RATE - 1.0) < 0.01


def test_sentence_end():
    from mt.text import SentenceBuffer
    b = SentenceBuffer()
    b.push("Doanh thu tăng 1")
    assert not b.at_sentence_end()
    b.push(".")
    assert b.at_sentence_end()      # wait only end_flush: maybe "1.2" follows
    assert b.push("2 tỷ.") == []
    assert b.at_sentence_end()
    b.push(" Xin")
    assert not b.at_sentence_end()


def test_player():
    assert abs(feed(make_player(), [3, 3, 3]) - 9.0) < 0.01           # pacing off: all as is
    sped = feed(make_player(max_speed=1.3), [3, 3, 3])
    assert abs(sped - 9.0 / 1.3) < 0.05, sped                           # all waited: max speed, nothing lost
    skipped = feed(make_player(max_speed=1.3, max_lag=5.0), [3, 3, 3])
    assert skipped < 5.0, skipped                                       # old sentences dropped
    assert skipped > 2.0, skipped                                       # but the last one is spoken


if __name__ == "__main__":
    for name, fn in list(globals().items()):
        if name.startswith("test_"):
            fn()
            print("ok", name)

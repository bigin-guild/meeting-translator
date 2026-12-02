"""Tell the meeting's own words apart from yours when your microphone hears the speakers.

Without headphones the microphone picks up the meeting from the speakers. The
speak direction then recognizes the other participants as if you had said it:
the transcript writes their words twice (once as "Tôi"), and in "always
translate" mode their English (already the target language) was read out again
into the meeting by the TTS voice.

The listen direction hears the same speech digitally (loopback). So a phrase of the
speak direction whose words the listen direction heard is an echo: it is not spoken
and not written. Audio echo cancellation would need the room's acoustics; comparing
the words needs none and the echo is recognized a little differently every time, so
the match is loose (a share of the words, not the exact text).

Matching words is not enough on its own: your reply often repeats the question ("Is the
report ready?" - "Yes, the report is ready."). What tells an echo apart is timing: the mic
hears the speakers while they play, so the echo is said AT THE SAME TIME as the meeting's
speech, while your reply comes after it. Soniox tells when each word was said in its audio
stream (start_ms/end_ms), and both streams are put on the same clock (soniox.OnTokens), so:
a phrase is an echo only if the listen direction was hearing speech during at least
`overlap` of the time the phrase was said, and its words match words the listen direction
heard around that time. Recognition delays do not matter: a quick reply right after the
question is not covered by the question's audio.

Without those times (a source that gives none), it falls back to when the results arrived:
the listen direction must have recognized something within `active_margin_s` of the phrase.

Measured on a real 5.5 min meeting heard through speakers: about 70 % of the
echoed phrases are caught (the rest is recognized too garbled to match), and
none of what the user really said except two "Yeah." said over someone else.
"""
from __future__ import annotations

import re
import threading
import time
from collections import Counter, deque

WORD = re.compile(r"[^\W_]+(?:'[^\W_]+)*")
CJK = re.compile(r"[぀-ヿ㐀-鿿가-힯]")  # no spaces between words: one character is one word

Span = tuple[float, float]  # (start, end) on the time.monotonic() clock, when the audio was captured


def words(text: str) -> list[str]:
    out = []
    for w in WORD.findall(text.lower()):
        out += CJK.findall(w) if CJK.search(w) else [w]
    return out


def covered(span: Span, intervals, pad: float) -> float:
    """Share of `span` that the (sorted or not) intervals, each widened by `pad`, cover."""
    s, e = span
    if e - s < 0.3:  # a word or two: judge a short window around it
        mid = (s + e) / 2
        s, e = mid - 0.15, mid + 0.15
    parts = sorted((max(s, a - pad), min(e, b + pad)) for a, b in intervals if b + pad > s and a - pad < e)
    total, cur_a, cur_b = 0.0, None, None
    for a, b in parts:
        if cur_b is None or a > cur_b:
            if cur_b is not None:
                total += cur_b - cur_a
            cur_a, cur_b = a, b
        else:
            cur_b = max(cur_b, b)
    if cur_b is not None:
        total += cur_b - cur_a
    return total / (e - s)


class EchoGuard:
    """Fed with the listen direction's text, asked about the speak direction's.

    Thread safe: fed on the session's loop, also asked from the UI thread (transcript)."""

    def __init__(self, window_s: float = 12.0, short_window_s: float = 4.0, share: float = 0.6,
                 tail_words: int = 12, keep_s: float = 90.0, active_margin_s: float = 1.5,
                 overlap: float = 0.5, pad_s: float = 0.25, near_s: float = 1.5):
        self.window_s = window_s              # how far back a match counts (no audio times)
        self.short_window_s = short_window_s  # ... for a phrase of one or two words ("Yeah.")
        self.share = share                    # share of a phrase's words heard by the listen side
        self.tail_words = tail_words          # judge on the last words of the phrase
        self.keep_s = keep_s                  # how long what was heard is kept
        self.active_margin_s = active_margin_s  # no audio times: activity this close makes it simultaneous
        self.overlap = overlap                # audio times: share of the phrase said while the meeting spoke
        self.pad_s = pad_s                    # ... the meeting's speech widened by this (speaker -> mic, rounding)
        self.near_s = near_s                  # ... matching words must have been said this close to the phrase
        self.active: deque[float] = deque()   # when the listen direction recognized something (arrival time)
        self.speech: deque[Span] = deque()    # when the listen direction's audio had speech (audio time)
        self.recent: deque[tuple[float, float | None, float | None, str]] = deque()  # (arrival, start, end, word)
        self.pending = ""                     # a word may come in pieces: " Som", "eth", "ing"
        self.pending_t = 0.0
        self.pending_span: list | None = None  # [start, end] of the pending word, if known
        self.lock = threading.Lock()

    # -- fed by the listen direction

    def heard(self, text: str, now: float | None = None, start: float | None = None, end: float | None = None):
        """Final text of the listen direction, as streamed (pieces of words); start/end: when this
        piece was said (audio time), if known."""
        now = time.monotonic() if now is None else now
        with self.lock:
            if text[:1].isspace() or not text:
                self._release()
            self.pending += text
            self.pending_t = now
            if start is not None and end is not None:
                if self.pending_span is None:
                    self.pending_span = [start, end]
                else:
                    self.pending_span[1] = max(self.pending_span[1], end)
                self._speech(start, end)
            self._active(now)
            while self.recent and self.recent[0][0] < now - self.keep_s:
                self.recent.popleft()

    def heard_speech(self, start: float, end: float, now: float | None = None):
        """The listen direction's audio had speech from start to end (any token, unstable ones too)."""
        now = time.monotonic() if now is None else now
        with self.lock:
            self._speech(start, end)
            self._active(now)

    def activity(self, now: float | None = None):
        """The listen direction is hearing speech now (a partial result came in, no audio times)."""
        now = time.monotonic() if now is None else now
        with self.lock:
            self._active(now)

    def boundary(self):
        """The listen direction's speaker stopped (endpoint): the last word is complete."""
        with self.lock:
            self._release()

    def _speech(self, start: float, end: float):
        if self.speech and start <= self.speech[-1][1] + 0.05:  # touches the last one: one interval
            a, b = self.speech[-1]
            self.speech[-1] = (min(a, start), max(b, end))
        else:
            self.speech.append((start, end))
        while self.speech and self.speech[0][1] < end - self.keep_s:
            self.speech.popleft()

    def _active(self, now: float):
        if not self.active or now - self.active[-1] >= 0.1:  # 10 marks a second are plenty
            self.active.append(now)
        while self.active and self.active[0] < now - self.keep_s:
            self.active.popleft()

    def _release(self):
        a, b = self.pending_span or (None, None)
        for w in words(self.pending):
            self.recent.append((self.pending_t, a, b, w))
        self.pending, self.pending_span = "", None

    # -- asked about the speak direction

    def is_echo(self, text: str, now: float | None = None, whole: bool = False,
                since: float | None = None, span: Span | None = None) -> bool:
        """`span`: when the judged words were said (audio time, see the module doc). Without it,
        `now` is when `text` was said or finished and `since` when it started (arrival times,
        default: now); words heard after `now` count too, the listen side may be a little later.

        By default only the last words count (what is about to be spoken: you may start talking
        right after the meeting); whole=True judges all of it (a finished transcript entry)."""
        ws = words(text) if whole else words(text)[-self.tail_words:]
        if not ws:
            return False
        now = time.monotonic() if now is None else now
        with self.lock:
            if span is not None:
                if covered(span, self.speech, self.pad_s) < self.overlap:
                    return False  # the meeting was quiet while it was said: you said it
                lo, hi = span[0] - self.near_s, span[1] + self.near_s
                heard = [w for _, a, b, w in self.recent if a is not None and b >= lo and a <= hi]
                if self.pending_span and self.pending_span[1] >= lo and self.pending_span[0] <= hi:
                    heard += words(self.pending)
                near = set(heard)
            else:
                began = min(now, since if since is not None else now)
                lo, hi = began - self.active_margin_s, now + self.active_margin_s
                if not any(lo <= t <= hi for t in self.active):
                    return False  # the meeting was quiet meanwhile: you said it
                recent = [(t, w) for t, _, _, w in self.recent if t >= began - self.window_s]
                recent += [(self.pending_t, w) for w in words(self.pending)]
                heard = [w for _, w in recent]
                near = {w for t, w in recent if t >= now - self.short_window_s}
        if len(ws) < 3:  # "Yeah.", "Okay.": only right next to the meeting saying it
            return all(w in near for w in ws)
        have = Counter(heard)
        hit = sum(min(n, have[w]) for w, n in Counter(ws).items())
        return hit >= self.share * len(ws)

    def recently_heard(self, now: float | None = None) -> bool:
        """The listen direction recognized something lately: an echo is possible at all."""
        now = time.monotonic() if now is None else now
        with self.lock:
            return bool(self.pending.strip()) or bool(self.recent and self.recent[-1][0] >= now - self.window_s)


def _union(a: Span | None, b: Span | None) -> Span | None:
    if a is None:
        return b
    if b is None:
        return a
    return min(a[0], b[0]), max(a[1], b[1])


class EchoGate:
    """Keeps the speak direction's echo off its captions.

    The overlay only draws final text and never takes back a word it showed, so an
    utterance's events are held for `hold_s` (enough for the listen side to recognize
    the same speech) and then passed on, or dropped if they are an echo. Later in the
    same utterance the words since that decision are judged again (you may start talking
    right after the meeting, or the other way round), but only once there are `switch_words`
    of them and only at the start of a word: a garbled echo flipping the decision back and
    forth showed pieces like "lo" or "And 2 of in cas". While the listen direction has heard
    nothing lately there is nothing to compare with, and nothing is held.

    `span` events ((start, end): when the speak direction's words were said, see
    soniox.OnTokens) make the judgement use audio times, as everywhere else."""

    TEXT = ("src", "same", "dst")

    def __init__(self, guard: EchoGuard, hold_s: float = 1.0, switch_words: int = 5, clock=time.monotonic):
        self.guard, self.hold_s, self.switch_words, self.clock = guard, hold_s, switch_words, clock
        self.since = ""     # originals since the last decision
        self.mode = "new"   # new (no text yet) | hold | pass | drop
        self.utt = ""       # originals of this utterance so far
        self.utt_span: Span | None = None    # when the utterance was said
        self.since_span: Span | None = None  # ... the part since the last decision
        self.buf: list[tuple[str, object]] = []
        # The held utterance ended before its decision: the events after its endpoint, with their
        # arrival times. They are the next utterance, judged on its own once this one is decided.
        self.after: list[tuple[str, object, float]] | None = None
        self.deadline = 0.0
        self.dropped = 0    # utterances (or parts) kept off the captions

    def feed(self, kind: str, payload) -> list[tuple[str, object]]:
        """An event of the speak direction in; the events to show now out (maybe none)."""
        now = self.clock()
        out = self.poll(now)
        if self.after is not None:  # still waiting for the decision on the utterance before
            self.after.append((kind, payload, now))
            return out
        return out + self._feed(kind, payload, now)

    def _feed(self, kind: str, payload, now: float) -> list[tuple[str, object]]:
        out: list[tuple[str, object]] = []
        if kind == "span":  # comes before the words it times
            self.utt_span = _union(self.utt_span, tuple(payload))
            self.since_span = _union(self.since_span, tuple(payload))
            return out
        if kind in ("src", "same"):
            if self.mode in ("pass", "drop") and payload[:1].isspace():
                self._rejudge(now)  # a new word starts: the decision may change here, not mid-word
            self.utt += payload
            self.since += payload
        if self.mode == "new" and kind in self.TEXT:
            if self.guard.recently_heard(now):
                self.mode, self.deadline = "hold", now + self.hold_s
            else:
                self.mode = "pass"
        if self.mode == "hold":
            self.buf.append((kind, payload))
            if kind == "endpoint":
                # keep waiting the full hold_s (the listen side may not have this speech yet), but
                # what comes next must not join this utterance's verdict
                self.after = []
            return out
        if self.mode != "drop" or kind == "endpoint":
            out.append((kind, payload))
        if kind == "endpoint":
            self.mode, self.utt, self.since = "new", "", ""
            self.utt_span = self.since_span = None
        return out

    def poll(self, now: float | None = None) -> list[tuple[str, object]]:
        """Called often (UI tick): releases a held utterance once it is decided."""
        now = self.clock() if now is None else now
        if self.mode != "hold" or now < self.deadline:
            return []
        echo = self.guard.is_echo(self.utt, now, since=self.deadline - self.hold_s, span=self.utt_span)
        self.dropped += echo
        self.mode, self.since, self.since_span = ("drop" if echo else "pass"), "", None
        buf, self.buf = self.buf, []
        out = [e for e in buf if self.mode == "pass" or e[0] == "endpoint"]
        if self.after is not None:  # the utterance ended while held: replay what came after it
            after, self.after = self.after, None
            self.mode, self.utt = "new", ""
            self.utt_span = None
            for i, (kind, payload, t) in enumerate(after):
                out += self.poll(t)
                if self.after is not None:  # another utterance ended, still undecided at t
                    self.after += after[i:]
                    break
                out += self._feed(kind, payload, t)
            out += self.poll(now)
        return out

    def flush(self) -> list[tuple[str, object]]:
        """Decide everything still held at once (the connection ends): nothing is lost. Each
        utterance is judged as at its own deadline, or now when that has passed. A deadline still
        ahead is passed to is_echo as its `now` with the guard as it is now: with a span (the
        usual case) that `now` is not used; without one the time windows sit up to hold_s late."""
        out: list[tuple[str, object]] = []
        while self.mode == "hold":
            out += self.poll(max(self.deadline, self.clock()))
        return out

    def _rejudge(self, now: float):
        if len(words(self.since)) < self.switch_words:
            return
        mode = "drop" if self.guard.is_echo(self.since, now, span=self.since_span) else "pass"
        if mode != self.mode:
            self.dropped += mode == "drop"
            self.mode, self.since, self.since_span = mode, "", None

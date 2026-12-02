"""Meeting transcript: what was said in both directions, appended to a Markdown file
as it happens (nothing is lost if the app crashes).

Soniox streams a segment's original, then that segment's translation, then the next
segment's original. The original and the translation are therefore cut at the same
place, the segment boundary, never each on its own: cutting them separately at
sentence ends paired a translation with the wrong original when the two sides did
not end at the same time (a long Vietnamese sentence cut at a comma, or "projects.Rent"
arriving without a space). A block is written once its segments end a sentence.
Filler words and stammered repeats are left out of what is written (see fillers.py).

Every entry written also goes to `listeners` (the live transcript window, mt/transcriptwin.py),
and with folder=None only to them: nothing is written to disk. The meeting's block still being said
goes to them too ({"live": direction, ...}, see LIVE), so the window keeps up with the captions.
"""
from __future__ import annotations

import itertools
import re
import time
from pathlib import Path
from typing import Callable

from . import fillers
from .captions import speaker_name

WHO = {"listen": "Người khác", "speak": "Tôi"}
SENTENCE_END = re.compile(r"[.!?…]+[\"')\]]*$")
MAX_BLOCK = 800  # characters of translation: a run-on speaker is written at a segment boundary anyway
ECHO_WAIT_S = 2.0  # your entries wait this long: the listen side may recognize the same words a bit later
# directions whose block in progress is told to the listeners ({"live": ...}): the meeting's. Yours is
# only shown once the echo check let it through (it may be the meeting heard through your mic).
# Measured 2026-11-28 on 12 listen logs: 41% of the translated text reached the window > 2 s after the
# captions showed its start (long lines: median 5.1 s), because a line is written when its block ends
LIVE = ("listen",)
_IDS = itertools.count(1)  # entry ids, for the whole app run


def ends_sentence(text: str) -> bool:
    return bool(SENTENCE_END.search(text.strip()))


class _Direction:
    def __init__(self):
        self.cur_src = self.cur_dst = ""  # the segment being received
        self.phase = ""                   # "src" or "dst": which side it is on
        self.blk_src = self.blk_dst = ""  # finished segments not written yet
        self.blk_t = 0.0                  # when the block's first word came (wall clock)
        self.blk_mono = 0.0               # ... on time.monotonic(), for the echo check
        self.blk_speaker = None
        self.speaker = None               # current speaker (diarization), None if unknown
        self.langs = ("", "")
        self.codes = ("", "")             # as set_langs got them: ("auto" | code, "orig" | code)
        self.src_part = self.dst_part = ""  # the unstable tails (captions show them): the line in progress
        self.live_told = None
        self.repaired = False  # the block's translation was made again (mt.mishear): its original is wrong
        # when the words were said (audio time, from `span` events): the echo check's evidence.
        # A span comes just before the words it times, which may already be the next segment's
        self.cur_span = self.blk_span = self.next_span = None

    def started(self) -> bool:
        return bool(self.cur_src or self.cur_dst or self.blk_src or self.blk_dst)

    def take_span(self):
        """Words of the current segment arrive: the span that came before them is theirs."""
        self.cur_span, self.next_span = _union(self.cur_span, self.next_span), None

    def close_unit(self):
        self.blk_src += self.cur_src
        self.blk_dst += self.cur_dst
        self.blk_span = _union(self.blk_span, self.cur_span)
        self.cur_src = self.cur_dst = self.phase = ""
        self.cur_span = None


def _union(a, b):
    if a is None:
        return b
    if b is None:
        return a
    return min(a[0], b[0]), max(a[1], b[1])


class Transcript:
    def __init__(self, folder: Path | None, title: str = "Biên bản dịch họp",
                 echo: Callable[..., bool] | None = None):
        """echo(original, now=end, since=start, span=(start, end)) -> True: the speak direction heard
        the meeting through the mic, the entry is skipped. Times are time.monotonic(); span is when
        the words were said (audio time), None if unknown (see EchoGuard.is_echo).
        folder None: nothing is written to disk, only the listeners get the entries."""
        self.path: Path | None = None
        if folder is not None:
            folder.mkdir(parents=True, exist_ok=True)
            self.path = folder / f"{time.strftime('%Y-%m-%d_%H%M%S')}.md"
        self.d = {d: _Direction() for d in WHO}
        self.echo = echo
        # entries waiting to be written, in order: yours wait for the echo check, and any entry after
        # one of yours waits behind it, so the file keeps the order things were said in
        # (due, entry, began, span, original or None when there is nothing to check)
        self.held: list[tuple] = []
        self.lines = 0
        self.echo_dropped = 0
        # called with every entry written (a dict: id, time, direction, who, speaker, src, dst,
        # src_lang, dst_lang, the codes as set_langs got them) and every note ({"note", "time"})
        self.genders: dict[str, dict] = {d: {} for d in WHO}  # direction -> speaker -> "m" / "f" (set_gender)
        self.listeners: list[Callable[[dict], None]] = []
        self._ids = _IDS  # unique across meetings: the window keeps the earlier ones' lines
        if self.path is None:
            return
        with self.path.open("w", encoding="utf-8") as f:
            f.write(f"# {title}: {time.strftime('%d/%m/%Y %H:%M')}\n\n"
                    "_Bản dịch máy, có thể sai. Dòng đầu là lời gốc, dòng sau là bản dịch._\n\n")

    def set_langs(self, direction: str, src: str, dst: str):
        st = self.d[direction]
        st.langs = ("Gốc" if src == "auto" else src.upper(), "Gốc" if dst == "orig" else dst.upper())
        st.codes = (src, dst)
        st.speaker = None  # a new connection numbers the speakers again
        self.genders[direction] = {}

    def set_gender(self, direction: str, speaker: str, gender: str | None):
        """A speaker's voice was told a man's or a woman's (mt.pitch): their lines say "Nam 2" / "Nữ 2"."""
        if direction in self.genders and speaker:
            self.genders[direction][str(speaker)] = gender

    def feed(self, direction: str, kind: str, text: str):
        st = self.d.get(direction)
        if st is None:
            return
        self._release_held()
        if kind == "mishear":  # the block's start was misheard: its translation was made again by the AI
            st.repaired = st.repaired or bool(isinstance(text, dict) and text.get("translation"))
            return
        if kind == "src_partial":
            st.src_part = text or ""
        elif kind == "dst_partial":
            st.dst_part = text or ""
        else:
            self._feed(st, direction, kind, text)
            if kind in ("dst", "same", "endpoint", "fin"):
                st.dst_part = ""  # (a translation's unstable tail is only sent while there is one)
        if direction in LIVE and self.listeners and kind not in ("span", "same_partial"):
            self._tell_live(direction)

    def _tell_live(self, direction: str):
        """The block being said, as it is now (finals and the unstable tail): the window shows it as a
        line in progress until the block is written. Told only when it changed; empty: nothing in progress."""
        st = self.d[direction]
        src = (st.blk_src + st.cur_src + st.src_part).strip()
        dst = (st.blk_dst + st.cur_dst + st.dst_part).strip()
        speaker = st.blk_speaker if st.started() else st.speaker
        key = (src, dst, speaker) if src or dst else None  # empty: told once, whoever speaks next
        if key == st.live_told:
            return
        st.live_told = key
        who = (speaker_name(speaker, self.genders[direction].get(str(speaker)))
               if direction == "listen" and speaker else WHO[direction])
        self._tell({"live": direction, "who": who, "src": src, "dst": dst,
                    "time": st.blk_t if st.started() else time.time()})

    def _feed(self, st: _Direction, direction: str, kind: str, text: str):
        if kind == "span":  # when the next words were said (the speak direction, for the echo check)
            span = tuple(text)
            if st.phase == "dst":  # the next words may start a new segment: kept until they come
                st.next_span = _union(st.next_span, span)
            else:
                st.cur_span = _union(st.cur_span, span)
            return
        if kind == "speaker":
            if text != st.speaker:
                if st.phase == "dst":
                    st.close_unit()
                if st.blk_src or st.blk_dst:
                    self._write(direction)  # one block, one speaker
                st.speaker = text
                if not st.started():
                    st.blk_speaker = text
            return
        if kind == "src":
            if st.phase == "dst":  # a new segment: the previous one is complete
                st.close_unit()
                self._maybe_write(direction)
            self._mark_start(st)
            st.take_span()
            st.cur_src += text
            st.phase = "src"
        elif kind in ("dst", "same"):  # same: already in the target language, written as is
            self._mark_start(st)
            if kind == "same":  # an original: the span before it is its own (a translation has none)
                st.take_span()
            st.cur_dst += text
            st.phase = "dst"
            # speech in the target language has no segment boundaries (nothing is translated): a long
            # talk with no pause is still cut, at a sentence end
            if kind == "same" and len(st.blk_dst) + len(st.cur_dst) > MAX_BLOCK and ends_sentence(st.cur_dst):
                st.close_unit()
                self._write(direction)
        elif kind == "pause":  # the speaker paused (soniox PAUSE_BREAK_MS): a paragraph ends at a sentence end
            if st.phase == "dst":  # (still waiting for this segment's translation: not here)
                st.close_unit()
                self._maybe_write(direction)
        elif kind == "fin":  # finalized at a short pause: maybe mid-sentence, then it goes on
            if st.phase == "dst":
                st.close_unit()
                self._maybe_write(direction)
        elif kind == "endpoint":
            st.close_unit()
            self._write(direction)

    def tick(self):
        """Called often (the app's poll): writes entries whose echo check is due even when nothing
        else happens, so a pause in the meeting does not leave them in memory only."""
        self._release_held()

    @staticmethod
    def _mark_start(st: _Direction):
        if not st.started():
            st.blk_t, st.blk_mono = time.time(), time.monotonic()
            st.blk_speaker = st.speaker

    def _maybe_write(self, direction: str):
        st = self.d[direction]
        if ends_sentence(st.blk_dst or st.blk_src) or len(st.blk_dst) > MAX_BLOCK:
            self._write(direction)

    def _write(self, direction: str):
        st = self.d[direction]
        raw = (st.blk_src or st.blk_dst).strip()  # as recognized: what the echo check compares
        span, st.blk_span = st.blk_span, None
        src, dst = fillers.clean(st.blk_src), fillers.clean(st.blk_dst)
        st.blk_src = st.blk_dst = ""
        repaired, st.repaired = st.repaired, False
        if not (src or dst):  # nothing but "um", "Mm-hmm", "Ừm"
            st.blk_speaker = st.speaker
            return
        who = WHO[direction]
        if direction == "listen" and st.blk_speaker:
            who = speaker_name(st.blk_speaker, self.genders[direction].get(str(st.blk_speaker)))
        a, b = st.langs
        entry = {"direction": direction, "who": who, "speaker": st.blk_speaker, "time": st.blk_t,
                 "src": src, "dst": dst, "src_lang": st.codes[0], "dst_lang": st.codes[1],
                 "repaired": repaired,
                 "lines": ([f"{a}: {src}"] if src else []) + ([f"{b}: {dst}"] if dst else [])}
        st.blk_speaker = st.speaker
        if direction == "speak" and self.echo:  # judged a little later, see ECHO_WAIT_S
            self.held.append((time.monotonic() + ECHO_WAIT_S, entry, st.blk_mono, span, raw))
        elif self.held:  # an entry of yours is still waiting: this one comes after it
            self.held.append((0.0, entry, st.blk_mono, None, None))
        else:
            self._append(entry)

    def _release_held(self, everything: bool = False):
        now = time.monotonic()
        while self.held and (everything or self.held[0][0] <= now):
            due, entry, began, span, original = self.held.pop(0)
            # as of when it was said: "Yeah." is judged on what the meeting said near it
            if original is not None and self.echo(original, now=due - ECHO_WAIT_S, since=began, span=span):
                self.echo_dropped += 1
            else:
                self._append(entry)

    def _append(self, entry: dict):
        if "note" in entry:
            self._write_note(entry)
            return
        lines = entry.pop("lines")
        if self.path is not None:
            with self.path.open("a", encoding="utf-8") as f:
                f.write(f"**{time.strftime('%H:%M:%S', time.localtime(entry['time']))} · {entry['who']}**  \n"
                        + "  \n".join(lines) + "\n\n")
        self.lines += 1
        entry["id"] = next(self._ids)
        self._tell(entry)

    def _tell(self, item: dict):
        for fn in list(self.listeners):
            try:
                fn(item)
            except Exception as e:  # a window that went away must not stop the transcript
                print(f"[transcript] listener: {e}")

    def note(self, text: str):
        """A line of the app's own between entries (e.g. when translation was paused); it is not an
        entry: a transcript of notes only still counts as empty."""
        self.close()  # what is held is written first, in its place
        self._write_note({"note": text, "time": time.time()})

    def aside(self, text: str):
        """A note that does not end anything: sentences being said go on, entries still being checked
        are written before it (e.g. a line read again into the meeting)."""
        item = {"note": text, "time": time.time()}
        if self.held:
            self.held.append((0.0, item, 0.0, None, None))
        else:
            self._write_note(item)

    def _write_note(self, item: dict):
        if self.path is not None:
            with self.path.open("a", encoding="utf-8") as f:
                f.write(f"_— {item['note']} —_\n\n")
        self._tell(item)

    def close(self):
        for d in WHO:
            self.feed(d, "endpoint", "")
        self._release_held(everything=True)

    def text(self) -> str:
        return self.path.read_text(encoding="utf-8") if self.path is not None else ""

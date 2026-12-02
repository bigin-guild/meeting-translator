"""Caption model: turns engine events into the few lines an overlay shows.

Each finished translation is paired with the source sentence(s) it came from,
so an overlay can show bilingual captions (small original above each
translation). The unfinished part is shown live: the source as it is
recognized, the translation as it is being written.

Final text only grows, the unstable tail (partials) is rewritten by the engine
all the time. An overlay that must never change words already on screen asks
for lines without partials (`partials=False`) and reveals each stream (originals,
translations) as one sequence of words: every line knows at which word of its
stream it starts (`src_at` / `dst_at`), so a sentence moving from the live line
into the history keeps the words already shown.
"""
from __future__ import annotations

import time
from collections import deque
from dataclasses import dataclass

from .text import SentenceBuffer, words

GENDER_NAMES = {"m": "Nam", "f": "Nữ"}  # mt.pitch's verdicts


def speaker_name(speaker: str, gender: str | None = None) -> str:
    """How a meeting speaker is labelled: "Nam 2" / "Nữ 3" once their voice's pitch told (mt.pitch,
    with "Tự chọn giọng nam/nữ theo người nói" on), else "Người 2". The number is Soniox's."""
    return f"{GENDER_NAMES.get(gender or '', 'Người')} {speaker}"


@dataclass
class Line:
    src: str     # original sentence(s); may be empty if only the translation is known
    dst: str     # translation
    live: bool   # still being recognized / translated
    src_at: int = 0  # index of the line's first word in the stream of final originals
    dst_at: int = 0  # ... and of final translations
    speaker: str | None = None  # who said it ("1", "2"...), with diarization


class Captions:
    def __init__(self, keep: int = 12):  # >= the largest history an overlay can ask for
        self.pairs: deque[Line] = deque(maxlen=keep)
        self.buf = {"src": SentenceBuffer(), "dst": SentenceBuffer()}
        self.src_done: list[str] = []  # finished source sentences still waiting for their translation
        self.partial = ""              # unstable translation tail
        self.src_partial = ""          # unstable source tail
        self.same_partial = ""         # unstable tail of speech already in the target language (same_tail)
        self.at = {"src": 0, "dst": 0}  # final words of each stream already in self.pairs (also evicted ones)
        self.updated = 0.0             # time.monotonic() of the last visible change
        # diarization: the speaker now, who said each sentence of src_done, and who began the
        # original still in its buffer
        self.speaker: str | None = None
        self.done_spk: list[str | None] = []
        self.buf_spk: str | None = None
        self.speakers: set[str] = set()  # everyone heard so far

    def _take_src(self, sentences: list[str]):
        """Finished originals join src_done, each with who said it."""
        self.src_done += sentences
        self.done_spk += [self.buf_spk] * len(sentences)

    def _pair(self, dst: str):
        # the original may still sit in its buffer, waiting for the space that confirms its end
        if self.buf["src"].at_sentence_end():
            self._take_src(self.buf["src"].flush())
        src = " ".join(self.src_done)
        spk = self.done_spk[0] if self.done_spk else self.speaker
        self.pairs.append(Line(src, dst, False, self.at["src"], self.at["dst"], spk))
        self.at["src"] += len(words(src))
        self.at["dst"] += len(words(dst))
        self.src_done, self.done_spk = [], []

    def new_connection(self):
        """Soniox numbers speakers anew on every connection: forget who was heard (lines on screen
        keep their labels)."""
        self.speaker = self.buf_spk = None
        self.speakers = set()

    def labelled(self) -> bool:
        """More than one person spoke: lines are worth labelling with who said them."""
        return len(self.speakers) > 1

    def feed(self, kind: str, text: str) -> bool:
        """Returns True when what should be shown changed."""
        if kind == "speaker":  # announced before the new speaker's first words: nothing to redraw yet
            self.speaker = text
            self.speakers.add(text)
            return False
        if kind == "src":
            # Soniox sends a segment's translation before the next segment's original:
            # new original speech means a translation ending a sentence is complete.
            self.src_partial = ""
            if not self.buf["src"].pending.strip():  # a new original sentence begins: whose is it
                self.buf_spk = self.speaker
            done = self.buf["src"].push(text)  # releases the previous original sentence
            self._take_src(done)
            if done and self.buf["src"].pending.strip():  # the words left over began the next one
                self.buf_spk = self.speaker
            if self.buf["dst"].at_sentence_end():
                for s in self.buf["dst"].flush():
                    self._pair(s)
        elif kind in ("dst", "same"):  # same: spoken in the target language, shown as is
            self.partial = ""
            for s in self.buf["dst"].push(text):
                self._pair(s)
        elif kind == "dst_partial":
            self.partial = text
        elif kind == "same_partial":
            self.same_partial = text
        elif kind == "src_partial":
            self.src_partial = text
        elif kind == "fin":
            # a finalize at a short pause (fast finalize) can fall mid-sentence, even mid-word:
            # close only what ends like a sentence, the rest goes on with the next words
            if self.buf["src"].at_sentence_end():
                self._take_src(self.buf["src"].flush())
            if self.buf["dst"].at_sentence_end():
                for s in self.buf["dst"].flush():
                    self._pair(s)
        elif kind == "endpoint":
            # whatever was unstable has been finalized by now
            self.partial = self.src_partial = self.same_partial = ""
            self._take_src(self.buf["src"].flush())
            for s in self.buf["dst"].flush():
                self._pair(s)
        else:
            return False
        self.updated = time.monotonic()
        return True

    def _live(self, partials: bool) -> tuple[str, str]:
        src_tail = self.buf["src"].pending + (self.src_partial if partials else "")
        src = " ".join(self.src_done + [src_tail.strip()]).strip()
        dst = (self.buf["dst"].pending + (self.partial if partials else "")).strip()
        return src, dst

    def lines(self, history: int, partials: bool = True) -> list[Line]:
        """The newest history + 1 lines, newest last: `history` finished pairs plus the one still
        being spoken, or, while nobody speaks, the last history + 1 finished pairs (the sentence
        just said stays on screen once it is final). The live line never pushes a kept one out.

        partials=False: only final text, which never changes once it is there."""
        src_live, dst_live = self._live(partials)
        spk = (self.done_spk[0] if self.done_spk
               else self.buf_spk if self.buf["src"].pending.strip() else self.speaker)
        live = [Line(src_live, dst_live, True, self.at["src"], self.at["dst"], spk)] if src_live or dst_live else []
        keep = max(0, history) + (0 if live else 1)
        out = list(self.pairs)[-keep:] if keep else []
        return out + live

    def total(self, kind: str) -> int:
        """Final words of a stream ("src" / "dst") so far, the live line included."""
        src, dst = self._live(False)
        return self.at[kind] + len(words(src if kind == "src" else dst))

    def same_tail(self) -> str:
        """Speech in the target language not final yet (same_partial). Soniox makes it final ~5 s after
        it is heard (translated speech: ~1 s), so an overlay that draws final text only shows it too, in
        a faint style: it may still change, but it is in your own language."""
        return self.same_partial.strip()

    def hearing(self) -> bool:
        """Something is being recognized or translated that is not final yet."""
        return bool(self.partial.strip() or self.src_partial.strip())

    def empty(self, partials: bool = True) -> bool:
        return not self.lines(0, partials)

    def clear(self):
        self.pairs.clear()
        self.src_done, self.done_spk = [], []
        self.new_connection()
        self.partial = self.src_partial = self.same_partial = ""
        self.at = {"src": 0, "dst": 0}
        for b in self.buf.values():
            b.flush()


_SENTENCE_END = (".", "!", "?", "…", "。", "？", "！")


def _ends_sentence(text: str) -> bool:
    return text.rstrip().rstrip("\"')]").endswith(_SENTENCE_END)


@dataclass
class Paragraph:
    speaker: str | None
    src: str = ""
    dst: str = ""
    done: bool = False


class Paragraphs:
    """The "paragraph" caption layout (as the live transcript window reads): each turn of speech one
    flowing paragraph, the translation as one text rather than sentence pairs; the original, when shown,
    as a paragraph of its own above it. A paragraph ends when the speaker changes, at Soniox's endpoint,
    or at a pause (soniox "pause") where its text ends a sentence; a long talk with no pause is cut past
    MAX_CHARS at a sentence end. The unstable tails: the original's (src_partial) and, for speech already
    in the target language, the words not final yet (same_partial); a translation's is never shown."""

    KEEP = 8          # paragraphs kept (the box shows the newest rows of them)
    MAX_CHARS = 600   # a paragraph with no pause is cut past this, at a sentence end

    def __init__(self):
        self.paras: deque[Paragraph] = deque(maxlen=self.KEEP)
        self.speaker: str | None = None
        self.speakers: set[str] = set()
        self.phase = ""  # "src" / "dst": which side the current segment is on
        self.src_part = self.same_part = ""
        self.updated = 0.0
        # the previous speaker's paragraph whose last words' translation had not come when the next
        # speaker began (Soniox can send it after the next speaker's first words): it takes that
        # translation, until it ends a sentence, an original follows it, or an endpoint
        self.waiting: Paragraph | None = None
        self.waiting_dst = False
        self.dst_spk: str | None = None  # whose words the translation now arriving is (soniox dst_speaker)

    def current(self) -> Paragraph | None:
        return self.paras[-1] if self.paras and not self.paras[-1].done else None

    def _open(self) -> Paragraph:
        p = self.current()
        if p is None:
            p = Paragraph(self.speaker)
            self.paras.append(p)
        return p

    def _close(self):
        p = self.current()
        if p is not None:
            p.done = True
        self.phase = ""

    def feed(self, kind: str, text) -> bool:
        """Returns True when what should be shown changed."""
        if kind == "speaker":
            if text != self.speaker:
                p = self.current()
                if p is not None and self.phase == "src" and p.src.strip():
                    self.waiting, self.waiting_dst = p, False  # its translation is still to come
                self._close()
                self.speaker = text
                self.speakers.add(text)
            return False
        if kind == "dst_speaker":
            self.dst_spk = text
            if self.waiting is not None and text != self.waiting.speaker:
                self.waiting = None  # the next speaker's translation: the previous one's is complete
            return False
        if kind == "dst" and self.waiting is not None:
            w = self.waiting
            w.dst += text
            self.waiting_dst = True
            # whose translation it is, when Soniox tells (dst_speaker): until the next speaker's begins;
            # otherwise a guess: until it ends a sentence
            if self.dst_spk is None and _ends_sentence(w.dst):
                self.waiting = None
        elif kind == "src":
            if self.waiting is not None and self.waiting_dst and self.dst_spk is None:
                self.waiting = None  # an original after its translation: that translation is complete
            self._open().src += text
            self.phase = "src"
        elif kind in ("dst", "same"):
            p = self._open()
            p.dst += text
            self.phase = "dst"
            if kind == "same" and len(p.dst) > self.MAX_CHARS and _ends_sentence(p.dst):
                self._close()
        elif kind == "src_partial":
            self.src_part = text or ""
        elif kind == "same_partial":
            self.same_part = text or ""
        elif kind == "pause":
            p = self.current()
            if p is None or self.phase != "dst":  # (a segment's translation still to come: not here)
                return False
            if _ends_sentence(p.dst or p.src) or len(p.dst) > self.MAX_CHARS:
                self._close()
                return True
            return False
        elif kind == "endpoint":
            self._close()
            self.waiting = None
            self.src_part = self.same_part = ""
        else:
            return False
        self.updated = time.monotonic()
        return True

    def labelled(self) -> bool:
        return len(self.speakers) > 1

    def empty(self) -> bool:
        return not any(p.src or p.dst for p in self.paras) and not self.same_part.strip()

    def new_connection(self):
        """Soniox numbers speakers anew: forget who was heard (paragraphs keep their labels)."""
        self._close()
        self.waiting = self.dst_spk = None
        self.speaker = None
        self.speakers = set()

    def clear(self):
        self.paras.clear()
        self.new_connection()
        self.src_part = self.same_part = ""

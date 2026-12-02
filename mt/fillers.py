"""Tidy spoken text for the transcript: filler words and stammered repeats out.

Speech recognition writes what was said, hesitations included: "So I'm, I'm going to
I'm going to run all three", "and, uh, and you guys". Read back (and summarized) that
is noise, so the transcript keeps the words, not the stammer:

  - filler words on their own: um, uh, erm, hmm, mm-hmm; Vietnamese ờ, ừm
    ("yeah", "okay", "ừ" are answers, not fillers: they stay)
  - "kiểu như," as a filler (the translation of "like,"): between commas or opening a sentence
  - a phrase of 2-4 words said twice in a row: "I'm going to I'm going to" -> once
  - one word said again after a comma: "I, I, I think", "khi, khi, khi" -> once
    (without a comma a doubled word may be meant: Vietnamese "từ từ", "very very")

clean() is used for the transcript and for what the translated voice says (soniox.speak, one
spoken piece at a time, so a repeat split across two pieces stays). Live captions use live():
the fillers only, since a repeat needs the words that follow. The voice also leaves out a
sentence that is only an answer ("Ừ.", backchannel()). The raw event log keeps everything.
"""
from __future__ import annotations

import re

FILLERS = {"um", "umm", "uh", "uhh", "uhm", "erm", "er", "hmm", "hm", "mm", "mmm", "mhm", "mm-hmm",
           "uh-huh", "uh-uh", "ờ", "ừm", "ờm", "ơ", "hừm"}
TOKEN = re.compile(r"(\W*)([\w'’-]*\w|\w)?(\W*)", re.UNICODE)
END = re.compile(r"[.!?…]")


def _split(text: str) -> list[list[str]]:
    """Tokens as [lead, word, trail]; e.g. "(well," -> ["(", "well", ","]."""
    out = []
    for raw in text.split():
        m = TOKEN.fullmatch(raw)
        out.append([m.group(1), m.group(2) or "", m.group(3)] if m else ["", raw, ""])
    return out


def _core(tok: list[str]) -> str:
    return tok[1].lower().replace("’", "'")


def _starts_sentence(toks: list[list[str]], i: int) -> bool:
    return i == 0 or bool(END.search(toks[i - 1][2]))


def _drop(toks: list[list[str]], i: int, n: int, keep_trail: bool):
    """Remove toks[i:i+n]; a sentence end they carried goes to the word before, and a capital
    at a sentence start goes to the word after."""
    gone = toks[i:i + n]
    del toks[i:i + n]
    if keep_trail and END.search(gone[-1][2]):
        if i > 0:
            toks[i - 1][2] = re.sub(r"[,;:]+$", "", toks[i - 1][2]) + gone[-1][2].strip(",;: ")
    if i < len(toks) and gone[0][1][:1].isupper() and _starts_sentence(toks, i):
        toks[i][1] = toks[i][1][:1].upper() + toks[i][1][1:]
    if i < len(toks) and gone[0][0] and not toks[i][0]:
        toks[i][0] = gone[0][0]  # an opening quote or bracket stays


# "kiểu như," said as a filler ("like," in English): between commas, or a sentence's start followed by
# a comma. "kiểu như Python" (= such as) has no comma after it and stays.
_KIEU_NHU_MID = re.compile(r",\s*kiểu như\s*,(?=\s*\S)", re.IGNORECASE)
_KIEU_NHU_END = re.compile(r",\s*kiểu như\s*,\s*$", re.IGNORECASE)
_KIEU_NHU_HEAD = re.compile(r"(^|[.!?…]\s+)kiểu như\s*,\s*(\w)", re.IGNORECASE)


def _phrases(text: str) -> str:
    text = _KIEU_NHU_END.sub(",", text)
    text = _KIEU_NHU_MID.sub("", text)
    return _KIEU_NHU_HEAD.sub(lambda m: m.group(1) + m.group(2).upper(), text)


def _tidy(text: str, repeats: bool) -> str:
    toks = _split(_phrases(text))
    i = 0
    while i < len(toks):  # fillers
        if _core(toks[i]) in FILLERS:
            _drop(toks, i, 1, keep_trail=True)
        else:
            i += 1
    changed = repeats
    while changed:  # repeats, the longest first
        changed = False
        for n in (4, 3, 2, 1):
            i = 0
            while i + 2 * n <= len(toks):
                a, b = toks[i:i + n], toks[i + n:i + 2 * n]
                same = [_core(t) for t in a] == [_core(t) for t in b] and all(_core(t) for t in a)
                if same and not END.search(a[-1][2]) and (n > 1 or "," in a[-1][2]) \
                        and not a[0][1].isdigit():
                    _drop(toks, i, n, keep_trail=False)
                    changed = True
                else:
                    i += 1
    out = " ".join(lead + word + trail for lead, word, trail in toks)
    out = re.sub(r"\s+([,.!?…;:])", r"\1", out)
    out = re.sub(r",(\s*,)+", ",", out)
    out = re.sub(r"^[\s,;:]+", "", out)
    out = re.sub(r",\s*([.!?…])", r"\1", out)
    if not re.search(r"\w", out):
        return ""
    if text.strip()[:1].isupper() and out[:1].islower():
        out = out[:1].upper() + out[1:]
    return out.strip()


def clean(text: str) -> str:
    """Fillers and stammered repeats out (the transcript, the voice)."""
    return _tidy(text, repeats=True)


def live(text: str) -> str:
    """Filler words out, as soon as they are on screen (live captions): a repeat needs the words that
    follow it, so repeats stay. "" when nothing but fillers is left."""
    return _tidy(text, repeats=False) if text.strip() else text


# a whole sentence that is only an answer while someone else speaks ("Yeah." -> "Ừ."): the transcript
# and the captions keep it, the voice does not read it out
BACKCHANNEL = {"ừ", "ờ", "à", "vâng", "ừ ừ", "vâng vâng", "à à", "ờ ờ"}


def backchannel(sentence: str) -> bool:
    return re.sub(r"[\W_]+", " ", sentence.lower()).strip() in BACKCHANNEL


CUT_OFF = ("—", "–", "-", "…", "...")


class Repeats:
    """Speakers talking over each other cut themselves off and start again ("Let me—" four times in
    a second): each is a sentence of its own, read one after the other it is only noise. A cut-off
    fragment of at most `max_words` words that was just read (within `window` seconds) is not read
    again. Only for the voice: captions and the transcript keep every one."""

    def __init__(self, window: float = 6.0, max_words: int = 6):
        self.window, self.max_words = window, max_words
        self._seen: dict[str, float] = {}

    def again(self, sentence: str, now: float) -> bool:
        """True when this sentence is a cut-off fragment read within the window (and is not remembered
        as read again); otherwise it is remembered and False is returned."""
        text = sentence.strip()
        if not text.endswith(CUT_OFF) or len(text.split()) > self.max_words:
            return False
        key = re.sub(r"[\W_]+", " ", text.lower()).strip()
        self._seen = {k: t for k, t in self._seen.items() if now - t <= self.window}
        if key in self._seen:
            return True
        self._seen[key] = now
        return False

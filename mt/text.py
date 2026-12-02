"""Sentence segmentation and console rendering for streaming text."""
from __future__ import annotations

import os
import re
import shutil
import sys


CJK = "぀-ヿ㐀-鿿가-힯"  # no spaces between words: one character is one word
TOKEN = re.compile(rf"\s*(?:[{CJK}]|[^\s{CJK}]+)")


def words(text: str) -> list[str]:
    """Words with their leading space; "".join(words(t)) == t without its leading/trailing space."""
    return TOKEN.findall(text)


class SentenceBuffer:
    """Accumulates streamed text and releases complete sentences.

    A sentence is only released once whitespace follows its end punctuation,
    so "3.5" or "v2.1" arriving token by token is never split. The tail is
    released by flush() (endpoint / idle timeout).
    """

    _end = re.compile(r"[.!?…]+[\"')\]]*\s+")

    def __init__(self, max_chars: int = 220):
        self.pending = ""
        self.max_chars = max_chars

    def push(self, text: str) -> list[str]:
        self.pending += text
        out = []
        while m := self._end.search(self.pending):
            out.append(self.pending[: m.end()].strip())
            self.pending = self.pending[m.end():]
        if len(self.pending) > self.max_chars:  # run-on sentence: cut at a comma or space
            cut = self.pending.rfind(", ")
            if cut < 0:
                cut = self.pending.rfind(" ")
            if cut > 0:
                out.append(self.pending[: cut + 1].strip())
                self.pending = self.pending[cut + 1:]
        return [s for s in out if s]

    _tail_end = re.compile(r"[.!?…]+[\"')\]]*\s*$")

    def at_sentence_end(self) -> bool:
        """The pending text ends like a sentence, only the confirming space is missing."""
        return bool(self._tail_end.search(self.pending))

    def flush(self) -> list[str]:
        s, self.pending = self.pending.strip(), ""
        return [s] if s else []


def split_sentences(text: str) -> list[str]:
    """Cut text at sentence ends, by the same rule as SentenceBuffer ("3.5" stays whole)."""
    parts, start = [], 0
    for m in SentenceBuffer._end.finditer(text):
        parts.append(text[start:m.end()].strip())
        start = m.end()
    parts.append(text[start:].strip())
    return [p for p in parts if p]


class Display:
    """Finished sentences become permanent lines; the unfinished translation
    is redrawn in place on the last console line."""

    def __init__(self, src_label: str, dst_label: str):
        os.system("")  # enables ANSI escapes on legacy Windows consoles
        try:
            sys.stdout.reconfigure(encoding="utf-8")
        except Exception:
            pass
        self.labels = {"src": src_label.upper(), "dst": dst_label.upper()}
        self.buf = {"src": SentenceBuffer(), "dst": SentenceBuffer()}
        self.partial = ""
        self.live = False

    def _clear(self):
        if self.live:
            sys.stdout.write("\r\x1b[2K")
            self.live = False

    def _line(self, kind: str, text: str):
        self._clear()
        if kind == "src":
            print(f"\x1b[2m{self.labels['src']} | {text}\x1b[0m")
        elif kind == "dst":
            print(f"{self.labels['dst']} | {text}")
        else:
            print(f"\x1b[31m!! {text}\x1b[0m")

    def _redraw(self):
        tail = (self.buf["dst"].pending + self.partial).replace("\n", " ").lstrip()
        if not tail:
            self._clear()
            return
        label = self.labels["dst"]
        width = max(20, shutil.get_terminal_size((100, 20)).columns - len(label) - 5)
        sys.stdout.write(f"\r\x1b[2K{label} > {tail[-width:]}")
        sys.stdout.flush()
        self.live = True

    def feed(self, kind: str, text: str):
        if kind == "same":  # already in the target language: shown like a translation
            kind = "dst"
        if kind in ("src", "dst"):
            if kind == "dst":
                self.partial = ""
            for s in self.buf[kind].push(text):
                self._line(kind, s)
        elif kind == "dst_partial":
            self.partial = text
        elif kind == "endpoint":
            for k in ("src", "dst"):
                for s in self.buf[k].flush():
                    self._line(k, s)
        elif kind == "error":
            self._line("error", text)
        else:
            return
        self._redraw()

    def close(self):
        self.partial = ""
        self.feed("endpoint", "")
        self._clear()

"""App settings, saved as JSON in the user's profile."""
from __future__ import annotations

import json
import os
from dataclasses import asdict, dataclass, field, fields
from pathlib import Path


QUICK_LANGS = 3  # speak: language slots, each with its own hotkey


@dataclass
class Direction:
    enabled: bool = False
    translate: bool = True  # False: recognize only (originals as captions), no translation is requested
    captions: bool = True
    voice: bool = False
    src: str = "en"
    dst: str = "vi"
    device: str = ""        # mic name for speak; loopback device name for listen when source == 'device'
    voice_out: str = "none"  # output device for the translated voice, 'none' = do not play
    source: str = "system"   # listen only: "system" (all but this app) | "app:<exe>" | "device" | "cable:<recording end>"
    # speak only: "always" = everything you say is translated; "key" = translated while ptt_key is
    # held, your own voice otherwise; "real" = no translation, the meeting hears your own voice
    mode: str = "always"
    last_mode: str = "always"  # speak only: the translating mode Ctrl+Alt+V returns to from "real"
    ptt_key: str = "RCTRL"   # see winutil.PTT_KEYS
    # speak only: languages to switch the translation into with one key each (lang1_hotkey...;
    # '' = slot unused), for a meeting with people of several languages (e.g. Korean and American)
    quick_langs: list = field(default_factory=lambda: [""] * QUICK_LANGS)

    @property
    def ptt(self) -> bool:
        return self.mode == "key"
    voice_volume: float = 1.0  # translated voice, 0..2
    input_volume: float = 1.0  # captured audio (mic / meeting) as recognition hears it, 0.2..2


SPEAK_MODES = ("real", "key", "always")
HISTORY_MAX = 10  # captions.Captions keeps a few more than this
LAYOUTS = ("lines", "sentences", "paragraph")  # paragraph: as the live transcript window reads
ROWS_MAX = 12


@dataclass
class Overlay:
    preset: str = "bottom"   # see overlay.PRESETS, or 'custom' once dragged
    x: int = -1
    y: int = -1
    w: int = 900
    h: int = 140
    font_size: int = 22
    opacity: float = 0.82
    history: int = 2            # finished sentences kept on screen, besides the one being spoken
    show_source: bool = False   # bilingual: small original above each translation
    source_scale: float = 0.6   # original text size relative to the translation
    show_speaker: bool = True   # "Người 1: ", "Nam 2: " before a line, with one speaker too
    visible: bool = True
    typewriter: bool = True     # newest translation appears word by word
    # lines: a box of `rows` text rows, the newest words always on the bottom row and older text rolling
    # up out of the top (roll-up captions, like live TV); sentences: `history` whole sentences + the live one
    layout: str = "lines"
    rows: int = 4               # lines layout: rows of translation-size text


@dataclass
class Settings:
    listen: Direction = field(default_factory=lambda: Direction(
        enabled=True, captions=True, voice=False, src="auto", dst="vi", voice_out="none"))
    speak: Direction = field(default_factory=lambda: Direction(
        enabled=False, captions=True, voice=True, src="vi", dst="en", voice_out="CABLE Input",
        quick_langs=["en"] + [""] * (QUICK_LANGS - 1)))
    listen_overlay: Overlay = field(default_factory=lambda: Overlay(preset="bottom", h=190, show_source=True))
    speak_overlay: Overlay = field(default_factory=lambda: Overlay(
        preset="top", w=640, h=90, font_size=16, history=0, rows=2))
    tts_speed: float = 1.1     # listen: Soniox TTS speaking rate of the voice read to you
    speak_tts_speed: float = 1.1  # speak: ... of your translated voice in the meeting
    catch_up: float = 1.2      # extra tempo for sentences that had to wait (1.0 = off)
    voice_name: str = "Adrian"        # listen: reads the meeting's translation to you
    speak_voice_name: str = "Adrian"  # speak: your translated voice in the meeting (e.g. a cloned voice ID)
    voice_per_speaker: bool = False  # listen: each meeting speaker read in a voice of their own
    voice_by_gender: bool = False    # ... a man's or a woman's voice, by the pitch of theirs (mt.pitch)
    # listen: the next speaker's translation is read while the previous one's still plays (two voices
    # at once, left / right, see soniox._Tracks) instead of waiting for it
    overlap_voices: bool = False
    terms: str = ""            # glossary, comma-separated
    translation_terms: str = ""  # "source = target" pairs, comma-separated; a bare term stays untranslated
    hide_after_s: float = 6.0  # captions fade after this much silence (0 = never)
    original_volume: float = 1.0  # meeting app's own volume while translating, 0.1..1
    duck_only: bool = True        # lower it only while the translated voice speaks
    cable_auto: bool = True       # "Qua cáp ảo": send the apps' sound into the cable while translating (mt.approute)
    # Nói into a virtual cable: the meeting apps record from its other end (their mic) while translating
    mic_auto: bool = True
    # your own voice in the meeting (mt.audio.OwnVoice): real-voice mode, key up, Nói not running
    own_volume: float = 1.0       # 0..2, on top of the automatic level
    own_auto_level: bool = True   # as loud as the translated voice
    own_reduce_room: bool = True  # sounds from the rest of the room stay down between your words
    save_transcript: bool = True
    # listen: ask Soniox to close a phrase at every 0.3 s pause. Off by default: measured in a real meeting
    # it cut 23% of captions into fragments (vs ~10%) for only ~0.1-0.2 s less delay.
    fast_finalize: bool = False
    transcript_dir: str = ""   # '' = Documents\MeetingTranslator
    # app-wide (not part of a profile)
    debug_log: bool = False              # write every engine event (partials, finalize marks) to logs/*.jsonl
    save_audio: bool = False             # also save what Soniox hears to logs/*.wav (to compare engines)
    # a meeting sentence whose start was heard as the target language is translated again by the fastest
    # AI with a key (mt/mishear.py): that sentence goes to that AI provider
    mishear_ai: bool = True
    compact: bool = False                # running as the small floating bar instead of the full window
    compact_x: int = -1                  # -1 = default spot: top right of the screen
    compact_y: int = -1
    summary_provider: str = "anthropic"  # see summary.PROVIDERS
    summary_model: str = ""              # '' = the provider's default
    hotkeys: bool = True
    # start / stop and pause / go on (Ctrl+Alt+S was taken by other apps for some people: their choice)
    run_hotkey: str = "Ctrl+Alt+S"
    pause_hotkey: str = "Ctrl+Alt+P"
    edit_hotkey: str = "Ctrl+Alt+E"   # caption position: drag to move / resize, again to lock
    # speak: translate your words into speak.quick_langs[0], [1], [2] from now on (no restart)
    lang1_hotkey: str = "Ctrl+Alt+1"
    lang2_hotkey: str = "Ctrl+Alt+2"
    lang3_hotkey: str = "Ctrl+Alt+3"
    # the live transcript window (mt.transcriptwin): its show / hide key, how solid it is, where it was
    transcript_hotkey: str = "Ctrl+Alt+L"
    transcript_opacity: float = 0.9    # 0.3-1.0
    transcript_geometry: str = ""      # Tk geometry ("560x640+100+80"); '' = default size, placed by Windows
    # the notes window (mt.noteswin): its key, how solid it is, its text size, where it was. The notes
    # themselves are in notes.txt next to settings.json (notes_path)
    notes_hotkey: str = "Ctrl+Alt+N"
    notes_opacity: float = 0.9         # 0.3-1.0
    notes_font: int = 12               # 9-28
    notes_geometry: str = ""
    close_to_tray: bool = True
    tray_hint_shown: bool = False        # "still running in the tray" was shown once: not again
    profiles: dict = field(default_factory=dict)  # name -> snapshot()
    current_profile: str = ""


APP_WIDE = ("hotkeys", "run_hotkey", "pause_hotkey", "edit_hotkey", "close_to_tray", "tray_hint_shown", "debug_log",
            "save_audio", "mishear_ai", "compact", "compact_x", "compact_y", "summary_provider", "summary_model",
            "lang1_hotkey", "lang2_hotkey", "lang3_hotkey",
            "transcript_hotkey", "transcript_opacity", "transcript_geometry",
            "notes_hotkey", "notes_opacity", "notes_font", "notes_geometry",
            "profiles", "current_profile", "cable_auto", "mic_auto")


def snapshot(s: "Settings") -> dict:
    """The per-meeting part of the settings, stored in a profile."""
    d = asdict(s)
    for k in APP_WIDE:
        d.pop(k, None)
    return d


def apply_profile(s: "Settings", data: dict) -> "Settings":
    """A copy of s with a profile's values; app-wide fields are kept."""
    new = _fill(Settings, data)
    for k in APP_WIDE:
        setattr(new, k, getattr(s, k))
    return new


def notes_path() -> Path:
    """The notes window's text (mt.noteswin): a plain file, it can be long and is not a setting."""
    return path().parent / "notes.txt"


def transcript_dir(s: "Settings") -> Path:
    if s.transcript_dir:
        return Path(s.transcript_dir)
    return Path.home() / "Documents" / "MeetingTranslator"


def path() -> Path:
    base = os.environ.get("APPDATA") or str(Path.home())
    return Path(base) / "MeetingTranslator" / "settings.json"


def _fill(cls, data: dict):
    obj = cls()
    for f in fields(cls):
        if f.name not in data:
            continue
        cur = getattr(obj, f.name)
        val = data[f.name]
        if hasattr(cur, "__dataclass_fields__") and isinstance(val, dict):
            val = _fill(type(cur), val)
        elif type(cur) in (int, float) and isinstance(val, (int, float)):
            val = type(cur)(val)
        elif type(cur) is not type(val):
            continue  # wrong type in the file: keep the default
        setattr(obj, f.name, val)
    if cls is Direction and "mode" not in data and data.get("ptt") is True:
        obj.mode = "key"  # settings from before the three modes: push-to-talk was a switch
    if cls is Direction and obj.mode not in SPEAK_MODES:
        obj.mode = "always"
    if cls is Overlay and "history" not in data and isinstance(data.get("lines"), int):
        obj.history = data["lines"] - 1  # "lines" counted the sentence being spoken: same view as before
    if cls is Overlay:
        obj.history = max(0, min(HISTORY_MAX, obj.history))
        if "layout" not in data and "h" in data:
            # settings from before the lines layout: as many rows as the box you sized holds
            # (a row of Segoe UI is about 1.77 x the point size in pixels, plus ~20 px padding)
            obj.rows = round((obj.h - 20) / (obj.font_size * 1.77))
        obj.rows = max(1, min(ROWS_MAX, obj.rows))
        if obj.layout not in LAYOUTS:
            obj.layout = "lines"
    if cls is Direction:
        langs = [c if isinstance(c, str) else "" for c in obj.quick_langs][:QUICK_LANGS]
        obj.quick_langs = langs + [""] * (QUICK_LANGS - len(langs))
    if cls is Direction and obj.last_mode not in ("key", "always"):
        obj.last_mode = "always"
    if cls is Settings:
        # speak always speaks its translation: "no voice" is the "real" mode now (the old switch,
        # off, left the meeting hearing nothing at all)
        obj.speak.voice = True
        sp = data.get("speak") if isinstance(data.get("speak"), dict) else {}
        if data and "quick_langs" not in sp:  # settings from before the language keys: today's language first
            alt = sp.get("alt_dst") if isinstance(sp.get("alt_dst"), str) else ""
            obj.speak.quick_langs = [obj.speak.dst, alt if alt != obj.speak.dst else ""] + [""] * (QUICK_LANGS - 2)
        if data and "speak_voice_name" not in data:
            obj.speak_voice_name = obj.voice_name  # settings from before the split: one voice for both
        if data and "speak_tts_speed" not in data:
            obj.speak_tts_speed = obj.tts_speed  # settings from before the split: one speed for both
        obj.tts_speed = round(max(0.7, min(1.3, obj.tts_speed)), 2)
        obj.speak_tts_speed = round(max(0.7, min(1.3, obj.speak_tts_speed)), 2)
        obj.transcript_opacity = round(max(0.3, min(1.0, obj.transcript_opacity)), 2)
        obj.notes_opacity = round(max(0.3, min(1.0, obj.notes_opacity)), 2)
        obj.notes_font = max(9, min(28, int(obj.notes_font)))
        if data and "tray_hint_shown" not in data:
            obj.tray_hint_shown = True  # settings from before the flag: the hint was shown at every close
    return obj


def load(p: Path | None = None) -> Settings:
    p = p or path()
    try:
        return _fill(Settings, json.loads(p.read_text(encoding="utf-8")))
    except (OSError, ValueError):
        return Settings()


def save(s: Settings, p: Path | None = None):
    p = p or path()
    p.parent.mkdir(parents=True, exist_ok=True)
    tmp = p.with_suffix(".tmp")
    tmp.write_text(json.dumps(asdict(s), ensure_ascii=False, indent=2), encoding="utf-8")
    tmp.replace(p)

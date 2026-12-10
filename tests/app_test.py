"""Offline tests for the desktop app pieces: settings, captions, overlay layout,
the background session (against the fake Soniox servers of mock_test.py) and a
GUI smoke test (creates real Tk windows briefly).

  python tests/app_test.py
"""
import asyncio
import json
import os
import re
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / "tests"))
# AI calls made by the tests are counted in a file of their own, not the user's usage.jsonl
os.environ["MT_USAGE_PATH"] = str(Path(tempfile.mkdtemp()) / "usage.jsonl")


from runner import Skip, run  # noqa: E402


class _Clock:
    """Stands in for the `time` module inside one mt module (`audio.time = _Clock()`): monotonic() is the
    test's own clock, so timed behaviour is checked without waiting on, or racing, the machine's clock."""

    def __init__(self):
        self.now = 1000.0

    def monotonic(self):
        return self.now

    def __getattr__(self, name):
        return getattr(time, name)


def _mic_refused(error):
    """The microphone did not open, on a machine whose Windows privacy settings keep desktop apps from it."""
    if not isinstance(error, OSError) or error.errno != -9996:  # PortAudio's "Invalid device" for a refused open
        return False
    import winreg
    store = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone"
    for hive, key in ((winreg.HKEY_LOCAL_MACHINE, store), (winreg.HKEY_CURRENT_USER, store),
                      (winreg.HKEY_CURRENT_USER, store + r"\NonPackaged")):
        try:
            with winreg.OpenKey(hive, key) as k:
                if winreg.QueryValueEx(k, "Value")[0] == "Deny":
                    return True
        except OSError:
            pass
    return False


def test_settings_roundtrip():
    from mt import settings
    tmp = Path(tempfile.mkdtemp()) / "s.json"
    s = settings.load(tmp)  # missing file -> defaults
    assert s.listen.dst == "vi" and s.speak.voice_out == "CABLE Input"
    assert s.speak.quick_langs == ["en", "", ""] and s.lang2_hotkey == "Ctrl+Alt+2"
    old = settings._fill(settings.Settings, {"speak": {"dst": "ja", "alt_dst": "ko"}})  # before the language keys
    assert old.speak.quick_langs == ["ja", "ko", ""], old.speak.quick_langs
    odd = settings._fill(settings.Settings, {"speak": {"quick_langs": ["en", 5, "ko", "fr"]}})
    assert odd.speak.quick_langs == ["en", "", "ko"], odd.speak.quick_langs
    s.tts_speed = 1.25
    s.listen_overlay.preset = "custom"
    s.listen_overlay.x = 10
    settings.save(s, tmp)
    t = settings.load(tmp)
    assert t.tts_speed == 1.25 and t.listen_overlay.preset == "custom" and t.listen_overlay.x == 10
    # speak modes: old push-to-talk switch becomes "key"; nonsense falls back to "always"
    tmp.write_text(json.dumps({"speak": {"ptt": True, "ptt_key": "F8"}, "profiles": {}}))
    t = settings.load(tmp)
    assert t.speak.mode == "key" and t.speak.ptt and t.speak.ptt_key == "F8"
    assert settings.apply_profile(t, {"speak": {"ptt": True}}).speak.mode == "key"
    tmp.write_text(json.dumps({"speak": {"mode": "weird"}}))
    assert settings.load(tmp).speak.mode == "always"
    tmp.write_text(json.dumps({"speak": {"mode": "real", "ptt": True}}))
    assert settings.load(tmp).speak.mode == "real"  # an explicit mode wins
    # the old speak voice switch, off, left the meeting hearing nothing: speak always speaks now
    tmp.write_text(json.dumps({"speak": {"voice": False, "last_mode": "real"}, "listen": {"voice": False}}))
    v = settings.load(tmp)
    assert v.speak.voice is True and v.speak.last_mode == "always" and v.listen.voice is False
    assert settings.apply_profile(v, {"speak": {"voice": False}}).speak.voice is True
    # one voice for both directions before the split: the speak voice starts as the same one
    tmp.write_text(json.dumps({"voice_name": "Maya"}))
    w = settings.load(tmp)
    assert (w.voice_name, w.speak_voice_name) == ("Maya", "Maya")
    tmp.write_text(json.dumps({"voice_name": "Maya", "speak_voice_name": "Owen"}))
    assert settings.load(tmp).speak_voice_name == "Owen"
    # one reading speed for both before the split: speak starts at the same speed, then each its own
    tmp.write_text(json.dumps({"tts_speed": 1.25}))
    assert settings.load(tmp).speak_tts_speed == 1.25
    tmp.write_text(json.dumps({"tts_speed": 1.25, "speak_tts_speed": 0.9}))
    assert settings.load(tmp).speak_tts_speed == 0.9
    # unknown keys / wrong types / broken JSON never crash
    tmp.write_text(json.dumps({"tts_speed": "fast", "listen": {"voice": True, "bogus": 1}, "x": 1}))
    u = settings.load(tmp)
    assert u.tts_speed == 1.1 and u.listen.voice is True
    tmp.write_text("{not json")
    assert settings.load(tmp).tts_speed == 1.1


def test_captions():
    from mt.captions import Captions
    c = Captions()
    c.feed("src", "Good morning, everyone.")
    c.feed("dst", "Chào buổi sáng mọi người.")
    c.feed("src", " Revenue grew")
    c.feed("src_partial", " 12.5")          # heard, not final yet
    lines = c.lines(3)
    assert (lines[0].src, lines[0].dst, lines[0].live) == ("Good morning, everyone.", "Chào buổi sáng mọi người.", False)
    assert (lines[1].src, lines[1].dst, lines[1].live) == ("Revenue grew 12.5", "", True), lines[1]  # source before translation
    c.feed("src", " 12.5% this quarter.")
    c.feed("dst", " Doanh thu")
    c.feed("dst_partial", " tăng 12")
    live = c.lines(3)[-1]
    assert live.src == "Revenue grew 12.5% this quarter." and live.dst == "Doanh thu tăng 12", live
    c.feed("dst", " tăng 12,5% trong quý này.")
    c.feed("endpoint", "")
    lines = c.lines(3)
    assert [(l.src, l.dst) for l in lines] == [
        ("Good morning, everyone.", "Chào buổi sáng mọi người."),
        ("Revenue grew 12.5% this quarter.", "Doanh thu tăng 12,5% trong quý này."),
    ], lines
    # nobody speaking: the slot of the live line shows the sentence just finished
    assert [l.dst for l in c.lines(0)] == ["Doanh thu tăng 12,5% trong quý này."] and not c.empty()
    assert [l.dst for l in c.lines(1)] == ["Chào buổi sáng mọi người.", "Doanh thu tăng 12,5% trong quý này."]
    # the next translation starts before the next original: still paired correctly
    c = Captions()
    c.feed("src", "Revenue grew 12.5%.")
    c.feed("dst", "Doanh thu tăng 12,5%.")
    c.feed("dst", " Chúng tôi")
    c.feed("src", " We plan")
    assert [(l.src, l.dst) for l in c.lines(2)] == [
        ("Revenue grew 12.5%.", "Doanh thu tăng 12,5%."), ("We plan", "Chúng tôi")], c.lines(2)
    # history = finished sentences kept besides the live one (no translation: originals as "same")
    c = Captions()
    for s in ("One.", " Two.", " Three."):
        c.feed("same", s)
    c.feed("dst_partial", " Fo")
    # "Three." waits for the next sentence to confirm its end, so it is still part of the live line
    assert [(l.dst, l.live) for l in c.lines(2)] == [("One.", False), ("Two.", False), ("Three. Fo", True)], c.lines(2)
    assert [(l.dst, l.live) for l in c.lines(1)] == [("Two.", False), ("Three. Fo", True)]
    assert [(l.dst, l.live) for l in c.lines(0)] == [("Three. Fo", True)]  # 0: only what is being said
    c.feed("endpoint", "")  # closes "Three."; the unstable " Fo" is dropped
    assert [(l.dst, l.live) for l in c.lines(2)] == [("One.", False), ("Two.", False), ("Three.", False)]
    assert [l.dst for l in c.lines(0)] == ["Three."] and not c.empty()  # 0: the last sentence stays shown
    # fin (fast finalize at a short pause) is not a sentence end: a word cut in two stays whole
    c = Captions()
    c.feed("src", "If you click, you're directly listen")
    c.feed("dst", "Nếu bạn nhấp vào,")
    c.feed("fin", "")
    assert [(l.src, l.dst, l.live) for l in c.lines(2)] == [("If you click, you're directly listen", "Nếu bạn nhấp vào,", True)]
    c.feed("src", "ing.")
    c.feed("dst", " bạn đang nghe trực tiếp.")
    c.feed("fin", "")  # now it ends like a sentence: closed at once
    assert [(l.src, l.dst, l.live) for l in c.lines(2)] == [
        ("If you click, you're directly listening.", "Nếu bạn nhấp vào, bạn đang nghe trực tiếp.", False)], c.lines(2)
    # old settings: "lines" counted the live sentence, so the same view is history = lines - 1
    from mt import settings
    assert settings._fill(settings.Overlay, {"lines": 3}).history == 2
    assert settings._fill(settings.Overlay, {"lines": 1}).history == 0
    assert settings._fill(settings.Overlay, {"history": 99}).history == settings.HISTORY_MAX
    assert settings.Settings().speak_overlay.history == 0 and settings.Settings().listen_overlay.history == 2
    # settings from before the lines layout: as many rows as the saved box holds, layout "lines"
    old = settings._fill(settings.Overlay, {"h": 190, "font_size": 22})
    assert (old.layout, old.rows) == ("lines", 4), old
    assert settings._fill(settings.Overlay, {"h": 90, "font_size": 16}).rows == 2
    assert settings._fill(settings.Overlay, {"h": 20, "font_size": 22}).rows == 1  # never 0 rows
    assert settings._fill(settings.Overlay, {"rows": 99}).rows == settings.ROWS_MAX
    assert settings._fill(settings.Overlay, {"layout": "bogus"}).layout == "lines"
    kept = settings._fill(settings.Overlay, {"layout": "sentences", "h": 400, "font_size": 22, "rows": 3})
    assert (kept.layout, kept.rows) == ("sentences", 3)  # saved by this version: left as it is
    # the tray hint: new install shows it once; settings from before the flag have seen it already
    assert settings.Settings().tray_hint_shown is False
    assert settings._fill(settings.Settings, {"tts_speed": 1.0}).tray_hint_shown is True
    assert settings._fill(settings.Settings, {"tray_hint_shown": False}).tray_hint_shown is False


def test_overlay_place():
    from mt.overlay import PRESETS, place
    from mt.settings import Overlay
    o = Overlay(w=900, h=140)
    for p in PRESETS:
        x, y, w, h = place(p, 1920, 1080, o)
        assert 0 <= x and x + w <= 1920 and 0 <= y and y + h <= 1080, (p, x, y, w, h)
    x, y, w, h = place("bottom", 1366, 768, Overlay(w=2000, h=140))  # wider than the screen
    assert w <= 1366 - 48
    assert place("custom", 1920, 1080, Overlay(x=5, y=6, w=300, h=100)) == (5, 6, 300, 100)


def test_same_device():
    from mt.session import same_device
    assert same_device("Speakers (2- BOYA CM30) [Loopback]", "Speakers (2- BOYA CM30)")
    assert not same_device("CABLE Input (VB-Audio Virtual Cable) [Loopback]", "Speakers (2- BOYA CM30)")


def test_session():
    import mock_test
    from websockets.asyncio.server import serve

    ports, ready, stop = {}, threading.Event(), threading.Event()

    def servers():
        async def main():
            async with serve(mock_test.soniox_stt, "127.0.0.1", 0) as s1, \
                    serve(mock_test.soniox_tts, "127.0.0.1", 0) as s2:
                ports["stt"] = s1.sockets[0].getsockname()[1]
                ports["tts"] = s2.sockets[0].getsockname()[1]
                ready.set()
                while not stop.is_set():
                    await asyncio.sleep(0.05)
        asyncio.run(main())

    threading.Thread(target=servers, daemon=True).start()
    assert ready.wait(5)
    from mt import session, soniox
    soniox.STT_URL = f"ws://127.0.0.1:{ports['stt']}"
    soniox.TTS_URL = f"ws://127.0.0.1:{ports['tts']}"

    async def silence():  # 3 s of audio, fast: the mock answers after 0.5 s worth
        for _ in range(30):
            yield b"\0" * 3200
            await asyncio.sleep(0.02)

    def run(voice: bool):
        events, done = [], threading.Event()

        def on_event(d, k, p):
            events.append((d, k, p))
            if k == "stopped":
                done.set()
        s = session.Session("test-key", on_event)
        plan = session.Plan(src="vi", dst="en", capture="mic", device=None, voice_out="none",
                            live=soniox.Live(voice=voice), source=silence)
        s.start("speak", plan)
        assert done.wait(20), events
        s.shutdown()
        return events

    from mt import usage
    old_usage = os.environ["MT_USAGE_PATH"]
    log = Path(tempfile.mkdtemp()) / "usage.jsonl"
    os.environ["MT_USAGE_PATH"] = str(log)
    try:
        ev = run(voice=True)
    finally:
        os.environ["MT_USAGE_PATH"] = old_usage
    # counted for the direction: the audio sent (3 s), the final text tokens returned (the <end>
    # marker is not one) and the speech made (two sentences of 0.2 s)
    stt = [e for e in usage.load(log) if e["model"] == soniox.STT_MODEL]
    tts = [e for e in usage.load(log) if e["model"] == soniox.TTS_MODEL]
    assert len(stt) == 1 and len(tts) == 1, usage.load(log)
    assert stt[0]["feature"] == "meeting_speak" and stt[0]["provider"] == "soniox", stt
    assert stt[0]["audio_s"] == 3.0 and stt[0]["output"] == 7, stt
    assert tts[0]["feature"] == "meeting_speak" and tts[0]["audio_out_s"] == 0.4 and tts[0]["chars"] == 35, tts
    kinds = [k for _, k, _ in ev]
    assert "started" in kinds and kinds[-1] == "stopped", kinds
    assert "error" not in kinds, ev
    spoken = [p for _, k, p in ev if k == "speaking"]
    assert spoken == ["Hello everyone.", "Version 3.5 is ready"], spoken
    ev = run(voice=False)  # captions only: nothing sent to TTS
    assert not [1 for _, k, _ in ev if k == "speaking"], ev
    assert [p for _, k, p in ev if k == "dst"], ev

    # hold-to-translate: a Soniox connection per press, none while idle
    held, released_at = [False], []
    ptt_live = soniox.Live(voice=True)

    async def presses():  # 100 ms chunks, 4x faster than real time; two presses
        for i in range(80):  # the gap (0.5 s) is longer than the 0.3 s tail after a release
            now_held = 5 <= i < 45 or 60 <= i < 68
            if held[0] and not now_held:
                released_at.append(time.monotonic())
            held[0] = now_held
            if i == 60:  # into Japanese as the 2nd press begins (the 1st one's connection is closed by now)
                ptt_live.langs = ("vi", "ja")
            yield b"\0" * 3200
            await asyncio.sleep(0.025)
    events, done = [], threading.Event()

    def on_event(d, k, p):
        events.append((time.monotonic(), k, p))
        if k == "stopped":
            done.set()
    s = session.Session("test-key", on_event)
    s.start("speak", session.Plan(src="vi", dst="en", capture="mic", device=None, voice_out="none",
                                  live=ptt_live, source=presses, ptt=lambda: held[0]))
    assert done.wait(20), events
    s.shutdown()
    kinds = [k for _, k, _ in events]
    assert kinds.count("connect") == 2, kinds
    assert "error" not in kinds, [p for _, k, p in events if k == "error"]
    # the second press opens its connection in Japanese: the app is told (transcript label "JA", not "EN")
    assert [p for _, k, p in events if k == "target"] == [("vi", "ja")], events
    connects = [i for i, k in enumerate(kinds) if k == "connect"]
    assert connects[0] < kinds.index("target") and kinds.index("target") - connects[1] == 1, kinds
    assert "Hello everyone." in [p for _, k, p in events if k == "speaking"], events
    # real time: translated and spoken while the key is still held, not only after release
    first_spoken = min(t for t, k, _ in events if k == "speaking")
    assert first_spoken < released_at[0], (first_spoken - released_at[0])

    # "Giọng thật": no Soniox at all, the level meter still works
    mock_test.seen.clear()
    events, done = [], threading.Event()
    s = session.Session("test-key", on_event)
    s.start("speak", session.Plan(src="vi", dst="en", capture="mic", device=None, voice_out="CABLE Input",
                                  source=silence, own_voice=True))
    assert done.wait(20), events
    s.shutdown()
    kinds = [k for _, k, _ in events]
    assert "started" in kinds and "level" in kinds and "error" not in kinds, events
    assert "stt_cfg" not in mock_test.seen and not {"src", "dst", "connect"} & set(kinds), kinds
    # ... and it says what is missing when there is nowhere to send your voice
    events, done = [], threading.Event()
    s = session.Session("test-key", on_event)
    s.start("speak", session.Plan(src="vi", dst="en", capture="mic", device=None, voice_out="none",
                                  source=silence, own_voice=True))
    assert done.wait(20), events
    s.shutdown()
    assert any(k == "error" and "CABLE Input" in p for _, k, p in events), events

    # stop() cancels a running direction promptly
    async def endless():
        while True:
            yield b"\0" * 3200
            await asyncio.sleep(0.1)
    done = threading.Event()
    s = session.Session("test-key", lambda d, k, p: k == "stopped" and done.set())
    s.start("listen", session.Plan(src="en", dst="vi", capture="loopback", device=None,
                                   voice_out="none", source=endless))
    time.sleep(1.0)
    assert s.running("listen")
    s.stop("listen")
    assert done.wait(5)
    s.shutdown()
    stop.set()


def test_push_to_talk():
    from mt import session, soniox
    held = iter([False, True, True, False, False, False, False, False])
    state = {"h": False}

    async def src():
        for _ in range(8):
            state["h"] = next(held)
            yield b"\x01\x00" * 1600  # 100 ms of non-silent audio
            await asyncio.sleep(0.1)

    async def collect():
        return [c async for c in session.push_to_talk(src(), lambda: state["h"], tail_s=0.15)]
    out = asyncio.run(collect())
    audio = [c for c in out if c is not soniox.FINALIZE]
    silent = b"\0" * 3200
    assert audio[0] == silent                         # not held yet: silence
    assert audio[1] != silent and audio[2] != silent  # held: real audio
    assert audio[3] != silent                         # short tail after release
    assert all(c == silent for c in audio[5:])        # then silence
    assert out.count(soniox.FINALIZE) == 1            # one finalize per release


def test_transcript():
    from mt.transcript import Transcript
    t = Transcript(Path(tempfile.mkdtemp()))
    t.set_langs("listen", "en", "vi")
    t.set_langs("speak", "vi", "en")
    t.feed("listen", "src", "Good morning, everyone.")
    t.feed("listen", "dst", "Chào buổi sáng mọi người.")
    t.feed("speak", "src", "Tôi đồng ý")
    t.feed("speak", "dst", "I agree")
    t.close()
    text = t.text()
    assert "Người khác" in text and "EN: Good morning, everyone." in text, text
    assert "VI: Chào buổi sáng mọi người." in text and "EN: I agree" in text, text
    assert t.lines == 2
    # fast finalize can close a phrase mid-sentence: the sentence goes on, nothing is written yet
    t = Transcript(Path(tempfile.mkdtemp()))
    t.set_langs("listen", "en", "vi")
    t.feed("listen", "src", "you're directly listen")
    t.feed("listen", "dst", "Nếu bạn nhấp vào ổ,")
    t.feed("listen", "fin", "")
    assert t.lines == 0
    t.feed("listen", "src", "ing.")
    t.feed("listen", "dst", " bạn đang nghe trực tiếp.")
    t.feed("listen", "fin", "")  # ends like a sentence now: written at once
    assert t.lines == 1
    assert "EN: you're directly listening." in t.text() and "VI: Nếu bạn nhấp vào ổ, bạn đang nghe trực tiếp." in t.text()
    t.close()


def _blocks(text: str) -> list[list[str]]:
    """The transcript's entries: [header, line, line...] each."""
    out = []
    for part in text.split("\n\n")[2:]:
        lines = [l.rstrip() for l in part.strip().splitlines()]
        if lines:
            out.append(lines)
    return out


def test_transcript_pairs_by_segment():
    """Real cases from a meeting (2026-11-20) where an original and its translation ended up in
    different entries: a long translation cut at a comma while its original went on, and two
    segments joined without a space ("projects.Rent rolls.")."""
    from mt.transcript import Transcript
    t = Transcript(Path(tempfile.mkdtemp()))
    t.set_langs("listen", "auto", "vi")
    segs = [(" So if you guys can look and see", " Vậy nếu các bạn có thể xem và kiểm tra"),
            (" if, you know, and maybe all the vacancies", " xem liệu, các bạn biết đấy, và có thể tất cả các chỗ còn trống"),
            (" are in the beginning, like when", " nằm ở phần đầu, như khi"),
            (" on the rent roll, say, say", " trong rent roll, giả sử, giả sử"),
            (" it's 100 units and the first 30 are vacant,", " có 100 căn và 30 căn đầu tiên còn trống,"),
            (" I wonder if that's a problem", " tôi tự hỏi liệu đó có phải là vấn đề"),
            (" for the program.", " đối với chương trình không."),
            (" Now, I just uploaded the projects.", " Giờ thì, tôi vừa tải các dự án lên."),
            ("Rent rolls.", " Rent rolls."),
            (" All your financials.", " Tất cả thông tin tài chính của bạn.")]
    for i, (src, dst) in enumerate(segs):
        for w in re.findall(r"\s*\S+", src):  # streamed a word at a time
            t.feed("listen", "src", w)
        t.feed("listen", "dst", dst)
    t.feed("listen", "endpoint", "")
    blocks = _blocks(t.text())
    for b in blocks:
        assert len(b) == 3 and b[1].startswith("Gốc: ") and b[2].startswith("VI: "), b  # always a pair
    assert blocks[0][1] == "Gốc: So if you guys can look and see if, you know, and maybe all the vacancies are in " \
                           "the beginning, like when on the rent roll, say it's 100 units and the first 30 " \
                           "are vacant, I wonder if that's a problem for the program.", blocks[0]
    assert blocks[0][2].endswith("đối với chương trình không.") and blocks[0][2].startswith("VI: Vậy nếu"), blocks[0]
    assert [b[1] for b in blocks[1:]] == ["Gốc: Now, I just uploaded the projects.", "Gốc: Rent rolls.",
                                          "Gốc: All your financials."], blocks
    assert t.lines == 4


def test_echo_guard_reply_repeats_question():
    """Review finding: a reply that repeats the question's words is yours, not an echo. An echo is
    heard while the meeting is speaking; a reply comes once the meeting went quiet."""
    from mt.echoguard import EchoGuard
    g = EchoGuard()
    t0 = 500.0
    for i, piece in enumerate((" Is the Q3", " budget report", " ready for", " review?")):
        g.activity(now=t0 + i * 0.3)
        g.heard(piece, now=t0 + i * 0.3 + 0.1)
    g.boundary()
    reply = "Yes, the Q3 budget report is ready for review."
    # 2 s after the question, the meeting quiet: you said it
    assert not g.is_echo(reply, now=t0 + 4.0, since=t0 + 3.0)
    assert not g.is_echo(reply, now=t0 + 4.0, since=t0 + 3.0, whole=True)
    # the same words while the meeting was still speaking: the mic heard the speakers
    assert g.is_echo("Is the Q3 budget report ready for review?", now=t0 + 1.2, since=t0 + 0.4)
    # someone talks over your reply (activity), but your words do not match theirs: yours
    g.activity(now=t0 + 3.5)
    g.heard(" Sorry, go ahead.", now=t0 + 3.6)
    assert not g.is_echo("I will send it to Victor tonight.", now=t0 + 4.0, since=t0 + 3.0)


def _say_timed(g, text, start, end):
    """Feed the listen side `text` said evenly from start to end (audio times), a word per token."""
    toks = re.findall(r"\s*\S+", text)
    step = (end - start) / len(toks)
    for i, tok in enumerate(toks):
        a, b = start + i * step, start + (i + 1) * step
        g.heard(tok, now=end + 1.0, start=a, end=b)  # results arrive ~1 s after the speech
        g.heard_speech(a, b, now=end + 1.0)
    g.boundary()


def test_echo_guard_audio_times():
    """Review finding: with audio times, a quick reply (0.15 s after the question) that repeats it is
    yours; the same words said while the meeting speaks are the echo. Recognition delays do not count."""
    from mt.echoguard import EchoGuard
    g = EchoGuard()
    t0 = 1000.0
    _say_timed(g, "Is the Q3 budget report ready for review?", t0, t0 + 2.0)
    reply = "Yes, the Q3 budget report is ready for review."
    # judged as the app does: its first words arrived ~1 s after they were said, the entry ends later
    assert not g.is_echo(reply, now=t0 + 5.5, since=t0 + 3.15, span=(t0 + 2.15, t0 + 4.0))
    assert not g.is_echo(reply, now=t0 + 5.5, since=t0 + 3.15, span=(t0 + 2.15, t0 + 4.0), whole=True)
    # the mic heard the speakers: the same speech, ~0.1 s later, recognized a little differently
    assert g.is_echo("Is the Q3 budget report ready for a review?", now=t0 + 9.0, span=(t0 + 0.1, t0 + 2.1))
    # a short answer: "Yeah." over theirs is an echo, right after theirs is yours
    _say_timed(g, "Yeah.", t0 + 6.0, t0 + 6.3)
    assert g.is_echo("Yeah.", span=(t0 + 6.05, t0 + 6.35), now=t0 + 8.0)
    assert not g.is_echo("Yeah.", span=(t0 + 6.7, t0 + 7.0), now=t0 + 8.0)
    # your words while someone talks over you, but not theirs: yours
    _say_timed(g, "Sorry, go ahead.", t0 + 10.0, t0 + 11.0)
    assert not g.is_echo("I will send it to Victor tonight.", span=(t0 + 10.0, t0 + 11.5), now=t0 + 12.0)


def test_echo_gate_and_transcript_audio_times():
    """Captions and transcript judge with the speak direction's `span` events, as the voice does."""
    from functools import partial

    from mt.captions import Captions
    from mt.echoguard import EchoGate, EchoGuard
    from mt.transcript import Transcript
    import mt.transcript as tr
    t0 = time.monotonic()
    g = EchoGuard()
    _say_timed(g, "Is the Q3 budget report ready for review?", t0 - 6.0, t0 - 4.0)
    gate = EchoGate(g, hold_s=0.0)
    t = Transcript(Path(tempfile.mkdtemp()), echo=partial(g.is_echo, whole=True))
    t.set_langs("speak", "vi", "en")
    shown = Captions()
    events = [("span", (t0 - 5.9, t0 - 3.9)), ("same", "Is the Q3 budget report ready for a review?"), ("endpoint", ""),
              ("span", (t0 - 3.85, t0 - 2.0)), ("same", "Yes, the Q3 budget report is ready for review."), ("endpoint", "")]
    old = tr.ECHO_WAIT_S
    tr.ECHO_WAIT_S = 0.0  # your entries are due at once
    try:
        for k, p in events:
            t.feed("speak", k, p)
            for k2, p2 in gate.feed(k, p) + gate.poll():
                shown.feed(k2, p2)
        assert t.lines == 0  # the last entry waits for its check
        t.tick()  # written on the app's tick, no further event needed
    finally:
        tr.ECHO_WAIT_S = old
    assert [l.dst for l in shown.lines(5, partials=False)] == ["Yes, the Q3 budget report is ready for review."]
    assert t.lines == 1 and t.echo_dropped == 1 and "ready for review." in t.text(), t.text()
    t.close()


def test_soniox_reports_audio_times():
    """Tokens' start_ms/end_ms become times on the time.monotonic() clock (the stream's first audio
    = its start), and the voice's echo check gets the span of what it judges."""
    import mock_test
    from websockets.asyncio.server import serve
    from mt import soniox

    tok = lambda t, st, a, b: {"text": t, "is_final": True, "translation_status": st, "start_ms": a, "end_ms": b}

    async def stt(ws):
        json.loads(await ws.recv())
        async for msg in ws:
            if msg == "":
                break
            if not sent:
                sent.append(1)
                await ws.send(json.dumps({"tokens": [tok("Yes,", "none", 1000, 1300), tok(" it is", "none", 1300, 1800),
                                                     tok(" ready.", "none", 1800, 2200),
                                                     {"text": "<end>", "is_final": True}]}))
        await ws.send(json.dumps({"tokens": [], "finished": True}))

    async def audio_in():
        for _ in range(40):
            yield b"\0" * 3200
            await asyncio.sleep(0.02)

    calls, reported = [], []

    def echo(text, span=None):
        calls.append((text, span))
        return False

    async def run():
        async with serve(stt, "127.0.0.1", 0) as s1, serve(mock_test.soniox_tts, "127.0.0.1", 0) as s2:
            soniox.STT_URL = f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"
            soniox.TTS_URL = f"ws://127.0.0.1:{s2.sockets[0].getsockname()[1]}"
            t_before = time.monotonic()
            await soniox.speak(audio_in(), lambda k, p: None, api_key="test-key", src="vi", dst="en",
                               live=soniox.Live(voice=True, speak_same=True), echo=echo,
                               on_tokens=lambda f, h: reported.append((f, h)))
            return t_before

    sent = []
    t_before = asyncio.run(run())
    finals, heard = reported[0]
    assert [x[0] for x in finals] == ["Yes,", " it is", " ready."] and len(heard) == 3
    t0 = finals[0][1] - 1.0  # 1000 ms into the stream
    assert abs(t0 - t_before) < 0.5, (t0, t_before)  # the stream started when its first audio was sent
    assert abs(finals[-1][2] - (t0 + 2.2)) < 1e-6
    text, span = calls[-1]
    assert text.strip() == "Yes, it is ready." and span == (finals[0][1], finals[-1][2]), calls


def test_soniox_reports_times_per_utterance():
    """One message holding "Okay." <end> "Next": each utterance is timed alone, right before its
    events (so the echo gate never times "Next" as part of "Okay.")."""
    import mock_test
    from websockets.asyncio.server import serve
    from mt import soniox

    tok = lambda t, a, b: {"text": t, "is_final": True, "translation_status": "none", "start_ms": a, "end_ms": b}
    assert soniox._split_at_end([]) == {}
    parts = soniox._split_at_end([tok("a", 0, 1), {"text": "<end>"}, tok("b", 1, 2)])
    assert sorted(parts) == [0, 2] and len(parts[0]) == 2 and len(parts[2]) == 1

    async def stt(ws):
        json.loads(await ws.recv())
        async for msg in ws:
            if msg == "":
                break
            if not sent:
                sent.append(1)
                await ws.send(json.dumps({"tokens": [tok("Okay.", 1000, 1400), {"text": "<end>", "is_final": True},
                                                     tok(" Next", 2000, 2300)]}))
        await ws.send(json.dumps({"tokens": [], "finished": True}))

    async def audio_in():
        for _ in range(40):
            yield b"\0" * 3200
            await asyncio.sleep(0.02)

    log = []

    async def run():
        async with serve(stt, "127.0.0.1", 0) as s1, serve(mock_test.soniox_tts, "127.0.0.1", 0) as s2:
            soniox.STT_URL = f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"
            soniox.TTS_URL = f"ws://127.0.0.1:{s2.sockets[0].getsockname()[1]}"
            await soniox.speak(audio_in(), lambda k, p: log.append((k, p)) if k in ("same", "endpoint") else None,
                               api_key="test-key", src="vi", dst="en",
                               live=soniox.Live(voice=False, speak_same=True), echo=lambda *_a, **_k: False,
                               on_tokens=lambda f, h: log.append(("times", [x[0] for x in f])))

    sent = []
    asyncio.run(run())
    assert log[:5] == [("times", ["Okay."]), ("same", "Okay."), ("endpoint", ""),
                       ("times", [" Next"]), ("same", " Next")], log


def test_transcript_keeps_order_behind_held_entry():
    """Review finding: your entry waits 2 s for the echo check; a quick answer must not jump ahead."""
    from mt.echoguard import EchoGuard
    from mt.transcript import Transcript
    g = EchoGuard()
    t = Transcript(Path(tempfile.mkdtemp()), echo=lambda s, **kw: g.is_echo(s, whole=True, **kw))
    t.set_langs("listen", "auto", "vi")
    t.set_langs("speak", "vi", "en")
    t.feed("speak", "src", "Báo cáo đã sẵn sàng chưa?")
    t.feed("speak", "dst", "Is the report ready?")
    t.feed("speak", "endpoint", "")  # held for the echo check
    t.feed("listen", "src", "Yes, it is ready.")
    t.feed("listen", "dst", "Có, nó đã sẵn sàng.")
    t.feed("listen", "endpoint", "")  # an answer right away: waits behind the question
    assert t.lines == 0
    t.close()
    who = [b[0].split(" · ")[1] for b in _blocks(t.text())]
    assert who == ["Tôi**", "Người khác**"], t.text()


def test_echo_gate_captions():
    """Your captions: an utterance is held a moment, then shown, or dropped when it is the meeting
    heard through the mic. Nothing is held while the listen direction hears nothing."""
    from mt.captions import Captions
    from mt.echoguard import EchoGate, EchoGuard
    clock = {"t": 100.0}
    g = EchoGuard()
    gate = EchoGate(g, hold_s=1.0, clock=lambda: clock["t"])
    shown = Captions()

    def feed(kind, text=""):
        for k, p in gate.feed(kind, text):
            shown.feed(k, p)

    def at(t):
        clock["t"] = t
        for k, p in gate.poll():
            shown.feed(k, p)

    def said():
        return [(l.src, l.dst) for l in shown.lines(10, partials=False)]

    # nobody in the meeting spoke lately: your words go straight through
    feed("src", "Tôi đồng ý.")
    feed("dst", "I agree.")
    feed("endpoint")
    assert said() == [("Tôi đồng ý.", "I agree.")], said()
    # the meeting speaks, the mic hears it a moment later
    g.heard(" So I'm going to run all three today.", now=100.2)
    at(100.3)
    feed("same", "So I'm going to run all 3 today.")
    assert said() == [("Tôi đồng ý.", "I agree.")]  # held
    at(101.4)
    feed("endpoint")
    assert said() == [("Tôi đồng ý.", "I agree.")] and gate.dropped == 1  # dropped
    # your own words while the meeting was talking: held, then shown
    at(102.0)
    feed("src", "Tôi cần 30 phút để sửa lỗi.")
    feed("dst", "I need 30 minutes to fix the bug.")
    at(102.5)
    assert len(said()) == 1
    at(103.1)
    feed("endpoint")
    assert said()[-1] == ("Tôi cần 30 phút để sửa lỗi.", "I need 30 minutes to fix the bug."), said()
    # you start right after the echo, in the same utterance: shown from a word on (once a few
    # new words show it is not the meeting), never from the middle of a word
    g.heard(" Let me know when I can run the tests.", now=104.0)
    at(104.1)
    feed("same", "Let me know when I can run the test.")
    at(105.2)
    for w in (" Sure,", " I", " will", " send", " you", " an", " email", " after", " the", " deploy", " to", " QA."):
        feed("same", w)
    feed("endpoint")
    # the echo is gone; your words show once 5 of them did not match ("Sure, I will send you")
    assert said()[-1] == ("", "an email after the deploy to QA."), said()
    assert gate.dropped == 2


def test_echo_gate_separate_endpoints_during_hold():
    from mt.echoguard import EchoGate

    class Guard:
        def __init__(self): self.judged = []
        def recently_heard(self, _now): return True
        def is_echo(self, text, _now, **_kwargs):
            self.judged.append(text)
            return text.startswith("echo")

    t = [100.0]
    guard = Guard()
    gate = EchoGate(guard, hold_s=1.0, clock=lambda: t[0])
    assert gate.feed("src", "echo from speaker") == []
    t[0] = 100.2
    assert gate.feed("endpoint", "") == []  # still within hold_s: no verdict yet
    t[0] = 100.4
    assert gate.feed("src", "real reply") == []
    t[0] = 100.6
    assert gate.feed("endpoint", "") == []
    assert guard.judged == []
    t[0] = 101.0  # the first utterance is decided alone; the reply waits its own hold_s
    assert gate.poll() == [("endpoint", "")]
    assert guard.judged == ["echo from speaker"]
    t[0] = 101.4
    assert gate.poll() == [("src", "real reply"), ("endpoint", "")]
    assert guard.judged == ["echo from speaker", "real reply"]
    assert gate.dropped == 1 and gate.mode == "new"


def test_echo_gate_waits_hold_after_early_endpoint():
    """A short echo ends quickly: its verdict still waits the full hold_s for the listen side."""
    from mt.echoguard import EchoGate

    t = [100.0]

    class LateGuard:  # the listen side recognises the meeting's "Okay, thanks" only at 100.7
        def recently_heard(self, _now): return True
        def is_echo(self, text, _now, **_kwargs): return t[0] >= 100.7 and "Okay" in text

    gate = EchoGate(LateGuard(), hold_s=1.0, clock=lambda: t[0])
    assert gate.feed("src", "Okay, thanks") == []
    t[0] = 100.3
    assert gate.feed("endpoint", "") == []
    t[0] = 101.0
    assert gate.poll() == [("endpoint", "")]
    assert gate.dropped == 1


def test_echo_gate_after_endpoint_is_its_own_utterance():
    """What follows an endpoint during a hold: its spans time it alone, it may need no hold at all,
    and flush() decides everything still held (a reconnect) without losing it."""
    from mt.echoguard import EchoGate

    t, heard = [100.0], [True]

    class Guard:
        def __init__(self): self.judged = []
        def recently_heard(self, _now): return heard[0]
        def is_echo(self, text, _now, span=None, **_kwargs):
            self.judged.append((text, span))
            return text.startswith("echo")

    guard = Guard()
    gate = EchoGate(guard, hold_s=1.0, clock=lambda: t[0])
    gate.feed("span", (99.0, 99.5))
    gate.feed("src", "echo one")
    t[0] = 100.2
    gate.feed("endpoint", "")
    gate.feed("span", (99.8, 100.1))  # the next utterance's times: not the first one's
    gate.feed("src_partial", "real")
    gate.feed("src", "real two")
    gate.feed("endpoint", "")
    t[0] = 101.0
    out = gate.poll()
    assert guard.judged[0] == ("echo one", (99.0, 99.5)), guard.judged
    # partials never wait (as without a hold); the second one's text waits its own hold (from 100.2)
    assert out == [("endpoint", ""), ("src_partial", "real")], out
    t[0] = 101.2
    assert gate.poll() == [("src", "real two"), ("endpoint", "")]
    assert guard.judged[1] == ("real two", (99.8, 100.1)) and gate.mode == "new"

    # the next utterance comes when the meeting has been quiet: no hold, it shows at the decision
    t[0], heard[0] = 200.0, True
    gate.feed("src", "echo three")
    gate.feed("endpoint", "")
    heard[0] = False
    gate.feed("src", "mine")
    gate.feed("endpoint", "")
    t[0] = 201.0
    assert gate.poll() == [("endpoint", ""), ("src", "mine"), ("endpoint", "")]

    # a reconnect: what is held is decided at once, in order, nothing lost
    t[0], heard[0] = 300.0, True
    gate.feed("src", "first")
    gate.feed("endpoint", "")
    gate.feed("src", "echo second")
    gate.feed("endpoint", "")
    gate.feed("src", "third")
    assert gate.flush() == [("src", "first"), ("endpoint", ""), ("endpoint", ""), ("src", "third")]
    assert gate.mode == "pass"


def test_fillers():
    """Real lines from a meeting (2026-11-20): the stammer goes, the words and answers stay."""
    from mt.fillers import clean
    cases = {
        "So I'm, I'm going to I'm going to run all three today all the way through.":
            "So I'm going to run all three today all the way through.",
        "Tung can use these files and, and, and verify the results.": "Tung can use these files and verify the results.",
        "When, when we upload a rent roll in document library.": "When we upload a rent roll in document library.",
        "And, and guys, we're, we're, we're putting this in front of other people.":
            "And guys, we're putting this in front of other people.",
        "Um, but, but, you know, that's what I think happened.": "But, you know, that's what I think happened.",
        "I need to fix that, uh.": "I need to fix that.",
        '"Um, hello," he said.': '"Hello," he said.',
        "Vậy tôi, tôi sẽ tôi sẽ chạy cả ba tệp hôm nay.": "Vậy tôi sẽ chạy cả ba tệp hôm nay.",
        "Gửi email cho tôi khi, khi, khi tôi có thể đi.": "Gửi email cho tôi khi tôi có thể đi.",
        "Rồi, ờ, và các bạn có các tệp chính xác.": "Rồi, và các bạn có các tệp chính xác.",
        "Mm-hmm.": "", "Ừm.": "", "Uh.": "",
        # kept: answers, meant doubles (no comma), numbers
        "Yeah.": "Yeah.", "Ừ.": "Ừ.", "Okay.": "Okay.", "Đi từ từ thôi.": "Đi từ từ thôi.",
        "It is very very good.": "It is very very good.", "Room 1, 1 more.": "Room 1, 1 more.",
        "Version 3.5 is ready.": "Version 3.5 is ready.",
        # "kiểu như," as a filler ("like,", a real meeting 2026-12-01); "kiểu như Python" (such as) stays
        "Kiểu như, những thứ nhỏ đơn giản thôi,": "Những thứ nhỏ đơn giản thôi,",
        "phù hợp với, kiểu như, mức độ nỗ lực,": "phù hợp với mức độ nỗ lực,",
        "nhưng rồi sẽ có, kiểu như,": "nhưng rồi sẽ có,",
        "Xong rồi. Kiểu như, tuần sau.": "Xong rồi. Tuần sau.",
        "Các ngôn ngữ kiểu như Python, Go.": "Các ngôn ngữ kiểu như Python, Go.",
        "Vậy à?": "Vậy à?",
    }
    for raw, want in cases.items():
        assert clean(raw) == want, (raw, clean(raw), want)


def test_live_caption_fillers():
    """Captions: the fillers go as soon as they are shown; a stammer stays (it needs what follows),
    and a lone answer stays too. The voice leaves out a sentence that is only an answer."""
    from mt.fillers import backchannel, live
    assert live("Và, ừm, và các ticket liên quan, ừm.") == "Và, và các ticket liên quan."
    assert live("Ừm, ừm, một trong những câu hỏi") == "Một trong những câu hỏi"
    assert live("nhưng rồi sẽ có, kiểu như,") == "nhưng rồi sẽ có,"
    assert live("Ừm.") == "" and live("Ừ.") == "Ừ." and live(" ") == " "
    assert all(backchannel(s) for s in ("Ừ.", "Vâng.", "À.", "Ờ.", "Ừ ừ.", "vâng vâng"))
    assert not any(backchannel(s) for s in ("Ừ, được.", "Được rồi.", "Vâng, đúng vậy.", "Yeah.", ""))


def test_cut_off_repeats_read_once():
    """Speakers talking over each other: a cut-off fragment said again within seconds is read once
    ("Let me—" x4); whole sentences are always read, and a fragment much later is read again."""
    from mt.fillers import Repeats
    r = Repeats()
    got = [r.again(t, at) for t, at in [("Để tôi—", 42.18), ("Để tôi—", 42.55), ("Để tôi—", 43.44), ("Được.", 43.5),
                                        ("Được.", 44.0), ("Tôi muốn nghe ý kiến của—", 45.8),
                                        ("Tôi muốn nghe ý kiến của—", 47.1), ("Để tôi—", 60.0)]]
    assert got == [False, True, True, False, False, False, True, False]
    assert not Repeats().again("Một câu rất dài bị ngắt giữa chừng nhưng quá dài để coi là cùng một câu—", 1.0)


def test_transcript_fillers():
    from mt.transcript import Transcript
    t = Transcript(Path(tempfile.mkdtemp()))
    t.set_langs("listen", "auto", "vi")
    t.feed("listen", "src", "Mm-hmm.")
    t.feed("listen", "dst", "Ừm.")
    t.feed("listen", "endpoint", "")  # nothing but a filler: no entry
    t.feed("listen", "src", "Send me an email when, when, when I can go.")
    t.feed("listen", "dst", "Gửi email cho tôi khi, khi, khi tôi có thể bắt đầu.")
    t.feed("listen", "endpoint", "")
    t.close()
    assert _blocks(t.text()) == [[_blocks(t.text())[0][0], "Gốc: Send me an email when I can go.",
                                  "VI: Gửi email cho tôi khi tôi có thể bắt đầu."]], t.text()
    assert t.lines == 1


def test_transcript_speakers_and_echo():
    from functools import partial

    from mt.echoguard import EchoGuard
    from mt.transcript import Transcript
    g = EchoGuard()
    t = Transcript(Path(tempfile.mkdtemp()), echo=partial(g.is_echo, whole=True))
    t.set_langs("listen", "auto", "vi")
    t.set_langs("speak", "vi", "en")
    t.feed("listen", "speaker", "1")
    t.feed("listen", "src", "I'm going to run all three today.")
    g.heard(" I'm going to run all three today.")
    t.feed("listen", "dst", "Tôi sẽ chạy cả ba hôm nay.")
    t.feed("listen", "speaker", "2")  # a new speaker mid-sentence: their own entry
    t.feed("listen", "src", "Send me an email when")
    g.heard(" Send me an email when")
    t.feed("listen", "dst", "Gửi email cho tôi khi")
    t.feed("listen", "speaker", "1")
    t.feed("listen", "src", "Okay.")
    t.feed("listen", "dst", "Được.")
    t.feed("listen", "endpoint", "")
    # the mic heard the meeting: not written as yours
    t.feed("speak", "same", "So I'm going to run all 3 today.")
    t.feed("speak", "endpoint", "")
    t.feed("speak", "src", "Tôi cần 30 phút để sửa lỗi.")
    t.feed("speak", "dst", "I need 30 minutes to fix the bug.")
    t.feed("speak", "endpoint", "")
    t.close()
    blocks = _blocks(t.text())
    assert [b[0].split(" · ")[1] for b in blocks] == ["Người 1**", "Người 2**", "Người 1**", "Tôi**"], blocks
    assert blocks[1][1] == "Gốc: Send me an email when", blocks[1]
    assert blocks[3][2] == "EN: I need 30 minutes to fix the bug.", blocks[3]
    assert t.echo_dropped == 1 and t.lines == 4
    t.set_langs("listen", "auto", "vi")  # restarted: a new connection numbers speakers again
    t.feed("listen", "src", "Hi.")
    t.feed("listen", "dst", "Chào.")
    t.feed("listen", "endpoint", "")
    assert _blocks(t.text())[-1][0].endswith("Người khác**")


def test_transcript_listeners():
    """The live transcript window gets every entry written, as data, in the file's order; what the
    echo check drops never reaches it; notes come as notes. Without a folder nothing goes to disk."""
    from functools import partial

    from mt.echoguard import EchoGuard
    from mt.transcript import Transcript
    for folder in (Path(tempfile.mkdtemp()), None):
        g = EchoGuard()
        t = Transcript(folder, echo=partial(g.is_echo, whole=True))
        got = []
        t.listeners.append(lambda e: None if "live" in e else got.append(e))  # lines in progress: next test
        t.set_langs("listen", "auto", "vi")
        t.set_langs("speak", "vi", "en")
        t.feed("listen", "speaker", "1")
        t.feed("listen", "src", "I'm going to run all three today.")
        g.heard(" I'm going to run all three today.")
        t.feed("listen", "dst", "Tôi sẽ chạy cả ba hôm nay.")
        t.feed("listen", "endpoint", "")
        t.feed("speak", "same", "So I'm going to run all 3 today.")  # the mic heard the meeting
        t.feed("speak", "endpoint", "")
        t.feed("speak", "src", "Tôi cần 30 phút.")
        t.feed("speak", "dst", "I need 30 minutes.")
        t.feed("speak", "endpoint", "")
        t.feed("listen", "src", "Okay.")  # after one of yours: waits behind it
        t.feed("listen", "dst", "Được.")
        t.feed("listen", "endpoint", "")
        assert [e["direction"] for e in got] == ["listen"], got  # yours is still being checked
        t.note("Tạm dừng 10:00–10:05")
        assert [e.get("direction") or "note" for e in got] == ["listen", "speak", "listen", "note"], got
        a, b, c, n = got
        assert (a["who"], a["speaker"], a["src"], a["dst"], a["src_lang"], a["dst_lang"]) == (
            "Người 1", "1", "I'm going to run all three today.", "Tôi sẽ chạy cả ba hôm nay.", "auto", "vi"), a
        assert (b["who"], b["src"], b["dst"], b["src_lang"], b["dst_lang"]) == (
            "Tôi", "Tôi cần 30 phút.", "I need 30 minutes.", "vi", "en"), b
        assert len({a["id"], b["id"], c["id"]}) == 3 and "lines" not in a and isinstance(a["time"], float)
        assert n["note"] == "Tạm dừng 10:00–10:05"
        assert t.echo_dropped == 1 and t.lines == 3
        if folder is None:
            assert t.path is None and t.text() == ""
        else:
            assert len(_blocks(t.text())) == 4  # the file is as before: 3 entries and the note
    t = Transcript(None)
    t.listeners.append(lambda e: 1 / 0)  # a broken window does not stop the transcript
    t.set_langs("listen", "en", "vi")
    t.feed("listen", "src", "Hi.")
    t.feed("listen", "dst", "Chào.")
    t.feed("listen", "endpoint", "")
    assert t.lines == 1


def test_transcript_window():
    """The live transcript window: an entry per transcript line with a button per speak language; the
    buttons answer only while the speak direction runs; a replay's progress shows under its line;
    Ctrl + wheel changes how solid it is (0.3-1.0); entries come in while it is hidden; old ones go."""
    from mt import transcriptwin
    from mt.transcriptwin import TranscriptWindow
    import tkinter as tk
    root = tk.Tk()
    root.withdraw()
    try:
        asked, solid = [], []
        w = TranscriptWindow(root, lambda e, lang: asked.append((e["id"], lang)), opacity=0.9,
                             langs=["en", "", "ko"], on_opacity=solid.append)
        e1 = {"id": 1, "direction": "listen", "who": "Người 1", "time": time.time(), "src": "Hello all.",
              "dst": "Chào mọi người.", "src_lang": "auto", "dst_lang": "vi"}
        w.add(e1)  # hidden: kept for later
        w.show()
        root.update()
        assert w.is_shown
        body = w.text.get("1.0", "end")
        assert "Người 1" in body and "Hello all." in body and "Chào mọi người." in body
        rec = w.by_id[1]
        assert list(rec["buttons"]) == ["en", "ko"]  # the empty slot has none
        w.add({"note": "Tạm dừng", "time": time.time()})
        w.add({**e1, "id": 2, "direction": "speak", "who": "Tôi", "src": "Tôi đồng ý.", "dst": "I agree."})
        root.update()
        w._click(rec, "en")
        assert asked == []  # speak not running: nothing asked
        assert "Bật đường Nói" in w.hint.cget("text")
        w.set_enabled(True)
        w._click(rec, "en")
        assert asked == [(1, "en")]
        w.set_status(1, "en", "busy")
        w._click(rec, "en")  # on its way already: not asked twice
        assert asked == [(1, "en")]
        w.set_status(1, "en", "done", "Hello all.")
        w.set_status(1, "ko", "error", "Chiều Nói đã dừng")
        root.update()
        body = w.text.get("1.0", "end")
        assert "→ EN (đã đọc): Hello all." in body and "→ KO (lỗi): Chiều Nói đã dừng" in body
        assert body.index("→ EN") < body.index("Tôi đồng ý.")  # under its own line, not at the end
        w.set_status(1, "en", "done", "Hello again.")  # read again: the line is replaced, not added
        body = w.text.get("1.0", "end")
        assert body.count("→ EN") == 1 and "Hello again." in body
        w.set_langs(["ja"])
        assert list(w.by_id[2]["buttons"]) == ["ja"]
        # Ctrl + wheel: more or less solid, never past the limits
        for _ in range(5):
            w._wheel_opacity(type("E", (), {"delta": 120})())
        assert w.opacity == 1.0 and solid[-1] == 1.0
        assert float(w.win.attributes("-alpha")) > 0.99
        for _ in range(30):
            w._wheel_opacity(type("E", (), {"delta": -120})())
        assert w.opacity == transcriptwin.OPACITY_MIN
        assert transcriptwin.clamp_opacity(0.1) == 0.3 and transcriptwin.clamp_opacity(2) == 1.0
        w.hide()
        root.update()
        assert not w.is_shown
        w.add({**e1, "id": 3, "src": "While hidden."})  # still taken in
        w.show()
        root.update()
        assert "While hidden." in w.text.get("1.0", "end")
        old = transcriptwin.MAX_ENTRIES
        transcriptwin.MAX_ENTRIES = 3
        try:
            for i in range(4, 8):
                w.add({**e1, "id": i, "src": f"Line {i}."})
            root.update()
            body = w.text.get("1.0", "end")
            assert len(w.records) == 3 and "Hello all." not in body and "Line 7." in body and "Line 5." in body
            assert 1 not in w.by_id
        finally:
            transcriptwin.MAX_ENTRIES = old
        w.destroy()
    finally:
        root.destroy()


def test_transcript_window_live():
    """The line in progress: last in the window, replaced as it grows, gone once empty; entries written
    meanwhile go above it; dropping old entries never touches it. Hovering a line asks to translate
    ahead (only while the buttons are on)."""
    from mt import transcriptwin
    from mt.transcriptwin import TranscriptWindow
    import tkinter as tk
    root = tk.Tk()
    root.withdraw()
    try:
        hovered = []
        w = TranscriptWindow(root, lambda e, lang: None, langs=["en"],
                             on_hover=lambda e, lang: hovered.append((e["id"], lang)))
        w.show()
        e1 = {"id": 1, "direction": "listen", "who": "Người 1", "time": time.time(), "src": "First.",
              "dst": "Một.", "src_lang": "auto", "dst_lang": "vi"}
        w.add(e1)
        w.add({"live": "listen", "who": "Người 2", "src": "Good mor", "dst": "", "time": time.time()})
        root.update()
        body = w.text.get("1.0", "end")
        assert body.rstrip().endswith("Good mor") and "đang nói…" in body
        w.add({"live": "listen", "who": "Người 2", "src": "Good morning, every", "dst": "Chào buổi",
               "time": time.time()})
        body = w.text.get("1.0", "end")
        assert body.count("đang nói…") == 1 and "Good mor\n" not in body and body.rstrip().endswith("Chào buổi")
        w.add({**e1, "id": 2, "src": "Second.", "dst": "Hai."})  # written meanwhile: above the live line
        body = w.text.get("1.0", "end")
        assert body.index("Second.") < body.index("đang nói…") < body.index("Good morning, every")
        w.set_status(2, "en", "done", "Two.")  # a replay's line still under its own entry
        body = w.text.get("1.0", "end")
        assert body.index("→ EN") < body.index("đang nói…")
        old = transcriptwin.MAX_ENTRIES
        transcriptwin.MAX_ENTRIES = 1
        try:
            w.add({**e1, "id": 3, "src": "Third.", "dst": "Ba."})
        finally:
            transcriptwin.MAX_ENTRIES = old
        body = w.text.get("1.0", "end")
        assert "First." not in body and "Second." not in body and "Third." in body and "Good morning, every" in body
        w.add({"live": "listen", "who": "Người 2", "src": "", "dst": ""})  # written: nothing in progress
        body = w.text.get("1.0", "end")
        assert "đang nói…" not in body and "Good morning" not in body and "Third." in body
        w.add({"live": "listen", "who": "Người 1", "src": "Next", "dst": "", "time": time.time()})
        w.hide()
        w.destroy()
        w.show()  # built again: the entries and the line in progress are back
        body = w.text.get("1.0", "end")
        assert "Third." in body and body.rstrip().endswith("Next")
        def rest(ms):
            t0 = time.monotonic()
            while time.monotonic() - t0 < ms / 1000:
                root.update()
                time.sleep(0.01)
        w._hovered(w.by_id[3], "en")
        rest(300)
        assert hovered == []  # buttons off (speak not running): nothing translated ahead
        w.set_enabled(True)
        w.add({**e1, "id": 4, "src": "Fourth.", "dst": "Bốn."})
        w._hovered(w.by_id[3], "en")
        rest(50)
        w._unhovered()  # only passed over the button: nothing
        rest(300)
        assert hovered == []
        w._hovered(w.by_id[4], "en")  # resting on line 4's EN button: that line, that language
        rest(300)
        assert hovered == [(4, "en")]
        assert not w.text.tag_bind("e4", "<Enter>", None)  # the line's text itself asks for nothing
        w.destroy()
    finally:
        root.destroy()


def test_transcript_settings():
    from mt import settings
    tmp = Path(tempfile.mkdtemp()) / "s.json"
    s = settings.Settings()
    assert (s.transcript_hotkey, s.transcript_opacity, s.transcript_geometry) == ("Ctrl+Alt+L", 0.9, "")
    s.transcript_opacity, s.transcript_geometry, s.transcript_hotkey = 0.55, "500x600+10+20", "F9"
    settings.save(s, tmp)
    t = settings.load(tmp)
    assert (t.transcript_hotkey, t.transcript_opacity, t.transcript_geometry) == ("F9", 0.55, "500x600+10+20")
    tmp.write_text(json.dumps({"transcript_opacity": 3}), encoding="utf-8")
    assert settings.load(tmp).transcript_opacity == 1.0
    tmp.write_text(json.dumps({"transcript_opacity": 0}), encoding="utf-8")
    assert settings.load(tmp).transcript_opacity == 0.3
    tmp.write_text(json.dumps({"run_hotkey": "F8"}), encoding="utf-8")  # settings from before: defaults
    assert settings.load(tmp).transcript_hotkey == "Ctrl+Alt+L"
    assert "transcript_opacity" in settings.APP_WIDE and "transcript_opacity" not in settings.snapshot(s)


def test_notes_window():
    """The notes window: shows what was saved, saves what is typed a moment after the last key and when
    hidden; Ctrl + wheel changes how solid it is (0.3-1.0), Ctrl + Shift + wheel the text size (9-28);
    closing only hides it, where it was is reported."""
    from mt import noteswin
    from mt.noteswin import NotesWindow
    import tkinter as tk
    import types
    root = tk.Tk()
    root.withdraw()
    try:
        saved, solid, sizes, geos = [], [], [], []
        w = NotesWindow(root, "Chương trình:\n- Demo", opacity=0.8, font_size=12, on_text=saved.append,
                        on_opacity=solid.append, on_font=sizes.append, on_geometry=geos.append)
        assert not w.is_shown and w.toggle() and w.is_shown
        root.update()
        assert w.text.get("1.0", "end-1c") == "Chương trình:\n- Demo"
        assert float(w.win.attributes("-alpha")) == 0.8 and w.win.attributes("-topmost")
        w.text.insert("end", "\n- Hỏi Morgan về sprint")
        root.update()
        assert saved == []  # not at every key
        time.sleep(noteswin.SAVE_MS / 1000 + 0.2)
        root.update()
        assert saved == ["Chương trình:\n- Demo\n- Hỏi Morgan về sprint"]
        # opacity and text size by the wheel, kept within their ranges
        for _ in range(10):
            w._wheel_opacity(types.SimpleNamespace(delta=-120))
        assert solid[-1] == noteswin.OPACITY_MIN and float(w.win.attributes("-alpha")) == noteswin.OPACITY_MIN
        w._wheel_font(types.SimpleNamespace(delta=120))
        assert sizes == [13] and w.text.cget("font").endswith("13")
        assert w.set_font_size(99) == noteswin.FONT_MAX and w.set_opacity(2) == 1.0
        # typed then closed at once: saved on hide, not lost
        w.text.insert("end", "\nCuối")
        w.win.geometry("300x200+40+50")
        root.update()
        w.hide()
        assert saved[-1].endswith("\nCuối") and not w.is_shown
        assert geos and geos[-1].startswith("300x200"), geos
        n = len(saved)
        w.show()  # opened again: the same text, nothing saved again
        root.update()
        assert w.text.get("1.0", "end-1c").endswith("Cuối")
        w.hide()
        assert len(saved) == n
        w.destroy()
        # not written (disk full, file locked): still unsaved, so the next save tries again
        tries = []
        w2 = NotesWindow(root, "a", on_text=lambda t: tries.append(t) or len(tries) > 1)
        w2.show()
        w2.text.insert("end", "b")
        w2.save()
        assert tries == ["ab"] and w2.notes == "a"
        w2.hide()  # hidden: tried again, written this time
        assert tries == ["ab", "ab"] and w2.notes == "ab"
        w2.show()
        w2.hide()
        assert len(tries) == 2  # written: not again
        w2.destroy()
    finally:
        root.destroy()


def test_notes_line_buttons():
    """A note line can be read into the meeting, as a transcript line: the mouse on a line shows a button
    per speak language at its end (none on an empty line); they answer only while the speak direction
    runs; a click asks for that line (its list marker left out); the replay's progress is in the bottom
    line, and a line on its way is not asked for twice."""
    from mt import noteswin
    from mt.noteswin import NotesWindow, note_entry
    import tkinter as tk
    import types
    assert note_entry("  2. Hỏi Morgan về sprint ")["src"] == "Hỏi Morgan về sprint"
    assert note_entry("- Demo")["src"] == "Demo" and note_entry("• x")["src"] == "x"
    assert note_entry("Version 3.5 ready")["src"] == "Version 3.5 ready" and note_entry("-")["src"] == "-"
    assert noteswin.is_note(note_entry("a")["id"]) and not noteswin.is_note(7)
    root = tk.Tk()
    root.withdraw()
    try:
        asked, hovered = [], []
        w = NotesWindow(root, "Chương trình\n\n- Hỏi Morgan về sprint", geometry="420x300+50+50",
                        on_replay=lambda e, lang: asked.append((e["src"], lang)),
                        on_hover=lambda e, lang: hovered.append((e["src"], lang)),
                        langs=["en", "", "ko"], lang_names={"en": "Tiếng Anh"})
        w.show()
        root.update()
        assert list(w.buttons) == ["en", "ko"]  # the empty slot has none

        def over(row):
            x, y, _w, h, _b = w.text.dlineinfo(f"{row}.0")
            w._moved(types.SimpleNamespace(x=x + 5, y=y + h // 2))
            root.update()
        over(2)  # the empty line: no buttons
        assert not w.bar.winfo_ismapped()
        over(3)
        assert w.bar.winfo_ismapped() and w.line == "- Hỏi Morgan về sprint"
        _x, y, _w, h, _b = w.text.dlineinfo("3.0")  # on that line, not the next one
        assert y <= w.bar.winfo_y() and w.bar.winfo_y() + w.bar.winfo_height() <= y + h, (y, h, w.bar.winfo_y())
        w._click("en")  # speak not running: nothing asked, and why
        assert asked == [] and "Bật đường Nói" in w.hint.cget("text")
        w.set_enabled(True)
        w._hovered("en")
        assert "Tiếng Anh" in w.hint.cget("text")
        time.sleep(noteswin.HOVER_MS / 1000 + 0.1)
        root.update()
        assert hovered == [("Hỏi Morgan về sprint", "en")]  # translated ahead
        w._click("en")
        assert asked == [("Hỏi Morgan về sprint", "en")]
        eid = note_entry(w.line)["id"]
        w.set_status(eid, "en", "busy")
        assert "đang dịch" in w.hint.cget("text") and w.buttons["en"].cget("cursor") == "watch"
        w._click("en")
        assert len(asked) == 1  # on its way: not asked again
        w.set_status(eid, "en", "done", "Ask Morgan about the sprint")
        assert "Ask Morgan about the sprint" in w.hint.cget("text")
        w._click("en")
        assert len(asked) == 2  # done: it can be read again
        # a sentence ends at Enter: a long one wrapped to several rows is one line, read whole, its
        # buttons on the row under the mouse
        long = "Một câu rất dài " * 12 + "kết thúc ở đây."
        w.text.insert("end", "\n" + long)
        root.update()
        row = int(w.text.index("end-1c").split(".")[0])
        second = w.text.index(f"{row}.0 + 1 display lines")
        x, y, _w, h, _b = w.text.dlineinfo(second)
        assert y > w.text.dlineinfo(f"{row}.0")[1]  # it did wrap
        w._moved(types.SimpleNamespace(x=x + 5, y=y + h // 2))
        root.update()
        assert w.line == long.strip()
        assert y <= w.bar.winfo_y() and w.bar.winfo_y() + w.bar.winfo_height() <= y + h
        w.set_langs(["ja"])
        assert list(w.buttons) == ["ja"]
        w.text.focus_force()
        root.update()
        w.text.event_generate("<KeyPress>", keysym="a")  # typing: the buttons go out of the way
        root.update()
        assert not w.bar.winfo_ismapped()
        w.destroy()
    finally:
        root.destroy()


def test_notes_settings():
    from mt import settings
    tmp = Path(tempfile.mkdtemp()) / "s.json"
    s = settings.Settings()
    assert (s.notes_hotkey, s.notes_opacity, s.notes_font, s.notes_geometry) == ("Ctrl+Alt+N", 0.9, 12, "")
    s.notes_opacity, s.notes_font, s.notes_geometry, s.notes_hotkey = 0.45, 16, "400x300+5+6", "F10"
    settings.save(s, tmp)
    t = settings.load(tmp)
    assert (t.notes_hotkey, t.notes_opacity, t.notes_font, t.notes_geometry) == ("F10", 0.45, 16, "400x300+5+6")
    tmp.write_text(json.dumps({"notes_opacity": 0, "notes_font": 100}), encoding="utf-8")
    t = settings.load(tmp)
    assert (t.notes_opacity, t.notes_font) == (0.3, 28)
    tmp.write_text(json.dumps({"run_hotkey": "F8"}), encoding="utf-8")  # settings from before: defaults
    assert settings.load(tmp).notes_hotkey == "Ctrl+Alt+N"
    for k in ("notes_hotkey", "notes_opacity", "notes_font", "notes_geometry"):
        assert k in settings.APP_WIDE and k not in settings.snapshot(s)
    assert settings.notes_path().name == "notes.txt"


def test_linetrans():
    """A line already in the wanted language is read as it is; otherwise the AI gets the original."""
    from mt import linetrans
    e = {"src": "Tôi đồng ý.", "dst": "I agree.", "src_lang": "vi", "dst_lang": "en"}
    assert linetrans.ready_text(e, "en") == "I agree."
    assert linetrans.ready_text(e, "vi") == "Tôi đồng ý."
    assert linetrans.ready_text(e, "ko") is None
    assert linetrans.source_text(e) == "Tôi đồng ý."
    assert linetrans.source_text({"src": "", "dst": "Already English."}) == "Already English."
    assert linetrans.ready_text({"src": "Hi.", "dst": "Chào.", "src_lang": "auto", "dst_lang": "vi"}, "en") is None
    # the AI: Haiku first; only the terms the line has; the original, the line's translation as a reference
    from mt import llm
    assert linetrans.REPLAY_ORDER[:2] == (("anthropic", "claude-haiku-5-5"), ("openrouter", "anthropic/claude-haiku-5.5"))
    assert linetrans.mishear.FAST_ORDER[0] == ("openai", "gpt-5.6-luna")  # the misheard-sentence repair keeps its own
    assert linetrans.terms_in("Giữ rent roll nhé", [{"source": "Rent Roll", "target": "rent roll"},
                                                    {"source": "cap rate", "target": "cap rate"}]) == [
        {"source": "Rent Roll", "target": "rent roll"}]
    assert linetrans.reference({"src": "Hi.", "dst": "Chào.", "dst_lang": "vi"}) == ("vi", "Chào.")
    assert linetrans.reference({"src": "Hi.", "dst": "Hi.", "dst_lang": "orig"}) is None
    fixed = {"src": "À, chị mê mấy 보냈어요?", "dst": "Sáng nay tôi đã gửi email.", "dst_lang": "vi", "repaired": True}
    assert linetrans.source_text(fixed) == "Sáng nay tôi đã gửi email." and linetrans.reference(fixed) is None
    assert not hasattr(linetrans, "explains")  # every reply is a translation: no second model
    calls, replies = [], []
    real = llm.chat
    llm.chat = lambda provider, system, user, key, model, **kw: (calls.append((provider, model, system, user))
                                                                 or replies.pop(0))
    keys = {"OPENROUTER_API_KEY": "t"}
    saved = {k: os.environ.pop(k, None) for k in ("ANTHROPIC_API_KEY", "OPENAI_API_KEY", "OPENROUTER_API_KEY",
                                                   "GEMINI_API_KEY", "DEEPSEEK_API_KEY")}
    os.environ.update(keys)
    try:
        replies[:] = [' "저는 동의합니다." ']
        out = linetrans.translate_line("Tôi đồng ý.", "ko", [{"source": "đồng ý", "target": "동의"},
                                                           {"source": "rent roll", "target": "rent roll"}],
                                       ref=("en", "I agree."))
        assert out == "저는 동의합니다."
        provider, model, system, user = calls[-1]
        assert (provider, model) == ("openrouter", "anthropic/claude-haiku-5.5")
        assert "Korean" in system and "동의" in system and "rent roll" not in system  # only the line's term
        assert user == "ORIGINAL: Tôi đồng ý.\nREFERENCE (English): I agree."
        # a paragraph translated on several lines: one text, one call, the same model
        n = len(calls)
        replies[:] = ["Doanh thu tăng ở mọi khu vực.\nChi phí giữ nguyên."]
        para = "Revenue grew in every region. Costs stayed flat."
        assert linetrans.translate_line(para, "vi") == "Doanh thu tăng ở mọi khu vực. Chi phí giữ nguyên."
        assert len(calls) == n + 1 and calls[-1][1] == "anthropic/claude-haiku-5.5"
        assert "sentence or a paragraph" in calls[-1][2]
        # a reference in the target language itself is not sent (it would be read instead)
        replies[:] = ["Xin chào."]
        linetrans.translate_line("Hi.", "vi", ref=("vi", "Chào."))
        assert calls[-1][3] == "ORIGINAL: Hi."
        os.environ.pop("OPENROUTER_API_KEY")
        try:  # no AI key at all: a message that says where to put one
            linetrans.translate_line("x", "ko")
            raise AssertionError("no key: must raise")
        except RuntimeError as e:
            assert "khoá" in str(e)
    finally:
        llm.chat = real
        for k, v in saved.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v


def test_transcript_pause_paragraphs():
    """Speech in the target language has no segment boundaries and a speaker may never pause long
    enough for Soniox's <end>: a pause (soniox "pause") ends a paragraph where the text ends a sentence;
    with no pause at all, a paragraph is still cut past MAX_BLOCK at a sentence end. A pause while a
    segment's translation is still awaited does not cut it from its original."""
    from mt import transcript as tr
    t = tr.Transcript(None)
    got = []
    t.listeners.append(lambda e: None if "live" in e or "note" in e else got.append(e))
    t.set_langs("listen", "auto", "vi")
    t.feed("listen", "speaker", "1")
    t.feed("listen", "same", "Hôm nay mình bàn về số liệu quý ba.")
    t.feed("listen", "same", " Doanh thu tăng")
    t.feed("listen", "pause", 700)  # mid-sentence: not here
    assert got == []
    t.feed("listen", "same", " mười hai phần trăm.")
    t.feed("listen", "pause", 650)  # a sentence end and a pause: a paragraph
    assert [e["dst"] for e in got] == ["Hôm nay mình bàn về số liệu quý ba. Doanh thu tăng mười hai phần trăm."]
    t.feed("listen", "same", "Tiếp theo là chi phí.")
    t.feed("listen", "endpoint", "")
    assert got[-1]["dst"] == "Tiếp theo là chi phí."
    # translated speech: a pause before the translation came does not split the original from it
    t.feed("listen", "src", "Good morning.")
    t.feed("listen", "pause", 900)
    assert got[-1]["dst"] == "Tiếp theo là chi phí."
    t.feed("listen", "dst", "Chào buổi sáng.")
    t.feed("listen", "pause", 900)
    assert (got[-1]["src"], got[-1]["dst"]) == ("Good morning.", "Chào buổi sáng.")
    # a long talk with no pause at all: cut past MAX_BLOCK, at a sentence end
    n = len(got)
    sentence = "Đây là một câu khá dài để kiểm tra việc cắt đoạn khi người nói không ngừng. "
    for _ in range(tr.MAX_BLOCK // len(sentence) + 3):
        t.feed("listen", "same", sentence)
    assert len(got) == n + 1 and len(got[-1]["dst"]) > tr.MAX_BLOCK and got[-1]["dst"].endswith(".")


def test_speaker_names_by_gender():
    """Speakers are "Nam 2" / "Nữ 3" once their voice's pitch told (mt.pitch), "Người 2" before or
    without it; a new connection numbers speakers anew and forgets who was who."""
    from mt.captions import speaker_name
    from mt.transcript import Transcript
    assert (speaker_name("2", "m"), speaker_name("3", "f"), speaker_name("1"), speaker_name("5", "?")) == (
        "Nam 2", "Nữ 3", "Người 1", "Người 5")
    t = Transcript(None)
    got = []
    t.listeners.append(lambda e: None if "note" in e else got.append(e))
    t.set_langs("listen", "auto", "vi")
    t.feed("listen", "speaker", "1")
    t.feed("listen", "src", "Hello.")
    assert got[-1]["who"] == "Người 1"  # the line in progress: pitch not measured yet
    t.set_gender("listen", "1", "m")
    t.feed("listen", "dst", "Xin chào.")
    t.feed("listen", "endpoint", "")
    entry = lambda: [e for e in got if "live" not in e][-1]  # noqa: E731
    assert entry()["who"] == "Nam 1"
    t.set_gender("listen", "2", "f")
    t.feed("listen", "speaker", "2")
    t.feed("listen", "src", "Thanks.")
    t.feed("listen", "dst", "Cảm ơn.")
    assert got[-1]["live"] == "listen" and got[-1]["who"] == "Nữ 2"
    t.feed("listen", "endpoint", "")
    assert entry()["who"] == "Nữ 2"
    t.set_langs("listen", "auto", "vi")  # a new connection: speaker 2 may be someone else now
    t.feed("listen", "speaker", "2")
    t.feed("listen", "src", "Bye.")
    t.feed("listen", "dst", "Tạm biệt.")
    t.feed("listen", "endpoint", "")
    assert entry()["who"] == "Người 2"


def test_transcript_live_line():
    """The meeting's block still being said reaches the window as it grows (finals and the unstable
    tails, as the captions show them), only when it changed; once written it is an entry and the line
    in progress empties. Your own words are not shown before the echo check."""
    from mt.transcript import Transcript
    t = Transcript(None)
    live, entries = [], []
    t.listeners.append(lambda e: (live if "live" in e else entries).append(e))
    t.set_langs("listen", "auto", "vi")
    t.set_langs("speak", "vi", "en")
    t.feed("listen", "speaker", "2")
    t.feed("listen", "src_partial", "Good mor")
    assert live[-1]["src"] == "Good mor" and live[-1]["who"] == "Người 2" and live[-1]["dst"] == ""
    t.feed("listen", "src_partial", "Good mor")  # unchanged: not told again
    assert len(live) == 1
    t.feed("listen", "src", "Good morning,")
    t.feed("listen", "src_partial", " every")
    t.feed("listen", "dst_partial", "Chào buổi")
    assert live[-1]["src"] == "Good morning, every" and live[-1]["dst"] == "Chào buổi"
    t.feed("listen", "dst", "Chào buổi sáng,")
    assert live[-1]["dst"] == "Chào buổi sáng,"  # the final replaces the unstable tail
    t.feed("listen", "src", " everyone.")
    t.feed("listen", "src_partial", "")
    t.feed("listen", "dst", " mọi người.")
    assert not entries and live[-1]["src"] == "Good morning, everyone."  # the block is not over yet
    t.feed("listen", "endpoint", "")
    assert len(entries) == 1 and entries[0]["dst"] == "Chào buổi sáng, mọi người."
    assert live[-1]["src"] == "" and live[-1]["dst"] == ""  # nothing in progress any more
    assert entries[0]["repaired"] is False
    # a sentence whose start was misheard: its line says so (the AI's translation is the one to trust)
    t.feed("listen", "src", "À, chị mê mấy")
    t.feed("listen", "mishear", {"translation": "Sáng nay tôi đã gửi email.", "error": None})
    t.feed("listen", "dst", "Sáng nay tôi đã gửi email.")
    t.feed("listen", "endpoint", "")
    assert entries[-1]["repaired"] is True and live[-1]["src"] == ""
    t.feed("listen", "src", "Ừ.")
    t.feed("listen", "mishear", {"translation": None, "error": "quá 2 s"})  # the AI was too slow: not repaired
    t.feed("listen", "dst", "Ừ.")
    t.feed("listen", "endpoint", "")
    assert entries[-1]["repaired"] is False
    n = len(live)
    t.feed("speak", "src", "Tôi đồng ý")
    t.feed("speak", "dst_partial", "I ag")
    assert len(live) == n  # yours: not before the echo check


def test_profiles():
    from mt import settings
    s = settings.Settings()
    s.listen.src, s.terms, s.hotkeys = "ja", "Sony", False
    s.profiles["Nhật"] = settings.snapshot(s)
    assert "profiles" not in s.profiles["Nhật"] and "hotkeys" not in s.profiles["Nhật"]
    s.listen.src, s.terms = "en", ""
    t = settings.apply_profile(s, s.profiles["Nhật"])
    assert t.listen.src == "ja" and t.terms == "Sony"
    assert t.hotkeys is False and "Nhật" in t.profiles  # app-wide fields kept


def test_keystore():
    from mt import keystore
    if not keystore.IS_WIN:
        raise Skip("not Windows")
    name = "TEST_KEY_DELETE_ME"
    keystore.put(name, "sk-test-123")
    assert keystore.get(name) == "sk-test-123"
    keystore.put(name, "")
    assert keystore.get(name) == ""


def test_summary_request():
    """The summary call against a fake Anthropic server: request shape + parsing."""
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
    seen = {}

    class H(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["content-length"])))
            seen.update(path=self.path, body=body, beta=self.headers.get("anthropic-beta"))
            ev = [
                ("message_start", {"type": "message_start", "message": {
                    "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-5",
                    "content": [], "stop_reason": None, "stop_sequence": None,
                    "usage": {"input_tokens": 10, "output_tokens": 1}}}),
                ("content_block_start", {"type": "content_block_start", "index": 0,
                                         "content_block": {"type": "text", "text": ""}}),
                ("content_block_delta", {"type": "content_block_delta", "index": 0,
                                         "delta": {"type": "text_delta", "text": "## Tóm tắt\n- Doanh thu tăng"}}),
                ("content_block_stop", {"type": "content_block_stop", "index": 0}),
                ("message_delta", {"type": "message_delta", "delta": {"stop_reason": "end_turn", "stop_sequence": None},
                                   "usage": {"output_tokens": 5}}),
                ("message_stop", {"type": "message_stop"}),
            ]
            self.send_response(200)
            self.send_header("content-type", "text/event-stream")
            self.end_headers()
            for name, data in ev:
                self.wfile.write(f"event: {name}\ndata: {json.dumps(data)}\n\n".encode())

    srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    old = os.environ.get("ANTHROPIC_BASE_URL")
    os.environ["ANTHROPIC_BASE_URL"] = f"http://127.0.0.1:{srv.server_address[1]}"
    try:
        from mt import summary
        out = summary.summarize("**09:00 · Người khác**  \nEN: Revenue grew.  \nVI: Doanh thu tăng.\n", api_key="test")
    finally:
        srv.shutdown()
        if old is None:
            os.environ.pop("ANTHROPIC_BASE_URL", None)
        else:
            os.environ["ANTHROPIC_BASE_URL"] = old
    assert out.startswith("## Tóm tắt"), out
    b = seen["body"]
    assert b["model"] == "claude-opus-5-5" and b["fallbacks"] == "default" and b["stream"] is True, b
    assert "server-side-fallback-2026-07-01" in seen["beta"], seen["beta"]
    assert "Revenue grew" in b["messages"][0]["content"]


def test_summary_other_providers():
    """OpenAI and Gemini summaries against fake servers: request shape, auth header, parsing, errors."""
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
    from mt import summary
    seen = {}

    class H(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["content-length"])))
            seen[self.path] = (body, self.headers.get("Authorization"), self.headers.get("x-goog-api-key"))
            if "bad" in self.path:
                out, code = {"error": {"message": "nope"}}, 401
            elif self.path.endswith("/chat/completions"):
                out, code = {"choices": [{"message": {"content": "## Tóm tắt\n- OpenAI"}}]}, 200
            else:
                out, code = {"candidates": [{"content": {"parts": [{"text": "## Tóm tắt\n- "}, {"text": "Gemini"}]}}]}, 200
            self.send_response(code)
            self.send_header("content-type", "application/json")
            self.end_headers()
            self.wfile.write(json.dumps(out).encode())

    srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{srv.server_address[1]}"
    old = {k: os.environ.get(k) for k in ("OPENAI_BASE_URL", "GEMINI_BASE_URL")}
    os.environ["OPENAI_BASE_URL"], os.environ["GEMINI_BASE_URL"] = base, base + "/v1beta"
    try:
        t = "EN: Revenue grew.\nVI: Doanh thu tăng.\n"
        assert summary.summarize(t, api_key="k1", provider="openai", model="m1").endswith("OpenAI")
        body, auth, _ = seen["/chat/completions"]
        assert body["model"] == "m1" and auth == "Bearer k1" and "Revenue grew" in body["messages"][1]["content"]
        assert summary.summarize(t, api_key="k2", provider="gemini").endswith("Gemini")
        body, _, gkey = seen["/v1beta/models/gemini-2.5-pro:generateContent"]
        assert gkey == "k2" and "Revenue grew" in body["contents"][0]["parts"][0]["text"] and "system_instruction" in body
        try:
            summary.summarize(t, api_key="x", provider="gemini", model="bad")
            raise AssertionError("expected an error")
        except RuntimeError as e:
            assert "Khoá Google" in str(e), e
    finally:
        srv.shutdown()
        for k, v in old.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v


TONE = """import numpy as np, pyaudiowpatch as pa
p = pa.PyAudio(); api = p.get_host_api_info_by_type(pa.paWASAPI)
devs = [p.get_device_info_by_index(i) for i in range(p.get_device_count())]
d = next(d for d in devs if d['hostApi'] == api['index'] and 'CABLE Input' in d['name']
         and d['maxOutputChannels'] > 0 and not d.get('isLoopbackDevice'))
r, ch = int(d['defaultSampleRate']), int(d['maxOutputChannels'])
x = (6000 * np.sin(2 * np.pi * 440 * np.arange(int(r * 2.5)) / r)).astype(np.int16)
s = p.open(format=pa.paInt16, channels=ch, rate=r, output=True, output_device_index=d['index'])
print('PLAYING', flush=True)
s.write(np.repeat(x[:, None], ch, axis=1).tobytes())
"""




def test_toast_long_note_stays_readable():
    from mt.toast import HIDE_MS, hide_ms
    long_note = ("Chưa chọn ngôn ngữ cho phím Ctrl+Alt+2: chọn ở tab Họp, thẻ Nói, mục “Phím đổi ngôn ngữ”, "
                 "rồi bấm lại phím.")
    assert hide_ms("ok", "Đã dán") == HIDE_MS["ok"] and hide_ms("busy", "Đang dịch…") == HIDE_MS["busy"]
    assert hide_ms("ok", long_note) >= 4500


def test_start_speak_flushes_held_gate_and_starts_plan():
    """Restarting the speak direction while its echo gate holds an utterance: the held words reach
    the captions and the session still gets the direction's plan (review finding: a shadowed name)."""
    import types
    import app as app_mod
    from mt.echoguard import EchoGate

    class Guard:
        def recently_heard(self, _now): return True
        def is_echo(self, *_a, **_k): return False

    gate = EchoGate(Guard(), clock=lambda: 0.0)
    gate.feed("src", " hi")
    plan, started, shown = object(), [], []
    app = types.SimpleNamespace(
        _warn_voice=lambda n: None, _take_typed_terms=lambda n: None, plan=lambda n: plan,
        cfg=types.SimpleNamespace(save_audio=False),
        session=types.SimpleNamespace(api_key="", echo_guard=Guard(), start=lambda n, p: started.append(p)),
        _close_idle_voice=lambda: None, speak_gate=gate,
        overlays={"speak": types.SimpleNamespace(feed=lambda k, p: shown.append((k, p)))},
        _started_at={}, _heard={}, _silence_warned={}, state={}, _open_raw=lambda *a: None, transcript=None)
    app_mod.App._start_dir(app, "speak")
    assert started == [plan] and shown == [("src", " hi")] and app.speak_gate is not gate, (started, shown)


def test_llm_deepseek_openrouter():
    """DeepSeek and OpenRouter (OpenAI format) against a fake server: a fast call (the meeting's short
    translations) turns reasoning off, a model that refuses that is asked again without it, summaries keep
    the default, errors."""
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
    from mt import llm, summary
    calls = []

    class H(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["content-length"])))
            calls.append((self.path, body, self.headers.get("Authorization")))
            model = body["model"]
            if model == "broke":
                out, code = {"error": {"message": "Insufficient Balance"}}, 402
            elif model == "must-think" and "reasoning" in body:
                out, code = {"error": {"message": "Reasoning is mandatory for this model"}}, 400
            elif model == "upstream-down":
                out, code = {"error": {"message": "Provider returned error", "code": 502}}, 200
            else:
                out, code = {"choices": [{"message": {"role": "assistant", "content": "  Hello team 👋 \n"}}]}, 200
            data = json.dumps(out).encode()
            self.send_response(code)
            self.send_header("content-type", "application/json")
            self.send_header("content-length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{srv.server_address[1]}"
    envs = ("DEEPSEEK_BASE_URL", "OPENROUTER_BASE_URL", "DEEPSEEK_API_KEY")
    old = {k: os.environ.get(k) for k in envs}
    os.environ["DEEPSEEK_BASE_URL"], os.environ["OPENROUTER_BASE_URL"] = base + "/ds", base + "/or/api/v1"
    os.environ["DEEPSEEK_API_KEY"] = "env-key"

    def err(fn):
        try:
            fn()
        except RuntimeError as e:
            return str(e)
        raise AssertionError("expected an error")
    try:
        # DeepSeek, fast: thinking off
        assert llm.chat("deepseek", "Translate into English.", "Chào cả nhà 👋", "env-key", "deepseek-flash",
                        fast=True) == "Hello team 👋"
        path, body, auth = calls[-1]
        assert path == "/ds/chat/completions" and auth == "Bearer env-key", (path, auth)
        assert body["model"] == "deepseek-flash" and body["thinking"] == {"type": "disabled"}, body
        assert "English" in body["messages"][0]["content"] and "Chào cả nhà" in body["messages"][1]["content"]

        # OpenRouter: reasoning off; a model that must reason gets the request again without it
        assert llm.chat("openrouter", "s", "Chào", "or-key", "anthropic/claude-haiku-5.5", fast=True) == "Hello team 👋"
        path, body, auth = calls[-1]
        assert path == "/or/api/v1/chat/completions" and auth == "Bearer or-key"
        assert body["model"] == "anthropic/claude-haiku-5.5" and body["reasoning"] == {"enabled": False}, body
        n = len(calls)
        assert llm.chat("openrouter", "s", "Chào", "k", "must-think", fast=True) == "Hello team 👋"
        assert len(calls) == n + 2 and "reasoning" in calls[-2][1] and "reasoning" not in calls[-1][1]

        # summaries keep the provider's default reasoning and use its best model
        assert summary.summarize("EN: Hi.\nVI: Chào.\n", api_key="k", provider="deepseek") == "Hello team 👋"
        body = calls[-1][1]
        assert body["model"] == "deepseek-v4-pro" and "thinking" not in body, body
        assert "DeepSeek" in summary.PROVIDERS["deepseek"][0] and "openrouter" in summary.PROVIDERS

        # errors in the user's words
        assert "hết tiền" in err(lambda: llm.chat("deepseek", "s", "x", "k", "broke", fast=True))
        assert "Provider returned error" in err(lambda: llm.chat("openrouter", "s", "x", "k", "upstream-down"))
        assert "không hỗ trợ" in err(lambda: llm.chat("nope", "s", "x", "k", "m"))
        assert set(llm.PROVIDERS) == {"anthropic", "openai", "gemini", "deepseek", "openrouter"}
    finally:
        srv.shutdown()
        for k, v in old.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v


def test_process_capture_init_failure_releases_interfaces():
    from ctypes import c_void_p
    from mt import proc_capture
    if sys.platform != "win32":
        raise Skip("Windows only")
    original = proc_capture._activate, proc_capture._vcall, proc_capture._release
    released = []

    def fake_vcall(_obj, index, *_args):
        if index == 3:
            return lambda *_args: 0
        if index == 14:
            def get_service(_client, _iid, cap):
                cap._obj.value = 456
                return -1
            return get_service
        raise AssertionError(index)

    proc_capture._activate = lambda *_args: c_void_p(123)
    proc_capture._vcall = fake_vcall
    proc_capture._release = lambda ptr: released.append(ptr.value) if ptr else None
    raised = []

    def open_capture():  # on a worker thread, as in the app: ProcessCapture joins COM's multithreaded
        try:              # apartment, which on the main thread would break test_portaudio_threads
            proc_capture.ProcessCapture(1, False)
        except OSError as e:
            raised.append(e)
    try:
        w = threading.Thread(target=open_capture)
        w.start()
        w.join()
    finally:
        proc_capture._activate, proc_capture._vcall, proc_capture._release = original
    assert raised, "GetService failure was ignored"
    assert released == [456, 123], released


def test_process_capture():
    """Real WASAPI process loopback: a child process plays a tone into the virtual
    cable (inaudible). Include-mode on the child hears it; excluding ourselves too."""
    from mt import proc_capture
    if not proc_capture.supported():
        raise Skip("process loopback not supported")
    import subprocess
    import numpy as np
    from mt import audio
    if not any("CABLE Input" in n for n in audio.devices()["out"]):
        raise Skip("VB-Cable not installed")
    tone = Path(tempfile.mkdtemp()) / "tone.py"
    tone.write_text(TONE, encoding="utf-8")
    for exclude in (False, True):
        proc = subprocess.Popen([sys.executable, str(tone)], stdout=subprocess.PIPE, text=True)
        proc.stdout.readline()
        cap = proc_capture.ProcessCapture(os.getpid() if exclude else proc.pid, exclude=exclude)
        buf, t0 = b"", time.time()
        while time.time() - t0 < 1.2:
            time.sleep(proc_capture.POLL_S)  # polling slower loses audio (see capture())
            buf += cap.read()
        cap.close()
        proc.wait()
        x = np.frombuffer(buf, np.int16).astype(float)
        rms = np.sqrt((x ** 2).mean())
        # the tone is ~1000 RMS (less if something ducks other apps' volume); not hearing it is ~0
        assert len(x) > 16000 and rms > 100, (exclude, len(x), rms)


def test_process_capture_keeps_up():
    """Windows keeps only a few tens of ms in the process-loopback buffer and drops the rest.
    Polling every 50 ms lost ~40% of the meeting audio; the reader must drain it often enough
    that Soniox gets the whole stream. The time that counts is the reader's own: the sleeps it asks
    for (the stream's clock, through its `time.sleep`) and what it spends between them, not how
    much longer the machine makes a sleep."""
    from mt import proc_capture
    LENGTH_US = 1_500_000
    ended = threading.Event()

    class Stream(_Clock):  # each sleep of the reader is that much audio going by
        us, work, back, flushed = 0, 0.0, None, False

        def sleep(self, s):
            if self.back is not None and not self.flushed:
                self.work += time.perf_counter() - self.back
            if self.us < LENGTH_US:
                self.us += round(s * 1e6)
            else:
                if self.flushed:  # what the reader took from the stream has been handed on
                    ended.set()
                time.sleep(0.001)
            self.back = time.perf_counter()

    stream = Stream()

    class TinyBuffer:  # a source that keeps only the newest 20 ms
        KEEP_US = 20_000

        def __init__(self, pid, exclude, rate):
            self.rate, self.last = rate, stream.us

        def read(self):
            took = min(stream.us - self.last, self.KEEP_US)
            self.last = stream.us
            if stream.us >= LENGTH_US and not took and not stream.flushed:
                stream.flushed = True
                return b"\2\0" * (self.rate // 10)  # one piece of other samples pushes out what the reader holds
            return b"\1\0" * (took * self.rate // 1_000_000)

        def close(self):
            pass

    real = proc_capture.ProcessCapture, proc_capture.time
    proc_capture.ProcessCapture, proc_capture.time = TinyBuffer, stream
    try:
        async def run():  # count real samples only: inserted silence must not hide the loss
            n, over = 0, False
            async for c in proc_capture.capture(16000):
                n += c.count(b"\1\0")
                if over and not c.count(b"\1\0"):  # a piece without them after the end: nothing is on its way
                    return n / 16000 / (LENGTH_US / 1e6 + stream.work)
                over = over or ended.is_set()
        try:
            ratio = asyncio.run(asyncio.wait_for(run(), 30))
        except asyncio.TimeoutError:
            raise AssertionError("the stream never ended: the reader does not pace itself with time.sleep") from None
    finally:
        proc_capture.ProcessCapture, proc_capture.time = real
    assert ratio > 0.9, f"capture delivered only {ratio:.0%} of the reader's time"


def test_cancel_once():
    """Stop then Start in quick succession cancels a run once: a second cancel would
    land in its cleanup and leave the devices open."""
    from mt.session import Session
    closed = []

    async def run():
        try:
            await asyncio.sleep(10)
        except asyncio.CancelledError:
            pass
        finally:
            await asyncio.sleep(0.05)  # like _run's cleanup
            closed.append(True)

    async def main():
        t = asyncio.create_task(run())
        await asyncio.sleep(0)
        Session._cancel(t)  # Stop
        Session._cancel(t)  # Start right after, same tick
        await asyncio.sleep(0.01)
        Session._cancel(t)  # again while it cleans up
        await asyncio.gather(t, return_exceptions=True)
    asyncio.run(main())
    assert closed == [True]

    # a run that ended by itself and is cancelled while closing still waits for the close
    from mt import session as session_mod
    done = []

    def slow_close():
        time.sleep(0.2)
        done.append(True)

    async def main2():
        t = asyncio.create_task(session_mod._finish(slow_close))
        await asyncio.sleep(0.05)
        t.cancel()
        await asyncio.gather(t, return_exceptions=True)
        assert done == [True], "returned before the device was closed"
    asyncio.run(main2())


def test_on_demand():
    """Push-to-translate connects only per press: one utterance per press, with the audio
    from just before the press and a short tail after release; nothing while idle."""
    from mt import session, soniox
    chunk = lambda i: bytes([i]) * 3200  # noqa: E731  100 ms each at 16 kHz
    # timeline in 100 ms steps: idle 5, held 3, idle 6, held 2, idle 4
    pattern = [0] * 5 + [1] * 3 + [0] * 6 + [1] * 2 + [0] * 4
    held = [False]
    got, sent, active = [], [], [0]

    async def src():
        for i, h in enumerate(pattern):
            held[0] = bool(h)
            yield chunk(i + 1)
            await asyncio.sleep(0.1)

    async def run(stream):
        active[0] += 1
        assert active[0] == 1, "utterances run one at a time"
        got.append([c[0] async for c in stream])
        await asyncio.sleep(0.05)
        active[0] -= 1

    async def main():
        await session.on_demand(src(), lambda: held[0], run, preroll_s=0.2, tail_s=0.25, sent=sent.append)
        await asyncio.sleep(0.1)
    asyncio.run(main())
    assert len(got) == 2, got
    # press 1 = chunks 6..8; preroll 0.2 s = chunks 4,5; tail 0.25 s = chunks 9..11
    assert got[0][:2] == [4, 5] and 6 in got[0] and 8 in got[0] and 9 in got[0] and 12 not in got[0], got[0]
    assert 15 in got[1] and 16 in got[1] and 1 not in got[1], got[1]
    assert not any(c[0] for c in sent[:5]), "idle audio is not recorded as sent"
    assert soniox.FINALIZE not in sent


def test_caption_speakers():
    """Each caption line knows who said it; the overlay labels a line when the speaker changes,
    only once two people have spoken, and not when switched off."""
    import tkinter as tk
    from mt.captions import Captions
    from mt.overlay import CaptionOverlay
    from mt.settings import Overlay

    def feed(c):
        for k, p in (("speaker", "1"), ("src", "Chào cháu."), ("dst", "Hi grandson."), ("endpoint", ""),
                     ("speaker", "2"), ("src", "Cháu chào ông."), ("dst", "Hello grandpa."), ("endpoint", ""),
                     ("src", "Ông khỏe không?"), ("dst", "How are you?"), ("endpoint", "")):
            c.feed(k, p)

    c = Captions()
    c.feed("speaker", "1")
    c.feed("src", "Một mình.")
    c.feed("dst", "Alone.")
    c.feed("endpoint", "")
    assert not c.labelled()  # one speaker: nothing to label
    c = Captions()
    feed(c)
    assert [(ln.dst, ln.speaker) for ln in c.lines(5)] == [
        ("Hi grandson.", "1"), ("Hello grandpa.", "2"), ("How are you?", "2")]
    assert c.labelled()
    c.feed("speaker", "1")
    c.feed("src", "Khỏe")
    assert c.lines(0)[-1].speaker == "1" and c.lines(0)[-1].live  # the live line too
    c.new_connection()  # reconnected: Soniox numbers speakers anew, lines keep their labels
    assert not c.labelled() and c.lines(5)[0].speaker == "1"

    root = tk.Tk()
    root.withdraw()
    try:
        for show in (True, False):
            o = CaptionOverlay(root, Overlay(preset="custom", layout="sentences", x=100, y=100, w=700, h=300,
                                             history=5, show_source=False, typewriter=False, show_speaker=show),
                               "Nghe", lambda: None)
            o.hide_after = 0
            feed(o.captions)
            o.render(force=True)
            text = o.text.get("1.0", "end")
            if show:
                assert text.count("Người 1: ") == 1 and text.count("Người 2: ") == 1, text  # on a change only
                assert text.index("Người 2: ") < text.index("Hello grandpa.") < text.index("How are you?")
            else:
                assert "Người" not in text, text
            o.destroy()
    finally:
        root.destroy()


def test_soniox_same_partial():
    """same_partial: the unstable tail of speech already in the target language, alone (a translation's
    tail is not in it), told when it changes; none when nothing is translated (translate=False)."""
    from websockets.asyncio.server import serve
    from mt import soniox

    msgs = [
        [{"text": "Xin", "is_final": False, "translation_status": "none"}],
        [{"text": "Xin", "is_final": False, "translation_status": "none"},
         {"text": " chào", "is_final": False, "translation_status": "none"}],
        [{"text": "Xin chào", "is_final": True, "translation_status": "none"},
         {"text": " Hi", "is_final": False, "translation_status": "original"},
         {"text": " Chào", "is_final": False, "translation_status": "translation"}],
    ]

    async def stt(ws):
        json.loads(await ws.recv())
        n = 0
        async for msg in ws:
            if msg == "":
                break
            if isinstance(msg, bytes) and n < len(msgs):
                await ws.send(json.dumps({"tokens": msgs[n]}))
                n += 1
        await ws.send(json.dumps({"tokens": [], "finished": True}))

    async def audio_in():
        for _ in range(6):
            yield b"\0" * 640
            await asyncio.sleep(0.03)

    def run(translate):
        events = []

        async def go():
            async with serve(stt, "127.0.0.1", 0) as s1:
                soniox.STT_URL = f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"
                await soniox.translate(audio_in(), lambda k, p: events.append((k, p)), api_key="k",
                                       src="auto", dst="vi", translate=translate)
        old = soniox.STT_URL
        try:
            asyncio.run(go())
        finally:
            soniox.STT_URL = old
        return events

    ev = run(True)
    assert [p for k, p in ev if k == "same_partial"] == ["Xin", "Xin chào", ""], ev
    assert ("dst_partial", " Chào") in ev and ("same", "Xin chào") in ev
    assert not [1 for k, _ in run(False) if k == "same_partial"]


def test_soniox_pause():
    """A silence of PAUSE_BREAK_MS or more between two final original words: "pause" (the gap in ms),
    just before the word after it; a translation's tokens (no audio times) never count."""
    from websockets.asyncio.server import serve
    from mt import soniox
    w = lambda t, a, b, st="none": {"text": t, "is_final": True, "translation_status": st,  # noqa: E731
                                    "start_ms": a, "end_ms": b}
    msgs = [[w("Một.", 0, 400), w(" Hai", 600, 900)],                       # 200 ms: no pause
            [w(" ba.", 1100, 1400), {"text": " Three.", "is_final": True, "translation_status": "translation"},
             w(" Bốn", 2100, 2300)]]                                         # 700 ms: a pause before "Bốn"

    async def stt(ws):
        json.loads(await ws.recv())
        n = 0
        async for msg in ws:
            if msg == "":
                break
            if isinstance(msg, bytes) and n < len(msgs):
                await ws.send(json.dumps({"tokens": msgs[n]}))
                n += 1
        await ws.send(json.dumps({"tokens": [], "finished": True}))

    async def audio_in():
        for _ in range(4):
            yield b"\0" * 640
            await asyncio.sleep(0.03)

    events = []

    async def go():
        async with serve(stt, "127.0.0.1", 0) as s1:
            soniox.STT_URL = f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"
            await soniox.translate(audio_in(), lambda k, p: events.append((k, p)), api_key="k", src="auto", dst="vi")
    old = soniox.STT_URL
    try:
        asyncio.run(go())
    finally:
        soniox.STT_URL = old
    kinds = [(k, p) for k, p in events if k in ("same", "pause")]
    assert soniox.PAUSE_BREAK_MS == 600
    assert kinds == [("same", "Một."), ("same", " Hai"), ("same", " ba."), ("pause", 700), ("same", " Bốn")], kinds


def test_overlay_same_language_tail():
    """Speech already in the target language (Soniox makes it final ~5 s late): its unstable tail is
    drawn faint after the final words, the box shows up for it alone, it is gone at the endpoint;
    a translation's unstable tail is still never drawn."""
    import tkinter as tk
    from mt.overlay import CaptionOverlay
    from mt.settings import Overlay
    from mt.captions import Captions
    c = Captions()
    c.feed("same_partial", "Xin chào mọi")
    assert c.same_tail() == "Xin chào mọi" and c.empty(partials=False)
    c.feed("endpoint", "")
    assert c.same_tail() == ""
    root = tk.Tk()
    root.withdraw()
    try:
        for layout in ("sentences", "lines"):
            o = CaptionOverlay(root, Overlay(preset="custom", layout=layout, x=100, y=100, w=700, h=300,
                                             history=3, show_source=True, typewriter=False, show_speaker=True),
                               "Nghe", lambda: None)
            o.hide_after = 0
            o.feed("speaker", "4")
            o.feed("same_partial", "Xin chào mọi")
            root.update()
            assert o.shown  # nothing final yet: shown all the same
            text = o.text.get("1.0", "end")
            assert "Xin chào mọi" in text, text
            ranges = o.text.tag_ranges("tail")
            assert ranges and "Xin chào mọi" in o.text.get(ranges[0], ranges[-1])  # faint
            o.feed("same", "Xin chào")
            o.feed("same_partial", " mọi người, hôm nay")
            text = o.text.get("1.0", "end")
            assert "Xin chào mọi người, hôm nay" in text.replace("\n", " "), text  # final + tail, one sentence
            assert text.count("Xin chào") == 1, text
            o.feed("same_partial", "")
            o.feed("same", " mọi người.")
            o.feed("endpoint", "")
            text = o.text.get("1.0", "end")
            assert "Xin chào mọi người." in text and "hôm nay" not in text, text
            # a translated speaker: the translation's unstable tail stays hidden (final text only)
            o.feed("speaker", "1")
            o.feed("src", "Good morning")
            o.feed("dst_partial", "Chào buổi")
            text = o.text.get("1.0", "end")
            assert "Chào buổi" not in text, text
            o.destroy()
    finally:
        root.destroy()


def test_caption_paragraphs():
    """The paragraph layout's model: one paragraph per turn, the translation flowing on; a new one at a
    speaker change, at the endpoint, or at a pause after a sentence end (never before a segment's
    translation came); the unstable words of speech in your own language at the end."""
    from mt.captions import Paragraphs
    ps = Paragraphs()
    ps.feed("speaker", "1")
    ps.feed("src", "Good morning everyone.")
    ps.feed("pause", 800)  # its translation is still to come: the paragraph goes on
    ps.feed("dst", "Chào buổi sáng mọi người.")
    ps.feed("src", " Let's start.")
    ps.feed("dst", " Hãy bắt đầu.")
    assert len(ps.paras) == 1 and ps.paras[0].dst == "Chào buổi sáng mọi người. Hãy bắt đầu."
    assert ps.paras[0].src == "Good morning everyone. Let's start."
    ps.feed("pause", 700)  # a sentence end and a pause: the next words start a new paragraph
    ps.feed("src", "Revenue is up")
    ps.feed("dst", "Doanh thu tăng")
    assert len(ps.paras) == 2 and ps.paras[0].done and not ps.paras[1].done
    ps.feed("pause", 700)  # mid-sentence: no new paragraph
    ps.feed("dst", " mười hai phần trăm.")
    assert len(ps.paras) == 2
    ps.feed("speaker", "4")  # someone else: a paragraph of their own
    ps.feed("same", "Dạ, bên em")
    ps.feed("same_partial", " đã tổng hợp")
    assert ps.paras[-1].speaker == "4" and ps.paras[-1].dst == "Dạ, bên em" and ps.same_part == " đã tổng hợp"
    assert ps.labelled()
    ps.feed("endpoint", "")
    assert ps.paras[-1].done and ps.same_part == ""
    ps.new_connection()
    assert not ps.labelled() and ps.paras[-1].speaker == "4"


def test_caption_paragraphs_late_translation():
    """The previous speaker's translation can still be arriving after the next speaker's first words:
    it is added to the previous speaker's paragraph, not to the next one's."""
    from mt.captions import Paragraphs
    ps = Paragraphs()
    ps.feed("speaker", "1")
    ps.feed("src", "We ship next month.")
    ps.feed("speaker", "2")  # B begins before A's last sentence is translated
    ps.feed("src", "Sounds")
    ps.feed("dst", "Chúng ta ra mắt")
    ps.feed("dst", " vào tháng sau.")
    a, b = ps.paras
    assert (a.speaker, a.dst, b.speaker, b.dst) == ("1", "Chúng ta ra mắt vào tháng sau.", "2", ""), ps.paras
    ps.feed("src", " good.")
    ps.feed("dst", "Nghe ổn đấy.")
    assert b.src == "Sounds good." and b.dst == "Nghe ổn đấy." and a.dst.endswith("tháng sau."), ps.paras
    # a translation that does not end a sentence: the next original closes it all the same
    ps = Paragraphs()
    ps.feed("speaker", "1")
    ps.feed("src", "Okay so")
    ps.feed("speaker", "2")
    ps.feed("dst", "Được rồi")
    ps.feed("src", "Right.")
    ps.feed("dst", "Đúng.")
    a, b = ps.paras
    assert (a.dst, b.src, b.dst) == ("Được rồi", "Right.", "Đúng."), ps.paras
    # A's translation done before the change: nothing waits
    ps = Paragraphs()
    ps.feed("speaker", "1")
    ps.feed("src", "Hi.")
    ps.feed("dst", "Chào.")
    ps.feed("speaker", "2")
    ps.feed("src", "Hello.")
    ps.feed("dst", "Xin chào.")
    assert [p.dst for p in ps.paras] == ["Chào.", "Xin chào."] and ps.waiting is None
    # Soniox tells whose a translation is (dst_speaker): no sentence end needed, and a translation of
    # the previous speaker's in two pieces with the next one's original between them stays together
    ps = Paragraphs()
    ps.feed("speaker", "1")
    ps.feed("dst_speaker", "1")
    ps.feed("src", "ok so the plan")
    ps.feed("speaker", "2")
    ps.feed("src", "I disagree")
    ps.feed("dst", "vậy kế")
    ps.feed("src", " strongly")
    ps.feed("dst", " hoạch")
    ps.feed("dst_speaker", "2")
    ps.feed("dst", "Tôi không đồng ý")
    a, b = ps.paras
    assert (a.dst, b.src, b.dst) == ("vậy kế hoạch", "I disagree strongly", "Tôi không đồng ý"), ps.paras


def test_overlay_paragraph_layout():
    """The paragraph layout draws turns as flowing paragraphs like the transcript window: labels, the
    original smaller above its translation, the newest bright, the unstable words faint; words appear at
    once (no typewriter, even when it is on); a box of N rows keeps the newest on the bottom row."""
    import tkinter as tk
    from mt.overlay import CaptionOverlay
    from mt.settings import LAYOUTS, Overlay
    assert "paragraph" in LAYOUTS
    root = tk.Tk()
    root.withdraw()
    try:
        o = CaptionOverlay(root, Overlay(preset="custom", layout="paragraph", x=100, y=100, w=800, rows=6,
                                         history=1, show_source=True, typewriter=True, show_speaker=True),
                           "Nghe", lambda: None)
        o.hide_after = 0
        for k, v in (("speaker", "1"), ("src", "Can you share the numbers?"), ("dst", "Bạn chia sẻ số liệu được không?"),
                     ("src", " By Friday."), ("dst", " Trước thứ Sáu."), ("endpoint", ""),
                     ("speaker", "4"), ("same", "Dạ được, bên em"), ("same_partial", " gửi trước thứ Sáu")):
            o.feed(k, v)
        root.update()
        assert o.shown
        text = o.text.get("1.0", "end")
        assert "Bạn chia sẻ số liệu được không? Trước thứ Sáu." in text, text  # one paragraph, not pairs
        assert "Can you share the numbers? By Friday." in text
        assert text.index("Can you share") < text.index("Bạn chia sẻ") < text.index("Người 4") < text.index("Dạ được")
        assert "Dạ được, bên em gửi trước thứ Sáu" in text  # final + unstable, at once
        tail = o.text.tag_ranges("tail")
        assert tail and "gửi trước thứ Sáu" in o.text.get(tail[0], tail[-1])
        o.feed("same_partial", "")
        o.feed("same", " gửi trước thứ Sáu.")
        o.feed("pause", 700)
        o.feed("same", "Em gửi kèm file.")  # the same speaker's next paragraph: labelled too (like the transcript)
        text = o.text.get("1.0", "end")
        assert text.count("Người 4") == 2 and "\nNgười 4: Em gửi kèm file." in text, text
        o.set_gender("4", "f")  # her voice was measured: a woman's
        o.set_gender("1", "m")
        text = o.text.get("1.0", "end")
        assert "Nữ 4: Em gửi kèm file." in text and "Người 4" not in text and "Nam 1: " in text, text
        assert text.index("Em gửi kèm file.") > text.index("thứ Sáu.")
        assert not any(ty.pending() for ty in o.typers.values())  # nothing typed out word by word
        # many turns: the box keeps its rows, the newest words on the bottom row
        for i in range(12):
            o.feed("speaker", str(i % 2 + 1))
            o.feed("src", f"Sentence number {i} is said here.")
            o.feed("dst", f"Câu số {i} được nói ở đây.")
            o.feed("endpoint", "")
        root.update()
        text = o.text.get("1.0", "end")
        assert "Câu số 11 được nói ở đây." in text and "Câu số 0 " not in text
        assert o.text.bbox("end-2c") is not None  # the last word is in view
        o.destroy()
    finally:
        root.destroy()


def test_overlay_switch_from_paragraph():
    """A meeting captioned in the paragraph layout (no typewriter), then switched to the lines layout
    with the typewriter on: the captions show the latest words at once, not a blank box while the
    typewriter works through every word said since the start (seen in a real meeting: blank / stuck)."""
    import tkinter as tk
    from mt.overlay import CaptionOverlay
    from mt.settings import Overlay
    root = tk.Tk()
    root.withdraw()
    try:
        o = CaptionOverlay(root, Overlay(preset="custom", layout="paragraph", x=100, y=100, w=800, rows=6,
                                         history=1, show_source=True, typewriter=True, show_speaker=False),
                           "Nghe", lambda: None)
        o.hide_after = 0
        for i in range(200):  # ~2,000 words
            o.feed("src", f"Sentence number {i} has a few more words in it.")
            o.feed("dst", f"Câu số {i} có thêm vài từ nữa ở trong đó.")
            o.feed("endpoint", "")
        root.update()
        for layout in ("lines", "sentences"):
            o.cfg.layout = layout
            o.apply()
            root.update()
            text = o.text.get("1.0", "end")
            assert "Câu số 199" in text, (layout, text)
            o.cfg.layout = "paragraph"
            o.apply()
        o.destroy()
    finally:
        root.destroy()


def test_overlay_long_talk_keeps_name():
    """A speaker going on for minutes in a rolling layout: the label at the start of their words has
    rolled away, so the top row starts with it again ("Nam 2: …" in place of its oldest words), with
    a single speaker too; the box keeps its rows (the newest words still on the bottom row)."""
    import tkinter as tk
    from mt.overlay import CaptionOverlay
    from mt.settings import Overlay
    root = tk.Tk()
    root.withdraw()
    try:
        for layout in ("lines", "paragraph"):
            o = CaptionOverlay(root, Overlay(preset="custom", layout=layout, x=100, y=100, w=600, rows=4,
                                             show_source=False, typewriter=False, show_speaker=True),
                               "Nghe", lambda: None)
            o.hide_after = 0
            o.set_gender("2", "m")
            o.feed("speaker", "2")
            for i in range(30):
                o.feed("src", f"Sentence {i}. ")
                o.feed("dst", f"Đây là câu số {i} trong một bài nói rất dài. ")
            root.update()
            o.render(force=True)
            root.update()
            t = o.text
            assert t.get("1.0", "1.0 display lineend").startswith("Nam 2: …"), (layout, t.get("1.0", "end"))
            assert "câu số 29" in t.get("1.0", "end")
            h = t.count("1.0", "end", "update", "ypixels")
            assert (h[0] if isinstance(h, tuple) else h) <= t.winfo_height() - 2 * int(t.cget("pady")), layout
            o.destroy()
    finally:
        root.destroy()


def test_overlay_deferred_redraw():
    """defer (the app): words only mark the captions, tick() draws once for all of them; the paragraph
    layout at most every PARAGRAPH_REDRAW_S, the others at every tick."""
    import tkinter as tk
    from mt import overlay as ovm
    from mt.overlay import CaptionOverlay
    from mt.settings import Overlay
    root = tk.Tk()
    root.withdraw()
    try:
        for layout in ("sentences", "paragraph"):
            o = CaptionOverlay(root, Overlay(preset="custom", layout=layout, x=100, y=100, w=700, rows=4, h=200,
                                             typewriter=False, show_source=False), "Nghe", lambda: None)
            o.hide_after, o.defer = 0, True
            draws = []
            real = o.render
            o.render = lambda force=False, r=real: (draws.append(force), r(force))
            for w in ("Một", " hai", " ba."):
                o.feed("dst", w)
            assert draws == []  # nothing drawn per word
            o.tick()
            assert draws.count(True) == 1 and "Một hai ba." in o.text.get("1.0", "end")
            o.feed("dst", " Bốn.")
            o.tick()
            if layout == "paragraph":
                assert "Bốn." not in o.text.get("1.0", "end")  # drawn a moment ago: waits
                time.sleep(ovm.PARAGRAPH_REDRAW_S + 0.05)
                o.tick()
            assert "Bốn." in o.text.get("1.0", "end")
            o.destroy()
    finally:
        root.destroy()


def test_overlay_resize():
    """Dragging the corner changes only the size; the caption box stays where it is.
    Dragging the box itself still moves it."""
    import tkinter as tk
    from mt.overlay import CaptionOverlay
    from mt.settings import Overlay
    root = tk.Tk()
    root.withdraw()
    try:
        cfg = Overlay(preset="custom", layout="sentences", x=200, y=200, w=500, h=160)
        o = CaptionOverlay(root, cfg, "Nghe", lambda: None)
        o.set_editing(True)
        for _ in range(5):
            root.update()
        x, y, w, h = o.win.winfo_x(), o.win.winfo_y(), o.win.winfo_width(), o.win.winfo_height()

        def drag(widget, dx, dy):
            gx, gy = widget.winfo_rootx() + 5, widget.winfo_rooty() + 5
            widget.event_generate("<ButtonPress-1>", x=5, y=5, rootx=gx, rooty=gy)
            widget.event_generate("<Motion>", x=5 + dx, y=5 + dy, rootx=gx + dx, rooty=gy + dy, state=0x100)
            widget.event_generate("<ButtonRelease-1>", x=5 + dx, y=5 + dy, rootx=gx + dx, rooty=gy + dy)
            for _ in range(5):
                root.update()
        drag(o.grip, 80, 50)
        assert (o.win.winfo_x(), o.win.winfo_y()) == (x, y), "resizing must not move the box"
        assert (o.win.winfo_width(), o.win.winfo_height()) == (w + 80, h + 50)
        assert (cfg.x, cfg.y, cfg.w, cfg.h) == (x, y, w + 80, h + 50)  # saved
        drag(o.text, 30, 20)
        assert (o.win.winfo_x(), o.win.winfo_y()) == (x + 30, y + 20), "dragging the box moves it"
        assert (o.win.winfo_width(), o.win.winfo_height()) == (w + 80, h + 50)
    finally:
        root.destroy()


def test_auto_level():
    """Your own voice in the meeting: a quiet mic (-35 dBFS, measured on a BOYA CM30) is brought up
    near the translated voice (TTS about -18 dBFS); a loud one is barely touched; silence does not
    pump the gain; nothing clips."""
    import numpy as np
    from mt.audio import AutoLevel
    sr, b = 48000, 480  # 10 ms blocks, as in Passthrough
    t = np.arange(sr * 4) / sr
    voice = np.sin(2 * np.pi * 180 * t) * (0.6 + 0.4 * np.sin(2 * np.pi * 3 * t))  # syllable-like
    voice = (voice / np.sqrt(np.mean(voice ** 2))).astype(np.float32)

    def run(x, a=None):
        a = a or AutoLevel()
        return np.concatenate([a.apply(x[i:i + b]) for i in range(0, len(x), b)]), a

    def db(x):
        return 20 * np.log10(np.sqrt(np.mean(x ** 2)) + 1e-12)
    quiet = voice * 10 ** (-35 / 20)
    y, a = run(quiet)
    assert -23 < db(y[-sr:]) < -16, db(y[-sr:])  # the last second, once it has settled
    loud = voice * 10 ** (-12 / 20)
    y, a = run(loud)
    assert a.gain < 1.05 and abs(db(y[-sr:]) - db(loud[-sr:])) < 0.5, (a.gain, db(y[-sr:]))
    y, a = run(np.random.default_rng(0).normal(0, 10 ** (-60 / 20), sr * 2).astype(np.float32))
    assert a.gain == 1.0  # room noise between words never raises the gain
    burst = np.zeros(sr, np.float32)
    burst[::4800] = 0.99  # clicks on top of a quiet voice
    y, _ = run(quiet[:sr] + burst)
    assert np.abs(y).max() <= AutoLevel.LIMIT + 1e-6


def test_voice_gate():
    """Sounds from the rest of the room (quieter than you at the mic) are turned down in the pauses,
    so raising your voice does not raise them; your own speech passes untouched, word ends included."""
    import numpy as np
    from mt.audio import AutoLevel, VoiceGate
    sr, b = 16000, 160
    t = np.arange(sr * 6) / sr
    me = (np.sin(2 * np.pi * 180 * t) * (0.6 + 0.4 * np.sin(2 * np.pi * 3 * t))).astype(np.float32)
    me *= 10 ** (-35 / 20) / np.sqrt(np.mean(me ** 2))
    me[sr * 4:] = 0  # you stop talking after 4 s
    far = np.random.default_rng(1).normal(0, 1, len(t)).astype(np.float32) * 10 ** (-57 / 20)  # 22 dB under you
    x = me + far

    def run(gate):
        g, a, out = VoiceGate(sr), AutoLevel(), []
        for i in range(0, len(x), b):
            c = x[i:i + b]
            if gate:
                c = g.apply(c)
                c = a.apply(c, learn=g.open)
            else:
                c = a.apply(c)
            out.append(c)
        return np.concatenate(out)

    def db(y):
        return 20 * np.log10(np.sqrt(np.mean(y ** 2)) + 1e-12)
    plain, gated = run(False), run(True)
    pause = slice(sr * 4 + sr // 2, None)  # after you stopped (and the hold)
    assert db(gated[pause]) < db(plain[pause]) - 18, (db(plain[pause]), db(gated[pause]))
    talk = slice(sr, sr * 4)
    assert abs(db(gated[talk]) - db(plain[talk])) < 0.5, (db(plain[talk]), db(gated[talk]))
    # the room alone never opens the gate nor raises the gain
    g, a = VoiceGate(sr), AutoLevel()
    for i in range(0, sr * 3, b):
        a.apply(g.apply(far[i:i + b]), learn=g.open)
    assert not g.open and a.gain == 1.0

    # a knock, a cough or speaking softer must not shut your normal speech out afterwards
    # (the voice level once jumped to a 30 ms knock's level and the gate stayed closed for good)
    def speech(sec, level_db):
        tt = np.arange(int(sr * sec)) / sr
        v = (np.sin(2 * np.pi * 180 * tt) * (0.6 + 0.4 * np.sin(2 * np.pi * 3 * tt))).astype(np.float32)
        return v * 10 ** (level_db / 20) / np.sqrt(np.mean(v ** 2))

    def bang(sec):
        return (0.35 * np.sign(np.sin(np.arange(int(sr * sec)) * 0.3))).astype(np.float32)
    for name, sig, after in (("knock", np.concatenate([speech(2, -35), bang(0.03), speech(5, -35)]), 2.03),
                             ("cough", np.concatenate([speech(2, -35), bang(0.3), speech(5, -35)]), 2.3),
                             ("softer", np.concatenate([speech(4, -35), speech(5, -41)]), 4.0)):
        g, opened = VoiceGate(sr), []
        for i in range(0, len(sig), b):
            g.apply(sig[i:i + b])
            opened.append(g.open)
        tail = opened[int((after + 0.3) * 100):]
        assert all(tail), (name, sum(tail) / len(tail))


def test_portaudio_threads():
    """Start opens devices from several threads at once. PyAudio() / terminate() running together
    crashed the app (access violation), and the mic opened by the passthrough on one thread could
    not be opened again by the session's capture on another (-9999 Unanticipated host error)."""
    if sys.platform != "win32":
        raise Skip("not Windows")
    from mt import audio
    import ctypes
    # COM apartments: worker threads multithreaded (else the mic cannot be opened from two threads),
    # the UI thread apartment-threaded (under MTA Tk's askdirectory never showed and hung the app)
    RPC_E_CHANGED_MODE = 0x80010106
    audio.com_init()
    assert ctypes.windll.ole32.CoInitializeEx(None, 0x2) & 0xffffffff != RPC_E_CHANGED_MODE, "UI thread left STA"
    ctypes.windll.ole32.CoUninitialize()  # balance the probe
    mode = {}

    def worker():
        audio.com_init()
        mode["mta"] = ctypes.windll.ole32.CoInitializeEx(None, 0x0) & 0xffffffff != RPC_E_CHANGED_MODE
    w = threading.Thread(target=worker)
    w.start()
    w.join()
    assert mode["mta"], "worker thread not in the multithreaded apartment"
    errors = []

    def churn():
        try:
            for _ in range(5):
                audio._end_pa(audio._new_pa())
        except Exception as e:
            errors.append(e)
    ts = [threading.Thread(target=churn) for _ in range(6)]
    for t in ts:
        t.start()
    for t in ts:
        t.join()
    assert not errors, errors
    if not audio.devices()["mic"] or not audio.devices()["out"]:
        raise Skip("no mic or output device")
    held = {}

    def hold():
        try:
            held["pt"] = audio.Passthrough(None, "speakers", lambda: True)
        except BaseException as e:  # reported below, not hidden behind a KeyError
            held["err"] = e
    t = threading.Thread(target=hold)
    t.start()
    t.join()
    if _mic_refused(held.get("err")):
        raise Skip("Windows keeps desktop apps from the microphone")
    assert "pt" in held, held.get("err")
    got = {}

    def mic():
        async def grab():
            n = 0
            async for _ in audio.capture("mic", None, 16000):
                n += 1
                if n >= 3:
                    return n
        try:
            got["n"] = asyncio.run(grab())
        except BaseException as e:
            got["err"] = e
    try:
        m = threading.Thread(target=mic, daemon=True)  # a hung capture must not keep the test run alive
        m.start()
        m.join(10)
    finally:
        held["pt"].close()  # closed() is always True: nothing is played
    assert not m.is_alive(), "mic capture hung"
    assert got.get("n") == 3, got


def test_overlay_sentences():
    """Each sentence is its own paragraph (also in the part still being heard), with space
    above it; only the newest sentence is bright."""
    import tkinter as tk
    from mt.overlay import CaptionOverlay
    from mt.settings import Overlay
    from mt.text import split_sentences
    assert split_sentences("Version 3.5 is out. Hold on a second. What's the green") == [
        "Version 3.5 is out.", "Hold on a second.", "What's the green"]
    root = tk.Tk()
    root.withdraw()
    try:
        short = Overlay(preset="custom", layout="sentences", x=100, y=100, w=700, h=60, history=2, show_source=True)
        CaptionOverlay(root, short, "Nghe", lambda: None).destroy()
        assert short.h > 60  # a box too short for the kept sentences grows when it is created
        cfg = Overlay(preset="custom", layout="sentences", x=100, y=100, w=700, h=300, history=2, show_source=True, typewriter=False)
        o = CaptionOverlay(root, cfg, "Nghe", lambda: None)
        o.hide_after = 0
        for s in ("Let me share this screen.", " I got the wrong screen.", " This is the big screen.", " "):
            o.feed("same", s)  # no translation: originals as "same", no source lines even when bilingual
        t = o.text

        def tags(n):
            return set(t.tag_names(f"{n}.0"))
        o.feed("same", "Hold on")
        root.update()
        paras = t.get("1.0", "end-1c").split("\n")
        assert paras == ["I got the wrong screen.", "This is the big screen.", "Hold on"], paras  # 2 kept + live
        assert "now" in tags(3) and "old" in tags(1) and "old" in tags(2)  # the newest is the bright one
        assert "sent" not in tags(1) and "sent" in tags(2) and "sent" in tags(3)  # space between sentences
        # a long live part: split into sentences, and still only history + 1 sentences in all
        o.feed("same", " a second. What's the")
        root.update()
        paras = t.get("1.0", "end-1c").split("\n")
        assert paras == ["This is the big screen.", "Hold on a second.", "What's the"], paras
        assert "now" in tags(3) and "old" in tags(1) and "old" in tags(2)
        o.feed("endpoint", "")  # nothing live any more: the newest finished sentence is the bright one
        root.update()
        assert t.get("1.0", "end-1c").split("\n")[-1] == "What's the"
        o.feed("dst_partial", "Maybe we shou")  # a draft is never shown, only a mark that more is coming
        root.update()
        assert t.get("1.0", "end-1c").split("\n")[-1] == "What's the …", t.get("1.0", "end-1c")
        o.feed("endpoint", "")
        root.update()
        last = int(t.index("end-1c").split(".")[0])
        assert "now" in tags(last) and "old" in tags(last - 1)
        # like a chat: new speech is heard -> its original shows below, the 3 translations all stay;
        # the oldest leaves only when the first word of the new translation appears
        chat = CaptionOverlay(root, Overlay(preset="custom", layout="sentences", x=100, y=100, w=900, h=400, history=2,
                                            show_source=True, typewriter=False), "Nghe", lambda: None)
        chat.hide_after = 0
        for src, dst in (("One.", "Một."), (" Two.", " Hai."), (" Three.", " Ba.")):
            chat.feed("src", src[:-1])  # Soniox sends words, not whole sentences
            chat.feed("src", ".")
            chat.feed("dst", dst)
        chat.feed("endpoint", "")
        chat.feed("src", "Four is")
        root.update()
        ct = chat.text
        NL = chr(10)
        assert ct.get("1.0", "end-1c").split(NL) == ["One.", "Một.", "Two.", "Hai.", "Three.", "Ba.", "Four is"], ct.get("1.0", "end-1c")
        chat.feed("dst", "Bốn")
        root.update()
        assert ct.get("1.0", "end-1c").split(NL) == ["Two.", "Hai.", "Three.", "Ba.", "Four is", "Bốn"], ct.get("1.0", "end-1c")
        chat.destroy()
        # a draft alone shows no box: only final text is drawn, so it would be an empty box
        quiet = CaptionOverlay(root, Overlay(preset="custom", x=100, y=100, w=300, h=100), "Nghe", lambda: None)
        quiet.hide_after = 0
        quiet.feed("src_partial", "Hel")
        root.update()
        assert not quiet.shown
        quiet.feed("src", "Hello")
        root.update()
        assert quiet.shown
        quiet.destroy()
        # lines layout: a fixed number of rows, the newest words always on the bottom row, older text
        # leaves at the top one row at a time (even the start of a sentence whose end is still shown)
        roll = CaptionOverlay(root, Overlay(preset="custom", x=100, y=500, w=300, h=999, rows=3,
                                            typewriter=False), "Nghe", lambda: None)
        roll.hide_after = 0
        assert roll.cfg.h == roll.rows_height(3) and roll.cfg.y + roll.cfg.h == 500 + 999  # bottom kept
        rt = roll.text
        roll.feed("same", "Một")
        root.update()
        roll.render(force=True)  # laid out now
        root.update()
        assert rt.bbox("1.0")[1] < 20  # a short text starts on the top row, not on the bottom edge
        bottoms = []
        words = "hai ba bốn năm sáu bảy tám chín mười mười một mười hai mười ba mười bốn mười lăm".split()
        for w in words + ["xong.", " Câu", " mới", " đây."]:
            roll.feed("same", " " + w.strip())
            root.update()
            bb = rt.bbox("end-2c")
            bottoms.append(bb[1] + bb[3])
            n = rt.count("1.0", "end-1c", "displaylines")
            assert ((n[0] if isinstance(n, tuple) else n) or 0) <= 3 - 1, rt.get("1.0", "end")  # 3 rows = 2 row breaks
        # the text goes down row by row, and once the box is full the newest word stays on the bottom row
        assert bottoms == sorted(bottoms) and bottoms[0] < bottoms[-1], bottoms
        full = bottoms.index(bottoms[-1])
        assert set(bottoms[full:]) == {bottoms[-1]} and full < len(bottoms) - 3, bottoms
        assert "Một" not in rt.get("1.0", "end") and rt.get("1.0", "end-1c").endswith("Câu mới đây.")
        roll.destroy()
        # long sentences wrap onto several rows: the box grows (upwards) so the kept ones stay in sight.
        # It starts near the screen bottom: the room above it is then more than the growth cap on any
        # display (at 125-150% font scaling the text needs more than a box at y=500 has above it)
        top = root.winfo_screenheight() - 190
        narrow = CaptionOverlay(root, Overlay(preset="custom", layout="sentences", x=100, y=top, w=300, h=150, history=2,
                                              typewriter=False), "Nghe", lambda: None)
        narrow.hide_after = 0
        h0 = narrow.cfg.h  # 150, or more if fit_height grew it for 3 one-row sentences
        bottom = top + h0
        for s in ("Một câu khá dài để phải xuống hàng nhiều lần trong khung hẹp này.",
                  " Câu thứ hai cũng dài không kém, cũng phải xuống hàng vài lần.", " Câu thứ ba.", " "):
            narrow.feed("same", s)
        root.update()
        nt = narrow.text
        firsts = [i for i in range(1, 4) if "old" in nt.tag_names(f"{i}.0") or "now" in nt.tag_names(f"{i}.0")]
        assert len(firsts) == 3 and all(nt.bbox(f"{i}.0") for i in firsts), nt.get("1.0", "end")
        assert narrow.win.winfo_height() > h0 and abs(narrow.win.winfo_y() + narrow.win.winfo_height() - bottom) <= 2
        assert narrow.cfg.h == h0  # not saved: the next start uses the size you chose
        narrow.destroy()
        # the speak captions (history 0, one line): the sentence stays once it is final, not a blank box
        s = CaptionOverlay(root, Overlay(preset="custom", layout="sentences", x=100, y=100, w=600, h=90, history=0, typewriter=False),
                           "Nói", lambda: None)
        s.hide_after = 0
        for w in ("The", " macro", " has", " no", " signal."):
            s.feed("dst", w)
        root.update()
        assert s.text.get("1.0", "end-1c") == "The macro has no signal."
        s.feed("endpoint", "")
        root.update()
        assert s.text.get("1.0", "end-1c") == "The macro has no signal.", repr(s.text.get("1.0", "end-1c"))
        for w in ("Next", " one"):
            s.feed("dst", w)
        root.update()
        assert s.text.get("1.0", "end-1c") == "Next one"  # the new sentence replaces it
    finally:
        root.destroy()


def test_own_voice_gate():
    """Hold-to-translate: your own voice stays off from the press until the translated voice
    has finished, so the meeting never hears both at once; a stuck translation gives it back."""
    from mt import session
    held, playing, tr = [False], [False], {"n": 0, "held_at": 0.0}
    off = session.own_voice_gate(lambda: held[0], lambda: playing[0], tr, wait_s=0.2)
    assert not off()  # idle: the meeting hears you
    held[0] = True
    tr["n"] = 1
    assert off()  # holding the key
    held[0] = False
    assert off(), "released, translation not done yet: still off"
    playing[0] = True
    tr["n"] = 0
    assert off(), "translated voice playing: still off"
    playing[0] = False
    assert not off(), "all done: your voice is back"
    held[0] = True
    tr["n"] = 1
    off()
    held[0] = False
    time.sleep(0.25)
    assert not off(), "a stuck translation does not keep you muted"


def _passthrough_gate():
    import numpy as np
    from mt import audio
    held = [False]
    g = audio.Gate(lambda: held[0], rate=48000, hold_s=0.05)
    one = np.ones(480, np.float32)  # 10 ms
    clock, real_time = _Clock(), audio.time
    audio.time = clock

    def apply():  # one 10 ms callback of the device
        clock.now += 0.01
        return g.apply(one)
    try:
        assert np.all(apply() == 1.0)  # key up: voice passes untouched
        held[0] = True
        y = apply()
        assert y[0] < 1.0 and y[-1] < y[0], "fades out instead of cutting"
        for _ in range(3):
            y = apply()
        assert np.all(y == 0), "key held: nothing of your voice gets through"
        held[0] = False
        assert np.all(apply() == 0), "still closed during the tail after release"
        clock.now += 0.05  # 60 ms after the key was last seen held
        y = g.apply(one)
        assert 0 < y[-1] and y[0] < y[-1], "fades back in"
        for _ in range(3):
            y = apply()
        assert np.all(y == 1.0)
    finally:
        audio.time = real_time


def test_passthrough():
    """Push-to-translate: your own voice reaches the meeting except while the key is held
    (and for a short tail after it), with a fade instead of a click."""
    import numpy as np
    from mt import audio
    _passthrough_gate()

    # mic -> output plumbing without devices: stereo 44.1 kHz in, mono-to-stereo 48 kHz out
    import soxr
    pt = audio.Passthrough.__new__(audio.Passthrough)
    pt.in_ch, pt.out_ch, pt.rate, pt.gain = 2, 2, 48000, 1.0
    pt.rs = soxr.ResampleStream(44100, 48000, 1, dtype="float32")
    pt.gate = audio.Gate(lambda: False, 48000)
    pt.level = audio.AutoLevel()
    pt.voice_gate = audio.VoiceGate(48000)
    pt.own = audio.OwnVoice()
    pt.buf, pt.lock = np.zeros(0, np.float32), __import__("threading").Lock()
    t = np.arange(4410) / 44100
    tone = (0.3 * np.sin(2 * np.pi * 300 * t) * 32767).astype(np.int16)
    for _ in range(10):  # 1 s in
        pt._heard(np.repeat(tone[:, None], 2, axis=1).tobytes(), 4410, None, 0)
    assert len(pt.buf) <= int(pt.MAX_LAG_S * 48000), "a backlog is dropped, not played late"
    out, _ = pt._play(None, 480, None, 0)
    y = np.frombuffer(out, np.int16).reshape(-1, 2)
    assert y.shape == (480, 2) and np.all(y[:, 0] == y[:, 1]) and np.abs(y).max() > 5000
    pt.buf = np.zeros(0, np.float32)
    out, _ = pt._play(None, 480, None, 0)
    assert not np.frombuffer(out, np.int16).any(), "an empty buffer plays silence"

    # the settings (OwnVoice) are read in every callback: a change applies at once
    pt.rs, pt.in_ch = None, 1
    pt.own = audio.OwnVoice()
    quiet = (0.01 * np.sin(2 * np.pi * 300 * np.arange(480) / 48000) * 32767).astype(np.int16).tobytes()

    def level(n=400):  # 4 s: AutoLevel takes a few seconds to learn that a mic is quiet
        pt.buf = np.zeros(0, np.float32)
        for _ in range(n):
            pt._heard(quiet, 480, None, 0)
        out, _ = pt._play(None, 480, None, 0)
        return np.abs(np.frombuffer(out, np.int16)).max()
    pt.level, pt.voice_gate = audio.AutoLevel(), audio.VoiceGate(48000)
    auto = level()
    pt.own.auto_level = False
    plain = level()
    assert auto > plain * 3, (auto, plain)  # a quiet mic is raised only while auto level is on
    pt.own.volume = 2.0
    assert abs(level() - 2 * plain) <= 2
    pt.own.volume = 0.0
    assert level() == 0
    pt.own.volume, pt.own.auto_level = 1.0, True
    pt.own.volume = 2.0
    pt.level = audio.AutoLevel()
    loud = (0.8 * np.sin(2 * np.pi * 300 * np.arange(480) / 48000) * 32767).astype(np.int16).tobytes()
    pt.buf = np.zeros(0, np.float32)
    pt._heard(loud, 480, None, 0)
    out, _ = pt._play(None, 480, None, 0)
    assert np.abs(np.frombuffer(out, np.int16)).max() <= audio.AutoLevel.LIMIT * 32767 + 1  # 200% does not clip
    pt.own = audio.OwnVoice(reduce_room=False)
    pt.voice_gate = audio.VoiceGate(48000)
    level(5)
    assert pt.voice_gate.t == 0.0  # switched off: the gate is not used at all

    # real devices, if the virtual cable is installed (inaudible): opens and closes cleanly
    if any("CABLE Input" in n for n in audio.devices()["out"]):
        try:
            p = audio.Passthrough(None, "CABLE Input", lambda: False)
        except OSError as e:
            if not _mic_refused(e):
                raise
            raise Skip("Windows keeps desktop apps from the microphone") from None
        time.sleep(0.3)
        p.close()


def test_voice_gain():
    import numpy as np
    from mt import audio
    p = object.__new__(audio.Player)
    p.ch = 1
    p.rs = type("Id", (), {"process": staticmethod(lambda b: b)})()
    got = []
    p.stream = type("S", (), {"write": staticmethod(lambda b: got.append(b))})()
    p.gain = 0.5
    p._play((np.ones(100, np.int16) * 1000).tobytes())
    assert np.frombuffer(got[0], np.int16)[0] == 500
    p.gain = 2.0
    p._play((np.ones(100, np.int16) * 30000).tobytes())
    assert np.frombuffer(got[1], np.int16)[0] == 32767  # clipped, not wrapped around


def _mix_player(ch=2, overlap=True, rate=16000):
    """A Player without a device: what it writes is kept (frames x channels)."""
    import queue as queue_mod
    import numpy as np
    from mt import audio
    p = object.__new__(audio.Player)
    p.ch, p.in_rate, p.rate = ch, rate, rate
    p.rs = audio.Resampler(rate, 1, rate)
    p.out = []
    p.stream = type("S", (), {"write": staticmethod(
        lambda b: p.out.append(np.frombuffer(b, np.int16).reshape(-1, ch)))})()
    p.max_speed, p.max_lag, p.target_lag = 1.0, 0.0, 0.0
    p.lock, p.queued, p.pending, p.ended, p.q = threading.Lock(), 0, 0, 0, queue_mod.Queue()
    p.overlap = overlap
    return p


def test_player_tracks_mix():
    """Two voices at once (Live.overlap): mixed, track 0 leaning left and track 1 right, the older voice
    down to DUCK once the newer one starts; never past the int16 range; the echo reference gets what the
    device plays (mono); a sentence's start is reported (the "played" event)."""
    import numpy as np
    from mt import audio
    p = _mix_player()
    ref, played = [], []
    p.echo_ref = type("R", (), {"add": staticmethod(lambda x, rate: ref.append(x.copy()))})()
    p.on_played = lambda track, tempo, at: played.append((track, tempo))
    one = lambda v, s: (np.ones(int(16000 * s), np.int16) * v).tobytes()  # noqa: E731
    p.start_sentence(0)
    p.write(one(1000, 1.0), 0)
    p.end_sentence(0)
    p.start_sentence(1)
    p.write(one(2000, 0.5), 1)
    p.end_sentence(1)
    p.q.put(None)
    p._run()
    out = np.concatenate(p.out)
    assert len(out) == 16000, len(out)  # the longer voice's length: they play at the same time
    lg, rg = audio.Player.PAN[0]
    mid = out[4000]  # both voices, the older one ducked
    assert abs(mid[0] - (1000 * audio.Player.DUCK * lg + 2000 * rg)) <= 2, mid
    assert abs(mid[1] - (1000 * audio.Player.DUCK * rg + 2000 * 1.0)) <= 2, mid
    late = out[12000]  # the newer voice is done: the older one alone, still ducked to its sentence's end
    assert abs(late[0] - 1000 * audio.Player.DUCK * lg) <= 2 and abs(late[1] - 1000 * audio.Player.DUCK * rg) <= 2
    mono = np.concatenate(ref)
    assert len(mono) == 16000 and abs(int(mono[4000]) - (int(mid[0]) + int(mid[1])) // 2) <= 1
    assert sorted(played) == [(0, 1.0), (1, 1.0)]
    # loud voices together: clipped, not wrapped around
    p = _mix_player()
    for k in (0, 1):
        p.start_sentence(k)
        p.write(one(30000, 0.1), k)
        p.end_sentence(k)
    p.q.put(None)
    p._run()
    out = np.concatenate(p.out)
    assert out.max() == 32767 and out.min() >= 0
    # one channel: no left / right, both voices mixed in it
    p = _mix_player(ch=1)
    for k, v in ((0, 1000), (1, 2000)):
        p.start_sentence(k)
        p.write(one(v, 0.2), k)
        p.end_sentence(k)
    p.q.put(None)
    p._run()
    out = np.concatenate(p.out)
    assert abs(out[1000, 0] - (1000 * audio.Player.DUCK + 2000)) <= 2


def test_player_one_voice_unchanged():
    """Overlap off, one track: each piece is written as it comes (as a single queue does), centred,
    and each sentence's start is still reported for the raw log."""
    import numpy as np
    p = _mix_player(overlap=False)
    played = []
    p.on_played = lambda track, tempo, at: played.append(track)
    for v in (1000, 2000):
        p.start_sentence()
        p.write((np.ones(1600, np.int16) * v).tobytes())
        p.write((np.ones(800, np.int16) * v).tobytes())
        p.end_sentence()
    p.q.put(None)
    p._run()
    assert [len(b) for b in p.out] == [1600, 800, 1600, 800]  # piece by piece
    assert all((b[:, 0] == b[:, 1]).all() for b in p.out)     # the same in both ears
    assert played == [0, 0]


def test_overlap_track_survives_errors():
    """A second voice whose TTS fails with something else than RuntimeError (a refused handshake) loses
    that sentence only: the slot reads the next one, and idle() never waits on a slot that ended."""
    from mt import soniox

    class Refused(Exception):
        pass

    class FakeTTS:
        def __init__(self, k):
            self.k, self.language, self.said = k, "vi", []

        def start(self):
            pass

        async def say(self, text, voice=None):
            if text == "boom":
                raise Refused("server rejected WebSocket connection: HTTP 503")
            self.said.append(text)
            await asyncio.sleep(0.01)

        async def close(self):
            pass

    async def run():
        errors = []
        t = soniox._Tracks(FakeTTS(0), FakeTTS, lambda k, p: errors.append(p) if k == "error" else None)
        t._open(0)
        t.q[0].put_nowait(("say", "boom", None, (t.gen, "A")))
        t.q[0].put_nowait(("say", "after", None, (t.gen, "A")))
        await asyncio.wait_for(t.idle(), 2)
        said = t.tts[0].said
        t.tasks[0].cancel()  # a slot whose task ended: idle() does not wait on what is left in its queue
        await asyncio.gather(t.tasks[0], return_exceptions=True)
        t.q[0].put_nowait(("say", "never", None, (t.gen, "A")))
        await asyncio.wait_for(t.idle(), 2)
        return said, errors
    said, errors = asyncio.run(run())
    assert said == ["after"] and errors and "503" in errors[0], (said, errors)


def test_overlap_tracks_choice():
    """soniox._Tracks: who reads on which voice. A speaker keeps theirs while it reads; one with fewer than
    OVERLAP_MIN_SENTENCES goes behind the voice read last; then the free one used least recently; a 3rd
    speaker waits behind a busy one; a new connection numbers speakers anew."""
    from mt import soniox

    class FakeTTS:
        made = []

        def __init__(self, k):
            self.k, self.language, self.said = k, "vi", []
            FakeTTS.made.append(self)

        def start(self):
            pass

        async def say(self, text, voice=None):
            self.said.append((text, self.language))
            await asyncio.sleep(0.05)

        async def close(self):
            pass

    async def run():
        t = soniox._Tracks(FakeTTS(0), FakeTTS, lambda k, p: None)
        assert soniox.OVERLAP_MIN_SENTENCES == 2
        t.warm()  # overlap on: the 2nd voice's connection is open before it is needed, once
        t.warm()
        assert len(FakeTTS.made) == 2 and not t.started()
        t.language("en")  # nothing read yet: every connection changes at once, the one opened ahead too
        assert [x.language for x in FakeTTS.made] == ["en", "en"]
        for x in FakeTTS.made:
            x.language = "vi"
        t.say("A", "a1", None)
        assert t.of["A"] == 0
        t.say("B", "b1", None)  # B is new: behind A's voice
        assert t.of["B"] == 0
        await t.idle()
        t.say("A", "a2", None)
        t.say("B", "b2", None)  # still new (1 sentence read): behind A again
        assert t.of["B"] == 0
        await t.idle()
        t.say("A", "a3", None)
        t.say("B", "b3", None)  # 2 read: a voice of its own, at once
        assert t.of["A"] == 0 and t.of["B"] == 1 and t.busy(0) and t.busy(1)
        t.say("B", "b4", None)  # keeps its voice while it reads: its own order
        assert t.of["B"] == 1
        t.count["C"] = 5
        t.say("C", "c1", None)  # every voice busy: waits behind the one with the least to read
        assert t.of["C"] == 0
        t.language("ko")  # a new connection: each voice reads what it holds in the old language first
        assert t.count == {} and t.of == {}
        t.say("A", "a4", None)
        await t.finish()
        await t.close()
        return t

    asyncio.run(run())
    said0, said1 = FakeTTS.made[0].said, FakeTTS.made[1].said
    assert [x for x, _ in said0] == ["a1", "b1", "a2", "b2", "a3", "c1", "a4"], said0
    assert [x for x, _ in said1] == ["b3", "b4"], said1
    assert said0[-1] == ("a4", "ko") and said0[-2] == ("c1", "vi")
    assert len(FakeTTS.made) == 2  # never more than OVERLAP_VOICES connections


def test_speak_overlap_voices():
    """Live.overlap end to end (fake Soniox): once a speaker has two sentences read, their next sentence is
    synthesized on a TTS connection of its own while the other speaker's is still being read, and its
    audio carries its track. Switched off, the same meeting is read one sentence after the other."""
    import base64
    from websockets.asyncio.server import serve
    from mt import soniox

    script = {2: ("1", "Một.", "One."), 6: ("2", "Hai.", "Two."), 10: ("1", "Ba.", "Three."),
              14: ("2", "Bốn.", "Four."), 18: ("1", "Năm rất dài.", "Five is a long sentence."),
              19: ("2", "Sáu.", "Six.")}

    def stt_for():
        async def stt(ws):
            json.loads(await ws.recv())
            n = 0
            async for msg in ws:
                if msg == "":
                    break
                if isinstance(msg, str):
                    continue
                n += 1
                if n in script:
                    spk, src, dst = script[n]
                    tok = lambda t, st: {"text": t, "is_final": True, "translation_status": st,  # noqa: E731
                                         "speaker": spk}
                    await ws.send(json.dumps({"tokens": [tok(src, "original"), tok(dst, "translation"),
                                                         {"text": "<end>", "is_final": True}]}))
            await ws.send(json.dumps({"tokens": [], "finished": True}))
        return stt

    def run(overlap):
        streams = []  # (connection, text, start, end)
        conn_ids = iter(range(100))

        async def tts(ws):
            me = next(conn_ids)
            while True:
                try:
                    cfg = json.loads(await ws.recv())
                    while cfg.get("keep_alive"):
                        cfg = json.loads(await ws.recv())
                    txt = json.loads(await ws.recv())
                except Exception:
                    return
                t0 = time.monotonic()
                sid = cfg["stream_id"]
                await asyncio.sleep(0.4 if "long" in txt["text"] else 0.15)  # synthesizing
                await ws.send(json.dumps({"stream_id": sid, "audio": base64.b64encode(b"\0" * 480).decode()}))
                await ws.send(json.dumps({"stream_id": sid, "terminated": True}))
                streams.append((me, txt["text"], t0, time.monotonic()))

        live = soniox.Live(voice=True)
        live.overlap = overlap

        async def audio_in():
            for _ in range(30):
                yield b"\0" * 640
                await asyncio.sleep(0.05)

        async def go():
            events = []
            async with serve(stt_for(), "127.0.0.1", 0) as s1, serve(tts, "127.0.0.1", 0) as s2:
                soniox.STT_URL = f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"
                soniox.TTS_URL = f"ws://127.0.0.1:{s2.sockets[0].getsockname()[1]}"
                await soniox.speak(audio_in(), lambda k, p: events.append((k, p)), api_key="k",
                                   src="vi", dst="en", live=live)
            return events, streams

        old = soniox.STT_URL, soniox.TTS_URL
        try:
            return asyncio.run(go())
        finally:
            soniox.STT_URL, soniox.TTS_URL = old

    ev, streams = run(True)
    by = {text: (c, a, b) for c, text, a, b in streams}
    assert set(by) == {"One.", "Two.", "Three.", "Four.", "Five is a long sentence.", "Six."}, streams
    five, six = by["Five is a long sentence."], by["Six."]
    assert six[0] != five[0], streams  # its own connection
    assert six[1] < five[2], streams   # started before the long one was done
    assert by["Two."][0] == by["One."][0] and by["Four."][0] == by["One."][0]  # new speaker: behind
    tagged = [p for k, p in ev if k == "audio" and isinstance(p, tuple)]
    assert tagged and all(k == 1 for k, _ in tagged)
    assert sum(1 for k, p in ev if k == "tts_start" and isinstance(p, tuple) and p[1] == "Six.") == 1
    assert sum(1 for k, _ in ev if k == "error") == 0, ev
    ev, streams = run(False)  # off: one connection, one after the other, nothing tagged
    assert len({c for c, *_ in streams}) == 1, streams
    order = sorted(streams, key=lambda s: s[2])
    assert all(b[2] >= a[3] - 0.01 for a, b in zip(order, order[1:])), streams
    assert not [p for k, p in ev if k in ("audio", "tts_start", "tts_end") and isinstance(p, tuple)]


def test_speak_overlap_switch_and_stop():
    """Overlap on: a language key mid-meeting still reads the old language's words first, then the new
    one's (test_speak_switch_language, with every Live made with overlap on); and stopping while the
    voices are still being synthesized ends at once, without reading the backlog."""
    from websockets.asyncio.server import serve
    from mt import soniox
    real_init = soniox.Live.__init__

    def init(self, *a, **kw):
        real_init(self, *a, **kw)
        self.overlap = True
    soniox.Live.__init__ = init
    try:
        test_speak_switch_language()
    finally:
        soniox.Live.__init__ = real_init

    async def stt(ws):
        json.loads(await ws.recv())
        n = 0
        async for msg in ws:
            if msg == "":
                break
            if isinstance(msg, str):
                continue
            n += 1
            if n in (2, 3, 4):
                tok = lambda t, st: {"text": t, "is_final": True, "translation_status": st,  # noqa: E731
                                     "speaker": str(n % 2)}
                await ws.send(json.dumps({"tokens": [tok("Câu.", "original"), tok(f"Sentence {n}.", "translation"),
                                                     {"text": "<end>", "is_final": True}]}))
        await ws.send(json.dumps({"tokens": [], "finished": True}))

    async def tts(ws):
        while True:
            try:
                cfg = json.loads(await ws.recv())
                while cfg.get("keep_alive"):
                    cfg = json.loads(await ws.recv())
                await ws.recv()
            except Exception:
                return
            await asyncio.sleep(5)  # never done in time
            await ws.send(json.dumps({"stream_id": cfg["stream_id"], "terminated": True}))

    live = soniox.Live(voice=True)
    live.overlap = True

    async def audio_in():
        while True:
            yield b"\0" * 640
            await asyncio.sleep(0.02)

    async def go():
        async with serve(stt, "127.0.0.1", 0) as s1, serve(tts, "127.0.0.1", 0) as s2:
            soniox.STT_URL = f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"
            soniox.TTS_URL = f"ws://127.0.0.1:{s2.sockets[0].getsockname()[1]}"
            task = asyncio.create_task(soniox.speak(audio_in(), lambda k, p: None, api_key="k", src="vi",
                                                    dst="en", live=live))
            await asyncio.sleep(0.4)
            t0 = time.monotonic()
            task.cancel()
            await asyncio.gather(task, return_exceptions=True)
            return time.monotonic() - t0

    old = soniox.STT_URL, soniox.TTS_URL
    try:
        took = asyncio.run(go())
    finally:
        soniox.STT_URL, soniox.TTS_URL = old
    assert took < 1.5, took


def test_capture_compensation():
    import numpy as np
    from mt import session

    async def src():
        yield (np.ones(10, np.int16) * 100).tobytes()

    async def run():
        return [c async for c in session.amplified(src(), lambda: 1 / 0.2)]
    out = asyncio.run(run())
    assert np.frombuffer(out[0], np.int16)[0] == 500


def test_original_volume_logic():
    """Turning the meeting down and back up, against a fake mixer that behaves like Windows: each
    program remembers the volume it last had, and a new session of it starts there. The original is
    kept per program, so it never compounds (it used to: 0.3 -> 0.09 -> 0.027 with every new
    session, and Teams / Edge got quieter with every call)."""
    import json as _json
    from mt import proc_capture, volume
    me = os.getpid()

    class Mixer:
        def __init__(self):
            self.exe, self.vol, self.remembered = {me: "python.exe"}, {}, {}

        def start(self, pid, exe, parent=0):
            self.exe[pid] = exe
            self.vol[pid] = self.remembered.get(exe, 1.0)

        def stop(self, pid):
            self.remembered[self.exe[pid]] = self.vol.pop(pid)
            del self.exe[pid]

        def set(self, pid, v):
            self.vol[pid] = v
            self.remembered[self.exe[pid]] = v

    m = Mixer()
    saved_fns = (volume.sessions, volume._get, volume._set, volume._release, proc_capture.processes)
    volume.sessions = lambda: [(pid, pid) for pid in m.vol]
    volume._get = lambda pid: m.vol[pid]
    volume._set = lambda pid, v: m.set(pid, max(0.0, min(1.0, v)))
    volume._release = lambda pid: None
    proc_capture.processes = lambda: [(pid, 0, exe) for pid, exe in m.exe.items()]
    try:
        everyone = lambda pid: True  # noqa: E731
        ov = volume.OriginalVolume()
        # a new session of an app we turned down starts at the lowered volume: still 30%, not 9%
        m.start(101, "ms-teams.exe")
        ov.apply(0.3, everyone)
        m.start(102, "ms-teams.exe")
        assert abs(m.vol[102] - 0.3) < 1e-6  # Windows handed down our 30%
        for _ in range(3):
            ov.apply(0.3, everyone)
        assert abs(m.vol[101] - 0.3) < 1e-6 and abs(m.vol[102] - 0.3) < 1e-6, m.vol
        ov.restore()
        assert m.vol[101] == 1.0 and m.vol[102] == 1.0 and not ov.pending()
        # a call that ends while turned down comes back at the lowered volume: put back when it shows up
        ov.apply(0.3, everyone)
        m.stop(101)
        m.stop(102)
        ov.restore()
        assert ov.pending()  # nothing to put back yet, Windows remembers 30%
        m.start(103, "ms-teams.exe")
        assert abs(m.vol[103] - 0.3) < 1e-6
        ov.restore()
        assert m.vol[103] == 1.0 and not ov.pending()
        # our own program is never turned down (run from source, every Python process is python.exe)
        m.start(201, "python.exe")
        ov.apply(0.3, everyone)
        assert m.vol[201] == 1.0
        ov.restore()
        # a volume the user changed while turned down is left alone
        ov.apply(0.3, everyone)
        m.set(103, 0.6)
        ov.restore()
        assert m.vol[103] == 0.6 and not ov.pending()
        m.set(103, 1.0)
        # only matching sessions are turned down (Teams' WebView2, not Outlook's)
        m.start(301, "msedgewebview2.exe")
        m.start(302, "msedgewebview2.exe")
        m.vol[302] = 0.8
        ov.apply(0.3, lambda pid: pid == 301)
        assert abs(m.vol[301] - 0.3) < 1e-6 and m.vol[302] == 0.8
        ov.restore()
        assert m.vol[301] == 1.0 and m.vol[302] == 0.8
        # crash: the next start puts it back from the backup file
        backup = Path(tempfile.mkdtemp()) / "restore.json"
        crashed = volume.OriginalVolume(backup=backup)
        crashed.apply(0.3, everyone)
        assert backup.exists() and abs(m.vol[103] - 0.3) < 1e-6
        volume.OriginalVolume(backup=backup).recover()
        assert m.vol[103] == 1.0 and not backup.exists()
        # a backup from the old version (pid -> volume) still puts the volume back
        m.set(103, 0.3)
        backup.write_text(_json.dumps({"103": 1.0}), encoding="utf-8")
        volume.OriginalVolume(backup=backup).recover()
        assert m.vol[103] == 1.0
    finally:
        volume.sessions, volume._get, volume._set, volume._release, proc_capture.processes = saved_fns


def test_original_volume():
    """Real Volume Mixer control on a child process playing into the virtual cable:
    turn it down, check capture is quieter, restore, and recover after a 'crash'."""
    from mt import audio, proc_capture, volume
    if not proc_capture.supported() or not any("CABLE Input" in n for n in audio.devices()["out"]):
        raise Skip("process loopback or VB-Cable missing")
    import subprocess
    tone = Path(tempfile.mkdtemp()) / "tone.py"
    tone.write_text(TONE, encoding="utf-8")
    proc = subprocess.Popen([sys.executable, str(tone)], stdout=subprocess.PIPE, text=True)
    proc.stdout.readline()
    time.sleep(0.3)

    def tree():
        kids = {}
        for pid, ppid, _ in proc_capture.processes():
            kids.setdefault(ppid, []).append(pid)
        out, todo = set(), [proc.pid]
        while todo:
            p = todo.pop()
            out.add(p)
            todo += kids.get(p, [])
        return out
    pids = tree()

    def level():
        found = None
        for pid, v in volume.sessions():
            if pid in pids:
                found = volume._get(v)
            volume._release(v)
        return found
    backup = Path(tempfile.mkdtemp()) / "restore.json"

    def instance():
        o = volume.OriginalVolume(backup=backup)
        o.own_exe = ""  # the tone is python.exe like this test: allow turning it down here
        return o
    try:
        # Windows remembers each app's mixer volume, so python.exe may not start at 100%
        start = level()
        assert start is not None and start > 0.05, start
        ov = instance()
        ov.apply(0.25, lambda pid: pid in pids)
        assert abs(level() - start * 0.25) < 0.01 and backup.exists()
        # simulate a crash: a new instance recovers from the backup file
        instance().recover()
        assert abs(level() - start) < 0.01 and not backup.exists()
    finally:
        # recover() reads the backup file; restore() on a fresh instance has nothing saved and
        # would leave python.exe at 25% (which Windows then remembers) if an assert failed above
        instance().recover()
        proc.wait()


def test_same_language():
    """Speech already in the target language (Soniox: translation_status "none") is
    shown as is, and spoken again only when speak_same is on (your voice into the meeting)."""
    import mock_test
    from websockets.asyncio.server import serve
    from mt import soniox
    from mt.captions import Captions

    async def stt(ws):
        cfg = json.loads(await ws.recv())
        seen_cfg.update(cfg)
        async for msg in ws:
            if msg == "":
                break
            if not sent:
                sent.append(1)
                await ws.send(json.dumps({"tokens": [
                    {"text": "Xin chào", "is_final": True, "translation_status": "none", "language": "vi"},
                    {"text": " mọi người.", "is_final": True, "translation_status": "none", "language": "vi"},
                    {"text": "<end>", "is_final": True}, {"text": "<fin>", "is_final": True}]}))
        await ws.send(json.dumps({"tokens": [], "finished": True}))

    async def silence():
        for _ in range(10):
            yield b"\0" * 3200
            await asyncio.sleep(0.02)

    async def run(speak_same):
        events = []
        async with serve(stt, "127.0.0.1", 0) as s1, serve(mock_test.soniox_tts, "127.0.0.1", 0) as s2:
            soniox.STT_URL = f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"
            soniox.TTS_URL = f"ws://127.0.0.1:{s2.sockets[0].getsockname()[1]}"
            await soniox.speak(silence(), lambda k, p: events.append((k, p)), api_key="test-key",
                               src="auto", dst="vi", live=soniox.Live(voice=True, speak_same=speak_same))
        return events

    seen_cfg, sent = {}, []
    ev = asyncio.run(run(False))
    assert seen_cfg["language_hints"] == ["vi", "en"] and seen_cfg["enable_language_identification"] is True
    assert "".join(p for k, p in ev if k == "same") == "Xin chào mọi người."
    # the language heard, once per change, before the words (raw log: Korean heard as Vietnamese shows)
    assert [p for k, p in ev if k == "language"] == ["vi"], ev
    assert ev.index(("language", "vi")) < ev.index(("same", "Xin chào"))
    assert ("fin", "") in ev and ev.index(("fin", "")) > ev.index(("endpoint", ""))  # <fin>: its own event
    assert not [1 for k, _ in ev if k == "tts_start"], ev  # listening: not spoken again
    c = Captions()
    for k, p in ev:
        c.feed(k, p)
    assert [(l.src, l.dst) for l in c.lines(2)] == [("", "Xin chào mọi người.")], c.lines(2)
    seen_cfg.clear()
    sent.clear()
    ev = asyncio.run(run(True))
    assert [p for k, p in ev if k == "tts_start"] == ["Xin chào mọi người."], ev  # your own voice: voiced


def test_mishear():
    """A sentence whose first words Soniox took for the target language (Korean 아침에 메일 written
    "À, chị mê mấy") is translated again by the AI: the rest's translation is held until its first
    sentence end and replaced, the sentence's audio comes along, and everything else is as before.
    A long run of target-language words, another speaker's, or an AI failure change nothing."""
    import mock_test
    from websockets.asyncio.server import serve
    from mt import soniox

    def tok(text, st, lang, spk="1", a=None, b=None):
        t = {"text": text, "is_final": True, "translation_status": st, "language": lang, "speaker": spk}
        if a is not None:
            t.update(start_ms=a, end_ms=b)
        return t
    end = {"text": "<end>", "is_final": True}
    korean = [tok("À, chị mê mấy", "none", "vi", a=100, b=800), tok(" 보냈어요.", "original", "ko", a=900, b=1500),
              tok("Đã gửi.", "translation", "vi"), tok(" 확인하셨어요?", "original", "ko", a=1600, b=2200),
              tok(" Anh đã kiểm tra chưa?", "translation", "vi"), end]

    def stt_with(tokens):
        async def stt(ws):  # the words come once all the audio is in (as they come after it is said)
            await ws.recv()
            async for msg in ws:
                if msg == "":
                    break
            await ws.send(json.dumps({"tokens": tokens}))
            await ws.send(json.dumps({"tokens": [], "finished": True}))
        return stt

    async def silence():
        for _ in range(10):  # 1 s
            yield b"\1\0" * 1600
            await asyncio.sleep(0.02)

    async def run(tokens, repair):
        events = []
        async with serve(stt_with(tokens), "127.0.0.1", 0) as s1, serve(mock_test.soniox_tts, "127.0.0.1", 0) as s2:
            soniox.STT_URL = f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"
            soniox.TTS_URL = f"ws://127.0.0.1:{s2.sockets[0].getsockname()[1]}"
            await soniox.speak(silence(), lambda k, p: events.append((k, p)), api_key="test-key", src="auto",
                               dst="vi", live=soniox.Live(voice=True), repair=repair)
        return events

    asked = []

    def ai(before, head, rest, langs, dst):
        asked.append((before, head, rest, langs, dst))
        return "Sáng nay tôi đã gửi email."

    ev = asyncio.run(run(korean, ai))
    assert asked == [("", "À, chị mê mấy", " 보냈어요.", ["ko"], "vi")], asked
    # the AI's translation in place of "Đã gửi.", the next sentence's own translation as it was
    assert [p for k, p in ev if k == "dst"] == ["Sáng nay tôi đã gửi email.", " Anh đã kiểm tra chưa?"], ev
    assert "".join(p for k, p in ev if k == "src") == " 보냈어요. 확인하셨어요?"
    assert [p for k, p in ev if k == "same"] == ["À, chị mê mấy"]
    (m,) = [p for k, p in ev if k == "mishear"]
    assert m["translation"] == "Sáng nay tôi đã gửi email." and m["soniox"] == "Đã gửi." and m["error"] is None
    assert (m["start_ms"], m["end_ms"], m["speaker"]) == (100, 1500, "1"), m
    # its audio: 0.1 - 1.5 s with 0.5 s around, but only 1 s was sent
    assert m["pcm"] == b"\1\0" * 16000, len(m["pcm"])
    kinds = [k for k, _ in ev]
    assert kinds.index("mishear") < kinds.index("dst") < kinds.index("endpoint")
    assert [p for k, p in ev if k == "tts_start"] == ["Sáng nay tôi đã gửi email.", "Anh đã kiểm tra chưa?"], ev

    # Soniox's translation is kept when the AI fails
    def broken(*_a):
        raise RuntimeError("no key")
    ev = asyncio.run(run(korean, broken))
    assert [p for k, p in ev if k == "dst"] == ["Đã gửi.", " Anh đã kiểm tra chưa?"], ev
    (m,) = [p for k, p in ev if k == "mishear"]
    assert m["translation"] is None and m["error"] == "no key"

    # really said in the target language: more than MISHEAR_MAX_WORDS words, or another speaker's
    asked.clear()
    long_head = [tok("Tôi nói là hãy chuyển qua nói", "none", "vi")] + korean[1:]
    other = [tok("À, chị mê mấy", "none", "vi", spk="2")] + korean[1:]
    for tokens in (long_head, other):
        ev = asyncio.run(run(tokens, ai))
        assert [p for k, p in ev if k == "dst"] == ["Đã gửi.", " Anh đã kiểm tra chưa?"], ev
        assert "mishear" not in [k for k, _ in ev]
    assert asked == []


def test_mishear_prompt():
    """The AI's request names the languages, keeps the parts apart, and the fastest provider with a
    key is chosen."""
    from mt import mishear
    system, user = mishear.prompt("", "À, chị mê mấy", " 보냈어요.", ["en", "ko", "vi"], "vi")
    assert "English or Korean" in system and "into Vietnamese" in system
    assert user == "START: À, chị mê mấy\nREST: 보냈어요."
    assert mishear.prompt("As well as for", "Cường can update", "the ECU.", [], "vi")[1].startswith(
        "BEFORE: As well as for\nSTART:")
    saved = {p.env: os.environ.pop(p.env, None) for p in mishear.llm.PROVIDERS.values()}
    try:
        assert mishear.pick() is None
        os.environ["DEEPSEEK_API_KEY"] = os.environ["OPENROUTER_API_KEY"] = "k"
        assert mishear.pick() == ("openrouter", "openai/gpt-5.6-luna")
    finally:
        for env, v in saved.items():
            os.environ.pop(env, None)
            if v is not None:
                os.environ[env] = v


def test_t0_asked_at_first_sample():
    """t0 may be a function (soniox._Relay: a new connection's first sample is captured after it
    opens): it is asked when the first sample is sent, and the word times count from it."""
    from websockets.asyncio.server import serve
    from mt import soniox

    async def stt(ws):
        await ws.recv()
        async for msg in ws:
            if msg == "":
                break
        await ws.send(json.dumps({"tokens": [{"text": "Hi", "is_final": True, "translation_status": "original",
                                              "start_ms": 0, "end_ms": 500}]}))
        await ws.send(json.dumps({"tokens": [], "finished": True}))

    known = {"t0": None}  # not known yet when the connection opens

    async def audio():
        known["t0"] = 1000.0
        yield b"\0" * 3200

    async def run():
        got = []
        async with serve(stt, "127.0.0.1", 0) as s:
            soniox.STT_URL = f"ws://127.0.0.1:{s.sockets[0].getsockname()[1]}"
            await soniox.translate(audio(), lambda k, p: None, api_key="k", src="en", dst="vi",
                                   on_tokens=lambda finals, heard: got.extend(finals), t0=lambda: known["t0"])
        return got
    assert asyncio.run(run()) == [("Hi", 1000.0, 1000.5)]


def test_mishear_saved_only_when_asked():
    """A sentence translated again is written to disk (its audio, a line in mishear.log) only with
    Lưu file âm thanh / Ghi log thô on: meeting content stays off the disk otherwise."""
    import types
    import wave
    import app as app_mod
    d = Path(tempfile.mkdtemp())
    p = {"before": "", "head": "À, chị mê mấy", "rest": " 보냈어요.", "langs": ["ko"], "translation": "Sáng nay tôi đã gửi email.",
         "soniox": "Đã gửi.", "error": None, "speaker": "2", "start_ms": 100, "end_ms": 1500, "ms": 1400,
         "pcm": b"\1\0" * 16000}

    def save(save_audio, debug_log):
        me = types.SimpleNamespace(raw_log_dir=lambda: d, note=lambda *a, **k: None,
                                   cfg=types.SimpleNamespace(save_audio=save_audio, debug_log=debug_log))
        return app_mod.App._mishear_save(me, "listen", p)

    out = save(False, False)
    assert "pcm" not in out and "audio" not in out and not list(d.iterdir())
    out = save(False, True)  # the log line, no audio
    assert "audio" not in out and [f.name for f in d.iterdir()] == ["mishear.log"]
    out = save(True, False)
    with wave.open(str(d / out["audio"])) as w:
        assert (w.getframerate(), w.getnchannels(), w.getnframes()) == (16000, 1, 16000)
    lines = (d / "mishear.log").read_text(encoding="utf-8").splitlines()
    assert len(lines) == 2 and "Sáng nay tôi đã gửi email." in lines[1] and out["audio"] in lines[1]


def test_echo_not_spoken():
    """The mic hears the meeting from the speakers: what the listen direction just recognized is
    not read out into the meeting again, whether it was in the target language or translated.
    Diarization: asked for, and every new speaker announced before their words."""
    import mock_test
    from websockets.asyncio.server import serve
    from mt import soniox
    from mt.echoguard import EchoGuard

    tok = lambda t, st, spk="1": {"text": t, "is_final": True, "translation_status": st, "speaker": spk}
    end = {"text": "<end>", "is_final": True}

    async def stt(ws):
        seen_cfg.update(json.loads(await ws.recv()))
        async for msg in ws:
            if msg == "":
                break
            if not sent:
                sent.append(1)
                for batch in (
                        [tok("Uploading the", "none"), tok(" rent rolls", "none"), tok(" now.", "none"), end],
                        [tok("Xin chào", "original", "2"), tok(" mọi người.", "original", "2"),
                         tok("Hello everyone.", "translation", "2"), end],
                        [tok("Tôi đồng ý", "original"), tok(" với kế hoạch.", "original"),
                         tok("I agree with the plan.", "translation"), end]):
                    await ws.send(json.dumps({"tokens": batch}))
                    await asyncio.sleep(0.6)  # past burst_flush: each utterance is said on its own
        await ws.send(json.dumps({"tokens": [], "finished": True}))

    async def audio_in():
        for _ in range(120):
            yield b"\0" * 3200
            await asyncio.sleep(0.02)

    async def run():
        events = []
        async with serve(stt, "127.0.0.1", 0) as s1, serve(mock_test.soniox_tts, "127.0.0.1", 0) as s2:
            soniox.STT_URL = f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"
            soniox.TTS_URL = f"ws://127.0.0.1:{s2.sockets[0].getsockname()[1]}"
            await soniox.speak(audio_in(), lambda k, p: events.append((k, p)), api_key="test-key",
                               src="vi", dst="en", live=soniox.Live(voice=True, speak_same=True),
                               echo=guard.is_echo, diarize=True)
        return events

    guard = EchoGuard()
    for piece in (" I was", " upload", "ing the rent", " rolls now.", " Xin", " chào mọi", " người."):
        guard.heard(piece)  # the listen direction heard it first, in pieces of words
    guard.boundary()
    seen_cfg, sent = {}, []
    ev = asyncio.run(run())
    assert seen_cfg.get("enable_speaker_diarization") is True, seen_cfg
    said = [p for k, p in ev if k == "tts_start"]
    assert said == ["I agree with the plan."], ev  # your own words only
    echoed = [p for k, p in ev if k == "echo"]
    assert len(echoed) == 2 and "rent rolls" in echoed[0] and "Xin chào" in echoed[1], echoed
    assert [p for k, p in ev if k == "speaker"] == ["1", "2", "1"], ev
    assert ev.index(("speaker", "2")) < ev.index(("src", "Xin chào"))  # announced before the words


def test_speak_switch_language():
    """A language key while speaking: the mic and the voice keep going, a new connection in the new
    language takes the audio from then on, and what was said before is still translated and read
    in the old language, before anything of the new one."""
    import base64
    from websockets.asyncio.server import serve
    from mt import soniox

    conns = []  # (target language, audio chunks, finalized before the end)
    tts_langs = []

    async def stt(ws):
        dst = json.loads(await ws.recv())["translation"]["target_language"]
        me = {"dst": dst, "chunks": 0, "finalized": False}
        conns.append(me)
        tok = lambda t, st: {"text": t, "is_final": True, "translation_status": st}  # noqa: E731
        async for msg in ws:
            if msg == "":
                break
            if isinstance(msg, str) and json.loads(msg).get("type") == "finalize":
                me["finalized"] = True
                await asyncio.sleep(0.3)  # the old one is slow to finish: the new one must wait for it
                await ws.send(json.dumps({"tokens": [tok("Xin chào.", "original"),
                                                     tok(f"[{dst}] Hello.", "translation"),
                                                     {"text": "<fin>", "is_final": True}]}))
                continue
            me["chunks"] += 1
            if len(conns) == 2 and me["chunks"] == 1:  # the new connection: its first words at once
                await ws.send(json.dumps({"tokens": [tok("Cảm ơn.", "original"), tok(f"[{dst}] Thanks.", "translation"),
                                                     {"text": "<end>", "is_final": True}]}))
        await ws.send(json.dumps({"tokens": [], "finished": True}))

    async def tts(ws):
        while True:
            try:
                cfg = json.loads(await ws.recv())
                while cfg.get("keep_alive"):
                    cfg = json.loads(await ws.recv())
                txt = json.loads(await ws.recv())
            except Exception:
                return
            tts_langs.append((cfg["language"], txt["text"]))
            sid = cfg["stream_id"]
            await ws.send(json.dumps({"stream_id": sid, "audio": base64.b64encode(b"\0" * 480).decode()}))
            await ws.send(json.dumps({"stream_id": sid, "terminated": True}))

    live = soniox.Live(voice=True)

    async def audio_in():
        for i in range(60):
            if i == 10:
                live.langs = ("vi", "ko")  # Ctrl+Alt+2
            yield b"\0" * 640
            await asyncio.sleep(0.02)

    async def run():
        events = []
        async with serve(stt, "127.0.0.1", 0) as s1, serve(tts, "127.0.0.1", 0) as s2:
            soniox.STT_URL = f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"
            soniox.TTS_URL = f"ws://127.0.0.1:{s2.sockets[0].getsockname()[1]}"
            await soniox.speak(audio_in(), lambda k, p: events.append((k, p)), api_key="test-key",
                               src="vi", dst="en", live=live)
        return events

    old_urls = soniox.STT_URL, soniox.TTS_URL
    try:
        ev = asyncio.run(run())
    finally:
        soniox.STT_URL, soniox.TTS_URL = old_urls
    assert [c["dst"] for c in conns] == ["en", "ko"], conns
    assert conns[0]["finalized"] and conns[0]["chunks"] == 10, conns  # every sample before the key
    assert conns[1]["chunks"] == 50, conns  # and every one after it: nothing lost while connecting
    assert tts_langs == [("en", "[en] Hello."), ("ko", "[ko] Thanks.")], tts_langs
    dst = [p for k, p in ev if k in ("dst", "target")]
    assert dst == ["[en] Hello.", ("vi", "ko"), "[ko] Thanks."], ev  # the old language's words first
    assert sum(1 for k, _ in ev if k == "error") == 0, ev


def test_speak_replay_line():
    """A transcript line read again (Live.replayers): read in its own language after the sentence being
    read, your unfinished sentence left pending and read after it in the connection's language; when
    speak() ends, the worker no longer takes lines. Between push-to-talk presses replay_once reads it."""
    import base64
    from websockets.asyncio.server import serve
    from mt import soniox

    tts_langs = []

    async def stt(ws):
        json.loads(await ws.recv())
        tok = lambda t, st: {"text": t, "is_final": True, "translation_status": st}  # noqa: E731
        n = 0
        async for msg in ws:
            if msg == "":
                break
            if isinstance(msg, str):
                continue
            n += 1
            if n == 2:
                await ws.send(json.dumps({"tokens": [tok("Tôi nghĩ", "original"), tok("I think", "translation")]}))
            if n == 8:
                await ws.send(json.dumps({"tokens": [tok(" nó chạy.", "original"), tok(" it works.", "translation"),
                                                     {"text": "<end>", "is_final": True}]}))
        await ws.send(json.dumps({"tokens": [], "finished": True}))

    async def tts(ws):
        while True:
            try:
                cfg = json.loads(await ws.recv())
                while cfg.get("keep_alive"):
                    cfg = json.loads(await ws.recv())
                txt = json.loads(await ws.recv())
            except Exception:
                return
            tts_langs.append((cfg["language"], txt["text"]))
            sid = cfg["stream_id"]
            await ws.send(json.dumps({"stream_id": sid, "audio": base64.b64encode(b"\0" * 480).decode()}))
            await ws.send(json.dumps({"stream_id": sid, "terminated": True}))

    live = soniox.Live(voice=True)

    async def audio_in():
        for i in range(30):
            if i == 5:
                assert len(live.replayers) == 1
                live.replayers[-1]("안녕하세요.", "ko", 7)  # the window's KO button, on the loop's thread
            yield b"\0" * 640
            await asyncio.sleep(0.02)

    async def run():
        events = []
        emit = lambda k, p: events.append((k, p))  # noqa: E731
        async with serve(stt, "127.0.0.1", 0) as s1, serve(tts, "127.0.0.1", 0) as s2:
            soniox.STT_URL = f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"
            soniox.TTS_URL = f"ws://127.0.0.1:{s2.sockets[0].getsockname()[1]}"
            await soniox.speak(audio_in(), emit, api_key="test-key", src="vi", dst="en", live=live)
            assert live.replayers == []  # ended: nothing takes lines any more
            await soniox.replay_once(emit, "test-key", "Maya", live, "Hello again.", "en", 8)
            live.voice = False  # captions only: nothing is read, and the window is told why
            await soniox.replay_once(emit, "test-key", "Maya", live, "Hello.", "en", 9)
        return events

    old_urls = soniox.STT_URL, soniox.TTS_URL
    try:
        ev = asyncio.run(run())
    finally:
        soniox.STT_URL, soniox.TTS_URL = old_urls
    assert tts_langs == [("ko", "안녕하세요."), ("en", "I think it works."), ("en", "Hello again.")], tts_langs
    done = [p for k, p in ev if k == "replayed"]
    assert done[0] == {"token": 7, "text": "안녕하세요.", "lang": "ko"}, done
    assert done[1] == {"token": 8, "text": "Hello again.", "lang": "en"}, done
    assert done[2]["token"] == 9 and "tắt" in done[2]["error"], done
    assert sum(1 for k, _ in ev if k == "error") == 0, ev


def test_replay_leaves_connection_language():
    """A line read again in another language says only that line in it: the connection it shares with
    the overlapping voices (track 0) keeps its language, also for a sentence read while it waits."""
    from mt import soniox

    class FakeTTS:
        def __init__(self):
            self.language, self.said = "vi", []

        async def say(self, text, voice=None, language=None):
            self.said.append((text, language or self.language))
            await asyncio.sleep(0.05)

    async def run():
        tts, got = FakeTTS(), []
        emit = lambda k, p: got.append((k, p))  # noqa: E731
        await asyncio.gather(soniox._replay(tts, soniox.Live(), emit, "Hello", "en", 7),
                             tts.say("Xin chào"))
        return tts, got
    tts, got = asyncio.run(run())
    assert tts.language == "vi"
    assert sorted(tts.said) == [("Hello", "en"), ("Xin chào", "vi")], tts.said
    assert got == [("replayed", {"token": 7, "text": "Hello", "lang": "en"})], got

    class DroppedTTS(FakeTTS):  # the connection dropped on both attempts: _TTS.say returns False
        async def say(self, text, voice=None, language=None):
            return False
    got = []
    asyncio.run(soniox._replay(DroppedTTS(), soniox.Live(), lambda k, p: got.append((k, p)), "Hi", "en", 8))
    assert len(got) == 1 and got[0][1]["token"] == 8 and "error" in got[0][1] and "text" not in got[0][1], got


def test_self_echo_keeps_the_meeting():
    """While our voice plays on the device the listen direction captures, what Soniox hears in the target
    language is dropped only when it is our voice: a scrap ("Vâng.") or the words it just read. A
    participant saying something else in the target language at that time stays in the captions."""
    from mt.session import self_echo
    read = ["Chúng ta sẽ ra mắt sản phẩm vào tháng sau.", "Báo cáo đã sẵn sàng."]
    assert self_echo("Vâng.", read) and self_echo("Dạ vâng", read) and self_echo("", read)
    assert self_echo("ra mắt sản phẩm vào tháng sau", read)  # our sentence, heard back
    assert self_echo("báo cáo đã sẵn sàng rồi", read)  # 4 of 5 words
    assert not self_echo("Tôi nghĩ chúng ta nên hoãn lại một tuần.", read)  # someone in the meeting
    assert not self_echo("Anh gửi lại file giúp em nhé", [])


def test_self_echo_filter_judges_phrases():
    """Soniox sends final words one token at a time: while our voice plays they are held and the whole
    phrase is judged at the next boundary, so a participant's sentence is not dropped word by word."""
    from mt.session import SelfEchoFilter
    f = SelfEchoFilter()
    f.read("Chúng ta sẽ ra mắt sản phẩm vào tháng sau.")
    out = []
    for tok in ["Tôi", " nghĩ", " chúng", " ta", " nên", " hoãn", " lại", " một", " tuần."]:
        out += f.feed("same", tok, hearing=True)
    assert out == []  # held, not dropped
    out += f.feed("endpoint", "", hearing=False)
    assert out == [("same", "Tôi nghĩ chúng ta nên hoãn lại một tuần."), ("endpoint", "")], out
    # our own voice heard back, token by token: dropped as one phrase
    out = [x for tok in ["ra", " mắt", " sản", " phẩm"] for x in f.feed("same", tok, hearing=True)]
    out += f.feed("pause", 700, hearing=False)
    assert out == [("same_echo", "ra mắt sản phẩm"), ("pause", 700)], out
    out = f.feed("same", "Vâng.", hearing=True) + f.feed("src", "Next", hearing=False)
    assert out == [("same_echo", "Vâng."), ("src", "Next")], out
    # the voice's own events never flush what is held; without our voice nothing is held
    assert f.feed("same", "Dạ", hearing=True) == [] and f.feed("audio", b"x", hearing=False) == [("audio", b"x")]
    assert f.feed("same", " được", hearing=False) == []  # goes on with the held phrase
    assert f.feed("fin", "", hearing=False)[0] == ("same_echo", "Dạ được")
    assert f.feed("same", "Okay", hearing=False) == [("same", "Okay")]
    assert f.feed("same_partial", "Vâng", hearing=True) == [("same_echo", "Vâng")]


def test_session_replay_needs_speak_running():
    """A line asked for while the speak direction is not running is refused at once, with the reason."""
    from mt import session
    got = []
    s = session.Session("test-key", lambda d, k, p: got.append((d, k, p)))
    try:
        s.replay("speak", "Hello.", "en", 3)
        deadline = time.monotonic() + 2
        while not got and time.monotonic() < deadline:
            time.sleep(0.01)
    finally:
        s.shutdown()
    assert got and got[0][:2] == ("speak", "replayed") and got[0][2]["token"] == 3, got
    assert "không chạy" in got[0][2]["error"], got


def test_session_replay_warm_connection():
    """Push-to-talk between presses: lines read again go over the connection the run keeps open (no
    handshake each time), each in its own language, and their "played" event names the sentence."""
    import base64
    from websockets.asyncio.server import serve
    from mt import session, soniox
    conns, said = [], []

    async def tts(ws):
        conns.append(1)
        while True:
            try:
                cfg = json.loads(await ws.recv())
                while cfg.get("keep_alive"):
                    cfg = json.loads(await ws.recv())
                txt = json.loads(await ws.recv())
            except Exception:
                return
            said.append((cfg["language"], txt["text"]))
            sid = cfg["stream_id"]
            await ws.send(json.dumps({"stream_id": sid, "audio": base64.b64encode(b"\0" * 480).decode()}))
            await ws.send(json.dumps({"stream_id": sid, "terminated": True}))

    class FakePlayer:
        def __init__(self):
            self.calls = []

        def write(self, pcm, track=0):
            self.calls.append("audio")

        def start_sentence(self, track=0):
            self.calls.append("start")

        def end_sentence(self, track=0):
            self.calls.append("end")

    events = []
    s = session.Session("k", lambda d, k, p: events.append((d, k, p)))
    plan = session.Plan(src="vi", dst="ko", capture="mic", device=None, voice_out="x", voice_name="Maya")
    player = FakePlayer()

    async def go():
        async with serve(tts, "127.0.0.1", 0) as srv:
            soniox.TTS_URL = f"ws://127.0.0.1:{srv.sockets[0].getsockname()[1]}"
            rt = soniox._TTS(s._replay_emit("speak", player), "k", "ko", "Maya", plan.live)
            rt.start()
            s.replay_tts["speak"] = rt
            await s._replay_alone("speak", plan, player, "Hello.", "en", 1)
            await s._replay_alone("speak", plan, player, "안녕하세요.", "ko", 2)
            await rt.close()

    old = soniox.TTS_URL
    try:
        asyncio.run_coroutine_threadsafe(go(), s.loop).result(10)
    finally:
        soniox.TTS_URL = old
        s.shutdown()
    assert len(conns) == 1, conns  # one connection for both
    assert said == [("en", "Hello."), ("ko", "안녕하세요.")], said
    assert [p["token"] for _, k, p in events if k == "replayed"] == [1, 2]
    assert player.calls.count("start") == 2
    assert list(s.playing["speak"][0]) == ["Hello.", "안녕하세요."]  # what "played" will name


def test_listen_switch_language():
    """Changing the meeting's languages while listening: no restart either. The new connection's
    speakers are numbered anew (as after a restart) and the times it gives, counted from its own
    start, are moved to where its audio sits in the whole recording (what the pitch is measured on)."""
    import base64
    from websockets.asyncio.server import serve
    from mt import pitch, soniox

    conns = []

    async def stt(ws):
        cfg = json.loads(await ws.recv())
        me = {"src": cfg["language_hints"][0], "dst": cfg["translation"]["target_language"], "chunks": 0}
        conns.append(me)
        assert cfg.get("enable_speaker_diarization") is True
        tok = lambda t, st, a: {"text": t, "is_final": True, "translation_status": st,  # noqa: E731
                                "speaker": "1", **({"start_ms": a, "end_ms": a + 80} if a is not None else {})}
        async for msg in ws:
            if msg == "":
                break
            if isinstance(msg, str):
                continue  # finalize
            me["chunks"] += 1
            if me["chunks"] == 2:  # each connection: a sentence 100 ms into its own audio
                await ws.send(json.dumps({"tokens": [tok("Hi.", "original", 100), tok(f"[{me['dst']}] Hi.",
                                                                                     "translation", None),
                                                     {"text": "<end>", "is_final": True}]}))
        await ws.send(json.dumps({"tokens": [], "finished": True}))

    async def tts(ws):
        while True:
            try:
                cfg = json.loads(await ws.recv())
                while cfg.get("keep_alive"):
                    cfg = json.loads(await ws.recv())
                await ws.recv()
            except Exception:
                return
            sid = cfg["stream_id"]
            await ws.send(json.dumps({"stream_id": sid, "audio": base64.b64encode(b"\0" * 480).decode()}))
            await ws.send(json.dumps({"stream_id": sid, "terminated": True}))

    measured = []
    real_speech = pitch.Genders.speech

    def speech(self, speaker, a, b):
        measured.append((speaker, a))
        return real_speech(self, speaker, a, b)
    live = soniox.Live(voice=True, voice_per_speaker=True, voice_by_gender=True)

    async def audio_in():
        for i in range(40):
            if i == 10:
                live.langs = ("ko", "en")  # Dịch từ: Korean, into English
            yield b"\0" * 640  # 20 ms
            await asyncio.sleep(0.02)

    async def run():
        events = []
        async with serve(stt, "127.0.0.1", 0) as s1, serve(tts, "127.0.0.1", 0) as s2:
            soniox.STT_URL = f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"
            soniox.TTS_URL = f"ws://127.0.0.1:{s2.sockets[0].getsockname()[1]}"
            await soniox.speak(audio_in(), lambda k, p: events.append((k, p)), api_key="test-key",
                               src="auto", dst="vi", live=live, diarize=True)
        return events

    old_urls = soniox.STT_URL, soniox.TTS_URL
    pitch.Genders.speech = speech
    try:
        ev = asyncio.run(run())
    finally:
        soniox.STT_URL, soniox.TTS_URL = old_urls
        pitch.Genders.speech = real_speech
    assert [(c["src"], c["dst"]) for c in conns] == [("vi", "vi"), ("ko", "en")], conns  # auto: hints start at dst
    assert [c["chunks"] for c in conns] == [10, 30], conns
    assert [p for k, p in ev if k in ("dst", "target")] == ["[vi] Hi.", ("ko", "en"), "[en] Hi."], ev
    assert [k for k, _ in ev].count("speaker") == 2, ev  # "Người 1" announced again on the new connection
    assert measured == [("1", 100), ("1", 300)], measured  # the second: 200 ms of audio before it
    assert not [p for k, p in ev if k == "error"], ev


def test_voice_per_speaker():
    """Each meeting speaker is read in a voice of their own: the chosen one for the first heard,
    then the pool in turn. A translation still arriving after the next speaker's first words is
    read in its own speaker's voice. Off: one voice for everyone."""
    import base64
    from websockets.asyncio.server import serve
    from mt import soniox

    v = soniox.Voices("Maya")
    assert [v.get(s) for s in ("3", "1", "3", "2", None)] == ["Maya", "Daniel", "Maya", "Nina", "Maya"]
    assert soniox.Voices("x", pool=()).get("2") == "x"
    v = soniox.Voices("Daniel, Adrian")  # a list: speakers 1, 2 in order, then the pool
    assert [v.get(s) for s in ("1", "2", "3", "4")] == ["Daniel", "Adrian", "Maya", "Nina"]
    assert soniox.voice_list(" Daniel ,, maya; ") == ["Daniel", "maya"]
    assert soniox.check_voice("maya") == "Maya" and soniox.check_voice("Adiran") is None
    uid = "0B6C1F0E-1234-4abc-9def-000000000001"
    assert soniox.check_voice(uid) == uid

    tok = lambda t, st, spk: {"text": t, "is_final": True, "translation_status": st, "speaker": spk}
    end = {"text": "<end>", "is_final": True}

    async def stt(ws):
        await ws.recv()
        sent = False
        async for msg in ws:
            if msg == "":
                break
            if not sent:
                sent = True
                for batch in (
                        [tok("Chào cháu.", "original", "1"), tok("Cháu", "original", "2"),
                         tok("Hi grandson.", "translation", "1"), tok(" chào ông.", "original", "2"),
                         tok("Hello grandpa.", "translation", "2"), end],
                        [tok("Ăn cơm chưa?", "original", "1"), tok("Have you eaten?", "translation", "1"), end]):
                    await ws.send(json.dumps({"tokens": batch}))
                    await asyncio.sleep(0.4)
        await ws.send(json.dumps({"tokens": [], "finished": True}))

    async def tts(ws):
        while True:
            try:
                cfg = json.loads(await ws.recv())
                while cfg.get("keep_alive"):
                    cfg = json.loads(await ws.recv())
                txt = json.loads(await ws.recv())
            except Exception:
                return
            said.append((cfg["voice"], txt["text"]))
            sid = cfg["stream_id"]
            await ws.send(json.dumps({"stream_id": sid, "audio": base64.b64encode(b"\0" * 480).decode()}))
            await ws.send(json.dumps({"stream_id": sid, "terminated": True}))

    async def audio_in():
        for _ in range(60):
            yield b"\0" * 3200
            await asyncio.sleep(0.02)

    async def run(per_speaker):
        events = []
        async with serve(stt, "127.0.0.1", 0) as s1, serve(tts, "127.0.0.1", 0) as s2:
            soniox.STT_URL = f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"
            soniox.TTS_URL = f"ws://127.0.0.1:{s2.sockets[0].getsockname()[1]}"
            await soniox.speak(audio_in(), lambda k, p: events.append((k, p)), api_key="test-key",
                               src="vi", dst="en", voice="Adrian", diarize=True,
                               live=soniox.Live(voice=True, voice_per_speaker=per_speaker))
        return events

    said = []
    ev = asyncio.run(run(True))
    assert said == [("Adrian", "Hi grandson."), ("Maya", "Hello grandpa."), ("Adrian", "Have you eaten?")], said
    # passed on too, right before the translation it names: the paragraph captions put a late
    # translation under its own speaker by it (captions.Paragraphs)
    text = [(k, p) for k, p in ev if k in ("dst_speaker", "dst")]
    assert text == [("dst_speaker", "1"), ("dst", "Hi grandson."), ("dst_speaker", "2"), ("dst", "Hello grandpa."),
                    ("dst_speaker", "1"), ("dst", "Have you eaten?")], text
    said = []
    asyncio.run(run(False))
    assert {voice for voice, _ in said} == {"Adrian"} and len(said) >= 2, said


def _voice_like(f0: float, seconds: float, rate: int = 16000):
    """A vowel-ish sound at pitch f0: harmonics falling off, a slight vibrato, int16."""
    import numpy as np
    t = np.arange(int(seconds * rate)) / rate
    phase = 2 * np.pi * np.cumsum(f0 * (1 + 0.02 * np.sin(2 * np.pi * 5 * t))) / rate
    x = sum(np.sin(k * phase) / k for k in range(1, 12))
    return (x / np.abs(x).max() * 8000).astype(np.int16)


def test_pitch_gender():
    """A man's voice (~120 Hz) and a woman's (~210 Hz) are told apart; silence is not measured;
    the tape returns audio by Soniox's times, also across the ring's wrap."""
    import numpy as np
    from mt import pitch
    from mt.soniox import Voices

    for f0 in (100, 120, 140, 190, 210, 240):
        hz = pitch.f0_frames(_voice_like(f0, 1.0))
        assert len(hz) > 40 and abs(np.median(hz) - f0) < 8, (f0, np.median(hz) if hz else None)
    assert pitch.f0_frames(np.zeros(16000, dtype=np.int16)) == []
    # rumbling noise (a hall, breath, music) has no period: its autocorrelation peaks on the edge of the
    # range, which once came out as a run of "400 Hz" voice and pushed medians up
    rng = np.random.default_rng(1)
    noise = np.cumsum(rng.standard_normal(16000))
    noise -= np.convolve(noise, np.ones(400) / 400, "same")
    assert pitch.f0_frames((noise / np.abs(noise).max() * 8000).astype(np.int16)) == []

    # a speaker heard long enough is settled: one sentence's pitch no longer overrules the verdict
    g = pitch.Genders(pitch.Tape(keep_s=2.0))
    g.f0["1"] = pitch.deque([115.0] * (pitch.SETTLED_FRAMES - 1), maxlen=pitch.KEEP_FRAMES)
    g.verdict["1"] = "m"
    assert not g.settled("1") and not g.settled("2") and not g.settled(None)
    g.f0["1"].append(115.0)
    assert g.settled("1")
    g.verdict.pop("1")
    assert not g.settled("1")  # frames without a verdict

    tape = pitch.Tape(keep_s=2.0)
    for _ in range(5):  # 3 s through a 2 s ring
        tape.write(np.arange(9600, dtype=np.int16).tobytes())  # 0.6 s each
    assert tape.total == 48000 and len(tape.get(0, 3000)) == 32000  # the oldest second is gone
    assert list(tape.get(2400, 2401)) == list(range(16))  # from sample 38400: the 5th chunk's start

    tape = pitch.Tape()
    man, woman = _voice_like(120, 1.0), _voice_like(210, 1.0)
    tape.write(np.concatenate([man, woman, man]).tobytes())
    g = pitch.Genders(tape)
    for ms in range(0, 1000, 100):  # words 100 ms apart: one stretch, measured as it grows
        g.speech("1", ms, ms + 100)
    g.speech("2", 1000, 1900)  # a new speaker: the first one's words are measured
    g.flush()
    assert (g.gender("1"), g.gender("2")) == ("m", "f"), (g.stats("1"), g.stats("2"))
    assert g.stats("1")["hz"] in range(110, 131) and g.gender(None) is None

    v = Voices("Maya, Daniel, Nina")  # with genders: the chosen list's first of that kind
    assert v.get("1", "m") == "Daniel" and v.get("2", "m") == "Owen" and v.get("3", "f") == "Maya"
    assert v.get("4") == "Nina"  # not known yet: the next free voice
    assert v.get("4", "m") == "Noah"  # known now, and Nina is a woman's voice: moved once
    assert v.get("4", "m") == "Noah" and v.get("1") == "Daniel"
    # one sentence of the other kind under a speaker: a voice of that kind, the same each time,
    # nobody else's; the speaker keeps theirs
    assert v.other_kind("1", "f") == "Nina" == v.other_kind("1", "f") and v.get("1", "m") == "Daniel"
    assert v.other_kind("2", "f") == "Grace"
    # a cloned voice (its ID: gender unknown) the speaker got first is kept once their gender is known
    clone = "3f2a9c1e-7b4d-4e2a-9c1e-7b4d4e2a9c1e"
    v = Voices(f"{clone}, Maya")
    assert v.get("1") == clone and v.get("1", "m") == clone and v.get("1", "f") == clone
    assert v.get("2", "m") == "Daniel"  # a built-in voice of the right kind for a new speaker

    # a sentence's own audio: clear man / woman, else no verdict (the speaker's decides)
    assert pitch.sentence_gender(_voice_like(120, 1.0))[0] == "m"
    g, hz, frames = pitch.sentence_gender(_voice_like(210, 1.0))
    assert g == "f" and abs(hz - 210) < 8 and frames > 40
    assert pitch.sentence_gender(_voice_like(162, 1.0))[0] is None  # in between: e.g. two voices mixed
    assert pitch.sentence_gender(_voice_like(210, 0.1))[0] is None  # a short "Yes.": too little voice
    # a short sentence (~11 frames) decides only when clearly low or high: "Trump sai." at 120 Hz was
    # read in a woman's voice because its speaker had been merged with a woman (2026-11-29)
    assert pitch.sentence_gender(_voice_like(113, 0.25))[0] == "m"
    assert pitch.sentence_gender(_voice_like(210, 0.2))[0] == "f"
    assert pitch.sentence_gender(_voice_like(180, 0.25))[0] is None  # clear enough when long, not when short
    assert pitch.sentence_gender(np.zeros(0, dtype=np.int16)) == (None, None, 0)


def test_voice_by_gender_flow():
    """speak(): each speaker's pitch is measured from the audio sent, their sentences are read in a
    voice of their kind, and every measurement is reported for the log."""
    import base64
    import numpy as np
    from websockets.asyncio.server import serve
    from mt import soniox

    man, woman = _voice_like(115, 1.2), _voice_like(220, 1.2)
    stream = np.concatenate([man, woman, man]).tobytes()  # speaker 1, 2, 1

    def tok(t, st, spk, a=None, b=None):
        d = {"text": t, "is_final": True, "translation_status": st, "speaker": spk}
        if a is not None:
            d |= {"start_ms": a, "end_ms": b}
        return d
    end = {"text": "<end>", "is_final": True}

    async def stt(ws):
        await ws.recv()
        got = 0
        async for msg in ws:
            if msg == "":
                break
            got += len(msg)
            if got >= len(stream) and not sent:
                sent.append(1)
                for batch in (
                        [tok("Chào", "original", "1", 0, 600), tok(" cháu.", "original", "1", 600, 1150),
                         tok("Hi grandson.", "translation", "1"), end],
                        [tok("Cháu", "original", "2", 1200, 1800), tok(" chào ông.", "original", "2", 1800, 2350),
                         tok("Hello grandpa.", "translation", "2"), end],
                        [tok("Ăn", "original", "1", 2400, 3000), tok(" cơm chưa?", "original", "1", 3000, 3550),
                         tok("Have you eaten?", "translation", "1"), end]):
                    await ws.send(json.dumps({"tokens": batch}))
                    await asyncio.sleep(0.3)
        await ws.send(json.dumps({"tokens": [], "finished": True}))

    async def tts(ws):
        while True:
            try:
                cfg = json.loads(await ws.recv())
                while cfg.get("keep_alive"):
                    cfg = json.loads(await ws.recv())
                txt = json.loads(await ws.recv())
            except Exception:
                return
            said.append((cfg["voice"], txt["text"]))
            await ws.send(json.dumps({"stream_id": cfg["stream_id"], "audio": base64.b64encode(b"\0" * 480).decode()}))
            await ws.send(json.dumps({"stream_id": cfg["stream_id"], "terminated": True}))

    async def audio_in():
        for i in range(0, len(stream), 3200):
            yield stream[i:i + 3200]
            await asyncio.sleep(0.002)
        for _ in range(60):  # then quiet while the translations come
            yield b"\0" * 3200
            await asyncio.sleep(0.02)

    async def run():
        async with serve(stt, "127.0.0.1", 0) as s1, serve(tts, "127.0.0.1", 0) as s2:
            soniox.STT_URL = f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"
            soniox.TTS_URL = f"ws://127.0.0.1:{s2.sockets[0].getsockname()[1]}"
            await soniox.speak(audio_in(), lambda k, p: events.append((k, p)), api_key="test-key",
                               src="vi", dst="en", voice="Maya", diarize=True,  # a woman's voice first
                               live=soniox.Live(voice=True, voice_per_speaker=True, voice_by_gender=True))

    said, sent, events = [], [], []
    asyncio.run(run())
    assert said == [("Daniel", "Hi grandson."), ("Maya", "Hello grandpa."), ("Daniel", "Have you eaten?")], said
    logged = [p for k, p in events if k == "pitch"]
    assert logged and {p["speaker"] for p in logged} == {"1", "2"}, logged
    last = {p["speaker"]: p for p in logged}
    assert last["1"]["gender"] == "m" and last["1"]["hz"] < 140, last
    assert last["2"]["gender"] == "f" and last["2"]["hz"] > 190, last
    for spk in ("1", "2"):  # logged again only when the pitch moved PITCH_LOG_STEP_HZ or the verdict changed
        mine = [p for p in logged if p["speaker"] == spk]
        for a, b in zip(mine, mine[1:]):
            assert a["gender"] != b["gender"] or abs(a["hz"] - b["hz"]) >= soniox.PITCH_LOG_STEP_HZ, mine
    # every sentence read: whose it was taken to be, how that was known, the gender then and the voice
    picks = [(p["speaker"], p["gender"], p["voice"], p["by"], p["from"], p["text"])
             for k, p in events if k == "voice_pick"]
    assert picks == [("1", "m", "Daniel", "dst", "sentence", "Hi grandson."),
                     ("2", "f", "Maya", "dst", "sentence", "Hello grandpa."),
                     ("1", "m", "Daniel", "dst", "sentence", "Have you eaten?")], picks


def test_voice_by_sentence_pitch():
    """Soniox files a man and a woman under one speaker, and everything is read only after both have
    spoken (the voice lags the speech): each sentence is still read in a voice of its own original's
    kind, judged by when that original was said. A short reply falls back to the speaker's verdict."""
    import base64
    import numpy as np
    from websockets.asyncio.server import serve
    from mt import soniox

    man, woman = _voice_like(115, 1.2), _voice_like(220, 1.2)
    stream = np.concatenate([man, woman, man, woman[:3200]]).tobytes()  # 0-1.2 s man, 1.2-2.4 woman...

    def tok(t, st, a=None, b=None):
        d = {"text": t, "is_final": True, "translation_status": st, "speaker": "1"}  # all one "speaker"
        if a is not None:
            d |= {"start_ms": a, "end_ms": b}
        return d

    async def stt(ws):
        await ws.recv()
        got = 0
        async for msg in ws:
            if msg == "":
                break
            got += len(msg)
            if got >= len(stream) and not sent:  # nothing before everyone has spoken
                sent.append(1)
                await ws.send(json.dumps({"tokens": [
                    tok("Chào", "original", 0, 600), tok(" cháu.", "original", 600, 1150),
                    tok("Hi grandson.", "translation"),
                    tok("Cháu", "original", 1250, 1800), tok(" chào ông.", "original", 1800, 2350),
                    tok(" Hello", "translation"), tok(" grandpa.", "translation"),
                    tok("Ăn", "original", 2450, 3000), tok(" cơm chưa?", "original", 3000, 3550),
                    tok(" Have you eaten?", "translation"),
                    tok("Dạ.", "original", 3600, 3700), tok(" Yes.", "translation"),
                    {"text": "<end>", "is_final": True}]}))
        await ws.send(json.dumps({"tokens": [], "finished": True}))

    async def tts(ws):
        while True:
            try:
                cfg = json.loads(await ws.recv())
                while cfg.get("keep_alive"):
                    cfg = json.loads(await ws.recv())
                txt = json.loads(await ws.recv())
            except Exception:
                return
            said.append((cfg["voice"], txt["text"]))
            await ws.send(json.dumps({"stream_id": cfg["stream_id"], "audio": base64.b64encode(b"\0" * 480).decode()}))
            await ws.send(json.dumps({"stream_id": cfg["stream_id"], "terminated": True}))

    async def audio_in():
        for i in range(0, len(stream), 3200):
            yield stream[i:i + 3200]
            await asyncio.sleep(0.002)
        for _ in range(60):
            yield b"\0" * 3200
            await asyncio.sleep(0.02)

    async def run():
        async with serve(stt, "127.0.0.1", 0) as s1, serve(tts, "127.0.0.1", 0) as s2:
            soniox.STT_URL = f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"
            soniox.TTS_URL = f"ws://127.0.0.1:{s2.sockets[0].getsockname()[1]}"
            await soniox.speak(audio_in(), lambda k, p: events.append((k, p)), api_key="test-key",
                               src="vi", dst="en", voice="Maya", diarize=True,
                               live=soniox.Live(voice=True, voice_per_speaker=True, voice_by_gender=True))

    said, sent, events = [], [], []
    asyncio.run(run())
    # the speaker as a whole sounds like a man (two of three stretches): Daniel; the woman's sentence
    # gets a woman's voice, the short "Yes." the speaker's
    assert said == [("Daniel", "Hi grandson."), ("Maya", "Hello grandpa."), ("Daniel", "Have you eaten?"),
                    ("Daniel", "Yes.")], said
    picks = [(p["from"], p["gender"], p["hz"] is not None) for k, p in events if k == "voice_pick"]
    assert picks == [("sentence", "m", True), ("sentence", "f", True), ("sentence", "m", True),
                     ("speaker", "m", True)], picks


def test_voice_skips_fillers():
    """The voice does not read out "um", a stammer or a lone "Ừ." (the raw events keep them)."""
    import mock_test
    from websockets.asyncio.server import serve
    from mt import soniox

    tok = lambda t, st: {"text": t, "is_final": True, "translation_status": st}

    async def stt(ws):
        json.loads(await ws.recv())
        async for msg in ws:
            if msg == "":
                break
            if not sent:
                sent.append(1)
                await ws.send(json.dumps({"tokens": [
                    tok("Uh, the the the workload management is next.", "original"),
                    tok("Ờ, việc, việc, việc quản lý tải công việc là tiếp theo.", "translation"),
                    {"text": "<end>", "is_final": True}]}))
                await asyncio.sleep(0.4)
                await ws.send(json.dumps({"tokens": [tok("Mm-hmm.", "original"), tok("Ừm.", "translation"),
                                                     {"text": "<end>", "is_final": True}]}))
                await asyncio.sleep(0.4)  # someone answering "Yeah." while another speaks: not read
                await ws.send(json.dumps({"tokens": [tok("Yeah.", "original"), tok("Ừ.", "translation"),
                                                     {"text": "<end>", "is_final": True}]}))
        await ws.send(json.dumps({"tokens": [], "finished": True}))

    async def audio_in():
        for _ in range(50):
            yield b"\0" * 3200
            await asyncio.sleep(0.02)

    async def run():
        events = []
        async with serve(stt, "127.0.0.1", 0) as s1, serve(mock_test.soniox_tts, "127.0.0.1", 0) as s2:
            soniox.STT_URL = f"ws://127.0.0.1:{s1.sockets[0].getsockname()[1]}"
            soniox.TTS_URL = f"ws://127.0.0.1:{s2.sockets[0].getsockname()[1]}"
            await soniox.speak(audio_in(), lambda k, p: events.append((k, p)), api_key="test-key",
                               src="en", dst="vi", live=soniox.Live(voice=True))
        return events

    sent = []
    mock_test.seen.clear()
    ev = asyncio.run(run())
    assert mock_test.seen["tts_texts"] == ["Việc quản lý tải công việc là tiếp theo."], mock_test.seen
    assert "".join(p for k, p in ev if k == "dst").startswith("Ờ, việc, việc, việc")  # captions: as recognized


def test_echo_guard():
    from mt.echoguard import EchoGuard
    g = EchoGuard()
    t0 = 1000.0
    for i, piece in enumerate((" So I'm", " go", "ing to run all", " three today", " all the way through.")):
        g.heard(piece, now=t0 + i * 0.2)
    g.boundary()
    # recognized a little differently through the speakers: still an echo
    assert g.is_echo("So I'm going to I'm going to run all 3 today all the way through.", now=t0 + 2)
    assert not g.is_echo("Tôi sẽ sửa lỗi này và deploy lên QA trong 30 phút.", now=t0 + 2)  # you
    assert not g.is_echo("I need thirty minutes to fix the bug and deploy it.", now=t0 + 2)
    assert g.is_echo("Through.", now=t0 + 2)       # a short phrase right after the meeting said it
    assert not g.is_echo("Through.", now=t0 + 8)   # ... but not long after
    assert not g.is_echo("So I'm going to run all three today.", now=t0 + 30)  # forgotten after 12 s
    assert not g.is_echo("", now=t0 + 2)
    g.heard("会議を始めます。", now=t0 + 40)  # no spaces: one character is one word
    assert g.is_echo("会議を始めます", now=t0 + 41)


def test_language_hints():
    from mt import soniox
    assert soniox.language_hints("auto", "vi") == ["vi", "en"]
    assert soniox.language_hints("auto", "ja") == ["ja", "en", "vi"]
    assert soniox.language_hints("en", "vi") == ["en", "vi"]


def test_metered():
    import numpy as np
    from mt import session
    levels = []

    async def src():
        for amp in (0, 3000, 30000):
            yield (np.ones(1600, np.int16) * amp).tobytes()
            await asyncio.sleep(0.12)

    async def run():
        return [c async for c in session.metered(src(), levels.append, every_s=0.1)]
    asyncio.run(run())
    assert levels[0] == 0.0 and 0.5 < levels[1] < 0.8 and levels[2] > 0.95, levels


def test_hidden_stream_fallback():
    """Teams call audio is invisible to process loopback while the mixer shows Teams
    playing: switch to the speaker loopback. Real sound or a quiet app: stay put."""
    import numpy as np
    from mt import session

    async def chunks(amp, n=40, tag=b""):
        for _ in range(n):
            yield tag or (np.ones(160, np.int16) * amp).tobytes()
            await asyncio.sleep(0.01)

    async def run(amp, playing):
        out = []
        async for c in session.with_fallback(chunks(amp), lambda: playing,
                                             lambda: chunks(0, 3, tag=b"FALLBACK"), every_s=0.05):
            out.append(c)
        return out

    out = asyncio.run(run(0, True))       # silent capture, app audible -> switch
    assert out[-3:] == [b"FALLBACK"] * 3 and len(out) < 40, len(out)
    assert b"FALLBACK" not in asyncio.run(run(0, False))     # meeting quiet: nothing to fix
    assert b"FALLBACK" not in asyncio.run(run(3000, True))   # capture hears it: fine

    async def run_gain(amp, g):
        out = []
        async for c in session.with_fallback(chunks(amp), lambda: True,
                                             lambda: chunks(0, 3, tag=b"FALLBACK"), every_s=0.05,
                                             gain=lambda: g):
            out.append(c)
        return out
    # a quiet passage (~0.001 raw) of an app we turned down to 25% ("Giọng gốc"): heard, not hidden
    # (2026-11-29: a YouTube video was taken for a hidden stream and the app heard its own voice)
    assert b"FALLBACK" not in asyncio.run(run_gain(33, 4.0))
    assert b"FALLBACK" in asyncio.run(run_gain(0, 4.0))    # really silent: still a hidden stream


def test_cable_relay():
    """"Qua cáp ảo": the original from the cable to the speakers at the app's own level (stereo kept,
    ramped, never into the same cable); the cable's two ends pair up by name; a cable left silent
    while other apps play is said once."""
    import threading
    import numpy as np
    from mt import audio, session
    assert audio.cable_key("CABLE-A Output (VB-Audio Cable A)") == audio.cable_key("CABLE-A Input (VB-Audio Cable A)")
    assert audio.cable_key("CABLE-A Output (VB-Audio Cable A)") != audio.cable_key("CABLE-B Input (VB-Audio Cable B)")
    assert audio.cable_input("CABLE-A Output (VB-Audio Cable A)") == "CABLE-A Input (VB-Audio Cable A)"

    level = {"v": 1.0}
    r = object.__new__(audio.Relay)  # the processing alone, no devices
    r.in_ch, r.out_ch, r.ch, r.rs, r.rate = 2, 2, 2, None, 48000
    r.level_fn, r.g, r.step = (lambda: level["v"]), 1.0, 1.0 / int(audio.Relay.RAMP_S * 48000)
    r.buf, r.lock = np.zeros((0, 2), np.float32), threading.Lock()
    left = np.full(480, 8000, np.int16)
    right = np.full(480, -4000, np.int16)
    for _ in range(20):
        r._heard(np.stack([left, right], 1).tobytes(), 480, None, 0)
    out = np.frombuffer(r._play(None, 480, None, 0)[0], np.int16).reshape(-1, 2)
    assert abs(out[0, 0] - 8000) < 2 and abs(out[0, 1] + 4000) < 2  # stereo kept, full level
    level["v"] = 0.25  # "Giọng gốc" 25%: ramped down, no jump
    out = np.frombuffer(r._play(None, 480, None, 0)[0], np.int16).reshape(-1, 2)
    assert out[0, 0] > 7000 and np.all(np.diff(out[:, 0].astype(int)) <= 0)
    for _ in range(6):
        out = np.frombuffer(r._play(None, 480, None, 0)[0], np.int16).reshape(-1, 2)
    assert abs(out[-1, 0] - 2000) < 2 and abs(out[-1, 1] + 1000) < 2
    assert len(r.buf) <= int(audio.Relay.MAX_LAG_S * 48000)  # a slow output does not drift behind

    async def chunks(n=30):
        for _ in range(n):
            yield bytes(320)
            await asyncio.sleep(0.01)

    async def watch(playing):
        told = []
        async for _ in session.cable_watch(chunks(), lambda: playing, lambda: told.append(1),
                                           every_s=0.02, need=3):
            pass
        return told
    assert asyncio.run(watch(True)) == [1]   # silent cable, something plays elsewhere: said once
    assert asyncio.run(watch(False)) == []   # nothing plays anywhere: nothing to say


def test_app_router():
    """"Qua cáp ảo": the programs that play (and the running meeting apps / browsers, before they play)
    are sent into the cable; what each had before is written to the backup before the change, put
    back on restore(), and after a crash by recover(); a program not running is put back later."""
    from mt import approute
    d = Path(tempfile.mkdtemp())
    outputs = {"chrome.exe": "", "ms-teams.exe": "{speakers}", "spotify.exe": ""}  # per program
    running = {"chrome.exe": [11, 12], "ms-teams.exe": [21], "spotify.exe": [31]}
    names = {pid: exe for exe, pids in running.items() for pid in pids}
    backup_at_change = []
    real = (approute.get_output, approute.set_output, approute.endpoint_id)
    approute.get_output = lambda pid, flow=0: outputs[names[pid]]

    def set_output(pid, dev, flow=0):
        backup_at_change.append((d / "r.json").exists())
        outputs[names[pid]] = dev
    approute.set_output = set_output
    approute.endpoint_id = lambda name, flow=0: "{cable}"
    try:
        r = approute.AppRouter(backup=d / "r.json", own_exe="python.exe")
        r._playing = lambda: {"chrome.exe": [11, 12]}            # only Chrome plays now
        r._pids = lambda exe: list(running.get(exe, []))
        sent = r.route("Hi-Fi Cable Input", also=("ms-teams.exe", "zoom.exe"))  # Zoom is not running
        assert sorted(sent) == ["chrome.exe", "ms-teams.exe"] and all(backup_at_change)
        assert outputs == {"chrome.exe": "{cable}", "ms-teams.exe": "{cable}", "spotify.exe": ""}
        assert r.route("Hi-Fi Cable Input", also=("ms-teams.exe",)) == []  # already sent: nothing again
        # a crash now: the next start puts everything back, Teams to the device it had chosen
        r2 = approute.AppRouter(backup=d / "r.json", own_exe="python.exe")
        r2._pids = r._pids
        r2.recover()
        assert outputs == {"chrome.exe": "", "ms-teams.exe": "{speakers}", "spotify.exe": ""}
        assert not r2.pending() and not (d / "r.json").exists()
        # Chrome closed before we stop: put back the next time it runs
        r.saved = {"chrome.exe": ""}
        outputs["chrome.exe"] = "{cable}"
        del running["chrome.exe"]
        assert r.restore() == [] and r.pending()
        running["chrome.exe"] = [13]
        names[13] = "chrome.exe"
        assert r.restore() == ["chrome.exe"] and outputs["chrome.exe"] == "" and not r.pending()

        # Windows refuses (E_INVALIDARG) a program it has no audio entry for yet (Zalo running, not
        # playing): skipped, the others still sent, and a second start sends them again
        running["zalo.exe"] = [41]
        names[41] = "zalo.exe"

        def get_output(pid, flow=0):
            if names[pid] == "zalo.exe":
                raise OSError("GetPersistedDefaultAudioEndpoint failed: HRESULT 0x80070057")
            return outputs[names[pid]]
        approute.get_output = get_output
        r._playing = lambda: {"chrome.exe": [13]}
        for _run in range(2):  # start, stop, start
            assert r.route("Hi-Fi Cable Input", also=("zalo.exe", "ms-teams.exe")) == ["chrome.exe", "ms-teams.exe"]
            assert outputs["chrome.exe"] == "{cable}" and "zalo.exe" not in r.saved
            assert sorted(r.restore()) == ["chrome.exe", "ms-teams.exe"] and outputs["chrome.exe"] == ""
        # the program playing sound cannot be sent at all: the API does not work here, said once
        r._playing = lambda: {"zalo.exe": [41]}
        try:
            r.route("Hi-Fi Cable Input")
            raise AssertionError("no error")
        except OSError as e:
            assert "0x80070057" in str(e) and not r.pending()
    finally:
        approute.get_output, approute.set_output, approute.endpoint_id = real


def test_relay_follows_default():
    """'cable' with the default device: the original moves to a new Windows default (headphones put
    on after translating started), not to the cable itself; a device PortAudio does not know is said
    once; one that fails to open: back on the old device, not tried again every 2 s."""
    from mt import audio
    real_raise = audio._raise_own
    audio._raise_own = lambda: 0.3  # our mixer level on the new device was 30% (not the real mixer here)
    try:
        _relay_follows_default(audio)
    finally:
        audio._raise_own = real_raise


def _relay_follows_default(audio):
    r = object.__new__(audio.Relay)
    known = {"Speakers (BOYA)": {"name": "Speakers (BOYA)"}, "Headphones (MDR)": {"name": "Headphones (MDR)"},
             "Broken (X)": {"name": "Broken (X)"}}
    now = {"name": "Speakers (BOYA)"}
    opened = []

    def open_out(dst):
        if dst["name"] == "Broken (X)":
            raise OSError("Invalid device")
        opened.append(dst["name"])
    import threading
    r._switch, r._closed = threading.Lock(), False
    r.follow, r.cable, r._unknown = True, "Hi-Fi Cable Output (VB-Audio Hi-Fi Cable)", ""
    r.names, r._dst, r.out = (r.cable, "Speakers (BOYA)"), known["Speakers (BOYA)"], None
    r.default_name = lambda: now["name"]
    r._default_dst = lambda name=None: known.get(name if name is not None else now["name"])
    r._open_out, r._close_out = open_out, lambda: None
    assert r.follow_default() is None  # unchanged
    now["name"] = "Headphones (MDR)"
    assert r.follow_default() == ("moved", "Headphones (MDR)") and r.names[1] == "Headphones (MDR)"
    assert r.raised == 0.3  # Windows keeps our level per device: the new one's is put back too
    assert r.follow_default() is None and opened == ["Headphones (MDR)"]
    now["name"] = "Hi-Fi Cable Input (VB-Audio Hi-Fi Cable)"  # the cable: the sound would go round in it
    assert r.follow_default() is None
    now["name"] = "AirPods (new)"  # connected after the app started
    assert r.follow_default() == ("unknown", "AirPods (new)") and r.follow_default() is None
    now["name"] = "Broken (X)"
    try:
        r.follow_default()
        raise AssertionError("no error")
    except OSError:
        pass
    assert opened[-1] == "Headphones (MDR)" and r.names[1] == "Headphones (MDR)"  # back where it played
    assert r.follow_default() is None  # not tried again
    now["name"] = "Speakers (BOYA)"
    r._closed = True  # closed meanwhile: its output is not opened again
    assert r.follow_default() is None
    r._closed, r.follow = False, False  # a device chosen by name: never moved
    assert r.follow_default() is None and opened[-1] == "Headphones (MDR)"


def test_mixer_levels_on_the_way():
    """'Qua cáp ảo' heard quietly: our own Volume Mixer level (shared by every python.exe run from
    source, kept by Windows per device) is put back to 100% when the cable is played on; a meeting
    app turned down on the cable is said, not changed (Teams' own speaker slider sets it)."""
    from mt import approute, proc_capture, session, volume
    vols = {1: 0.3, 2: 1.0, 3: 0.3, 4: 0.8}  # session -> level
    pids = {1: os.getpid(), 2: os.getpid(), 3: 41536, 4: 777}
    names = {41536: "ms-teams.exe", 777: "chrome.exe", os.getpid(): "python.exe"}
    real = (volume.sessions, volume._sessions, volume._get, volume._set, volume._release,
            proc_capture.processes, approute.endpoint_id)
    volume.sessions = lambda: [(pids[s], s) for s in vols]
    volume._sessions = lambda iid, flow=0, device=None: (
        [(pids[s], s) for s in (3, 4)] if device == "{hifi}" else [])
    volume._get = lambda s: vols[s]
    volume._set = lambda s, v: vols.__setitem__(s, v)
    volume._release = lambda s: None
    proc_capture.processes = lambda: [(pid, 0, n) for pid, n in names.items()]
    approute.endpoint_id = lambda name, flow=0: "{hifi}" if name.startswith("Hi-Fi Cable Input") else "{x}"
    try:
        assert volume.raise_own() == 0.3 and vols[1] == 1.0 and vols[2] == 1.0
        assert vols[3] == 0.3  # another program: never touched
        assert volume.raise_own() is None  # already at 100%
        assert volume.app_levels("{hifi}", {"ms-teams.exe", "chrome.exe"}) == {"ms-teams.exe": 0.3,
                                                                                 "chrome.exe": 0.8}

        class R:
            names = ("Hi-Fi Cable Output (VB-Audio Hi-Fi Cable)", "Headphones")
            raised = 0.3
        notes = session.cable_level_notes(R)
        assert len(notes) == 2 and "30%" in notes[0] and "100%" in notes[0]
        assert "Microsoft Teams" in notes[1] and "30%" in notes[1] and "Teams" in notes[1]
        R.raised = None
        vols[3] = 0.9  # Teams loud enough, Chrome at 80%: nothing to say
        assert session.cable_level_notes(R) == []
    finally:
        (volume.sessions, volume._sessions, volume._get, volume._set, volume._release,
         proc_capture.processes, approute.endpoint_id) = real


def test_mic_router():
    """Nói into a cable: only the meeting apps get its recording end as their input (the app itself and
    a recorder keep the real mic), through the capture side of the per-app setting; moved when the
    cable changes, put back on restore() and after a crash. cable_mic() finds the cable's other end."""
    from mt import approute, proc_capture
    d = Path(tempfile.mkdtemp())
    mics = {"ms-teams.exe": "", "chrome.exe": "{headset}", "obs64.exe": "", "python.exe": ""}
    running = {"ms-teams.exe": [21], "chrome.exe": [11], "obs64.exe": [51], "python.exe": [61]}
    names = {pid: exe for exe, pids in running.items() for pid in pids}
    flows = set()
    real = (approute.get_output, approute.set_output, approute.endpoint_id, approute.endpoints)

    def get_output(pid, flow=0):
        flows.add(flow)
        return mics[names[pid]]

    def set_output(pid, dev, flow=0):
        flows.add(flow)
        mics[names[pid]] = dev
    approute.get_output, approute.set_output = get_output, set_output
    approute.endpoint_id = lambda name, flow=0: "{%s}" % name.split()[0].lower()
    try:
        r = approute.AppRouter(backup=d / "m.json", own_exe="python.exe", flow=approute.E_CAPTURE,
                               only=proc_capture.MEETING_APPS)
        r._playing = lambda: {}  # nobody records yet: the running meeting apps are sent before the call
        r._pids = lambda exe: list(running.get(exe, []))
        sent = r.route("CABLE Output (VB-Audio Virtual Cable)", also=list(running) + ["zoom.exe"])
        assert sorted(sent) == ["chrome.exe", "ms-teams.exe"] and flows == {approute.E_CAPTURE}
        assert mics == {"ms-teams.exe": "{cable}", "chrome.exe": "{cable}", "obs64.exe": "", "python.exe": ""}
        # Nói now plays into another cable: the apps already sent follow, what they had before is kept
        assert r.route("Hi-Fi Cable Output", also=["ms-teams.exe"]) == []
        assert mics["ms-teams.exe"] == mics["chrome.exe"] == "{hi-fi}"
        r2 = approute.AppRouter(backup=d / "m.json", flow=approute.E_CAPTURE)
        r2._pids = r._pids
        r2.recover()  # a crash: the next start gives Chrome its headset back
        assert mics == {"ms-teams.exe": "", "chrome.exe": "{headset}", "obs64.exe": "", "python.exe": ""}
        assert not (d / "m.json").exists()

        approute.endpoints = lambda flow=0: (
            {"Speakers (Realtek)": "s", "Hi-Fi Cable Input (VB-Audio Hi-Fi Cable)": "h",
             "CABLE Input (VB-Audio Virtual Cable)": "c"} if flow == approute.E_RENDER else
            {"Microphone (Realtek)": "m", "Hi-Fi Cable Output (VB-Audio Hi-Fi Cable)": "H",
             "CABLE Output (VB-Audio Virtual Cable)": "C"})
        assert approute.cable_mic("CABLE Input") == "CABLE Output (VB-Audio Virtual Cable)"
        assert approute.cable_mic("Hi-Fi Cable Input") == "Hi-Fi Cable Output (VB-Audio Hi-Fi Cable)"
        try:
            approute.cable_mic("VoiceMeeter Input")
            raise AssertionError("no error")
        except OSError:
            pass
    finally:
        approute.get_output, approute.set_output, approute.endpoint_id, approute.endpoints = real


def test_mixer_peaks():
    """volume.peaks() sees an app playing (real Windows mixer)."""
    import subprocess
    import time as _t
    from mt import volume
    code = ("import numpy as np, pyaudiowpatch as pa; p=pa.PyAudio(); "
            "s=p.open(format=pa.paInt16,channels=1,rate=16000,output=True); "
            "s.write((np.sin(np.arange(16000*3)*0.17)*8000).astype(np.int16).tobytes())")
    child = subprocess.Popen([sys.executable, "-c", code])
    from mt.proc_capture import processes

    def tree():  # the venv launcher runs the real python as a child
        procs, out = processes(), {child.pid}
        for _ in range(3):
            out |= {pid for pid, ppid, _ in procs if ppid in out}
        return out
    try:
        best = 0.0
        # the child plays for 3 s once it has started, however long a busy machine takes to start it
        while best <= 0.05 and child.poll() is None:
            _t.sleep(0.1)
            p = volume.peaks()
            best = max([best] + [v for pid, v in p.items() if pid in tree()])
        assert best > 0.05, best
    finally:
        child.wait(10)


def test_echo_cancel():
    """Our voice in the speaker loopback (delayed by an unknown, fractional amount,
    resampled, quieter) is subtracted; the meeting talking at the same time stays."""
    import numpy as np
    import soxr
    from mt import echo
    rng = np.random.default_rng(1)
    R, DEV = 16000, 48000
    secs = 4.0

    def speechy(n, seed):  # noise bursts shaped like syllables
        g = np.random.default_rng(seed)
        env = np.repeat(g.random(n // 1600 + 1) > 0.3, 1600)[:n] * np.sin(np.pi * (np.arange(n) % 1600) / 1600)
        return (g.standard_normal(n) * env * 6000).astype(np.float32)

    voice_dev = speechy(int(secs * DEV), 2)                       # what the player writes (48 kHz)
    voice16 = soxr.resample(voice_dev, DEV, R)
    delay = 0.1503                                               # device latency, not a whole sample
    t = np.arange(len(voice16)) / R
    heard_voice = 0.8 * np.interp(t - delay, t, voice16, left=0.0)
    meeting = speechy(len(voice16), 3) * 0.7
    capture = heard_voice + meeting + rng.standard_normal(len(voice16)) * 3
    ref = echo.Reference()
    out = []
    clock, real_time = _Clock(), echo.time

    async def source():
        step = R // 10
        t0 = clock.now
        for k, i in enumerate(range(0, len(capture) - step + 1, step)):
            ref.add(voice_dev[i * 3:(i + step) * 3].astype(np.int16), DEV)  # player writes now
            clock.now = t0 + (k + 1) * 0.1  # device clock pace
            yield np.clip(capture[i:i + step], -32768, 32767).astype(np.int16).tobytes()

    async def run():
        async for c in echo.cancel_echo(source(), ref):
            out.append(c)
    echo.time = clock
    try:
        asyncio.run(run())
    finally:
        echo.time = real_time
    y = np.concatenate([np.frombuffer(c, np.int16) for c in out]).astype(np.float64)
    half = slice(len(y) // 2, len(y))  # after the filter has settled
    left = y[half] - meeting[:len(y)][half]
    db = lambda a: 10 * np.log10(np.mean(a ** 2) + 1e-9)  # noqa: E731
    removed = db(heard_voice[:len(y)][half]) - db(left)
    assert removed > 25, removed
    assert abs(db(y[half]) - db(meeting[:len(y)][half])) < 1.0  # the meeting is untouched


def test_timed_tests_ignore_the_machine():
    """The tests of timed behaviour keep their verdict on a machine that stalls: its clock has moved on by a
    second at every reading, and its sleeps take 30 ms longer than asked."""
    from mt import audio, echo, proc_capture
    real = time

    class Stalling:  # in place of `time` for these tests and the modules they check, not for the process
        late = 0.0

        def monotonic(self):
            self.late += 1.0
            return real.monotonic() + self.late

        def sleep(self, s):
            real.sleep(s + 0.03)

        def __getattr__(self, name):
            return getattr(real, name)
    names = globals()
    try:
        names["time"] = audio.time = echo.time = proc_capture.time = Stalling()
        _passthrough_gate()
        test_echo_cancel()
        test_process_capture_keeps_up()
    finally:
        names["time"] = audio.time = echo.time = proc_capture.time = real


def test_finalize_on_pause():
    """A short pause after speech closes the phrase once (Soniox then translates it
    at once); silence before any speech, or a longer pause, sends nothing more."""
    import numpy as np
    from mt import session, soniox
    loud = (np.ones(1600, np.int16) * 3000).tobytes()
    quiet = bytes(3200)

    async def src():
        for c in [quiet] * 5 + [loud] * 5 + [quiet] * 8 + [loud] * 2 + [quiet] * 2:
            yield c

    async def run():
        return [c async for c in session.finalize_on_pause(src(), pause_s=0.3)]
    out = asyncio.run(run())
    marks = [i for i, c in enumerate(out) if c is soniox.FINALIZE]
    assert marks == [13], marks  # 3 quiet chunks (0.3 s) after the first speech; the 2nd pause is too short
    assert len([c for c in out if c is not soniox.FINALIZE]) == 22  # audio itself passes untouched


def test_typer():
    """Word-by-word reveal of one stream: words on screen never change or disappear."""
    from mt.captions import Captions
    from mt.overlay import Typer
    ty = Typer()
    line1 = "một hai ba"
    ty.sync(3)
    assert ty.show(line1, 0) == ""  # nothing on screen until time passes
    t0 = time.monotonic()
    while ty.pending() and time.monotonic() - t0 < 2:
        ty.advance()
        time.sleep(0.02)
    assert ty.show(line1, 0) == line1
    time.sleep(0.5)  # a long pause: the clock of the last step is stale now
    line2 = "bốn năm sáu bảy tám chín mười mười một"
    ty.sync(3 + 9)
    assert ty.show(line2, 3) == ""  # a new line starts from its first word
    ty.advance()  # first step only starts the clock
    ty.advance()
    assert ty.n - 3 < 3, ty.n  # not the whole line in one go
    ty.sync(12, False)
    assert ty.show(line2, 3) == line2  # typewriter off: all at once
    # a sentence moving from the live line into the history keeps the words already shown
    c, ty = Captions(), Typer()
    c.feed("dst", "Một hai ba.")  # still live: waits for the space that confirms the end
    ty.sync(c.total("dst"))
    ty.n = 3
    shown = lambda: [ty.show(l.dst, l.dst_at) for l in c.lines(3, partials=False)]  # noqa: E731
    assert shown() == ["Một hai ba."] and c.lines(3)[-1].live
    c.feed("dst", " Bốn năm")  # "Một hai ba." moves into the history, "Bốn năm" is live
    ty.sync(c.total("dst"))
    assert not c.lines(3)[0].live and shown() == ["Một hai ba.", ""], shown()  # nothing typed again
    ty.n += 1
    assert shown() == ["Một hai ba.", "Bốn"], shown()
    c.feed("dst", ".")
    # drafts are not shown: they would be rewritten
    c.feed("dst_partial", " sáu bảy")
    assert [l.dst for l in c.lines(3, partials=False)][-1] == "Bốn năm." and c.hearing()
    assert c.lines(3)[-1].dst == "Bốn năm. sáu bảy"  # with drafts (transcript, console)
    assert c.total("dst") == 5


def test_no_translation():
    """translate=False: no translation request is sent, recognized speech becomes the caption."""
    from websockets.asyncio.server import serve
    from mt import soniox
    from mt.captions import Captions
    seen_cfg, sent = {}, []
    TT = [{"source": "rent roll", "target": "rent roll"}]

    async def stt(ws):
        seen_cfg.update(json.loads(await ws.recv()))
        async for msg in ws:
            if msg == "":
                break
            if not sent:
                sent.append(1)
                await ws.send(json.dumps({"tokens": [
                    {"text": "Hello", "is_final": True, "language": "en"},
                    {"text": " world.", "is_final": True, "language": "en"},
                    {"text": " And", "is_final": False, "language": "en"},
                    {"text": "<end>", "is_final": True}]}))
        await ws.send(json.dumps({"tokens": [], "finished": True}))

    async def silence():
        for _ in range(10):
            yield b"\0" * 3200
            await asyncio.sleep(0.02)

    async def run(translate):
        events = []
        async with serve(stt, "127.0.0.1", 0) as srv:
            soniox.STT_URL = f"ws://127.0.0.1:{srv.sockets[0].getsockname()[1]}"
            await soniox.translate(silence(), lambda k, p: events.append((k, p)), api_key="k", src="auto",
                                   dst="vi", translate=translate, translation_terms=TT)
        return events
    ev = asyncio.run(run(False))
    assert "translation" not in seen_cfg, seen_cfg  # nothing to bill for translation
    assert "context" not in seen_cfg  # translation terms are not sent without translation
    assert "".join(p for k, p in ev if k == "same") == "Hello world."
    assert ("dst_partial", " And") in ev and not [1 for k, _ in ev if k in ("src", "dst")], ev
    c = Captions()
    for k, p in ev:
        c.feed(k, p)
    assert [(l.src, l.dst) for l in c.lines(2)] == [("", "Hello world.")], c.lines(2)
    seen_cfg.clear()
    sent.clear()
    asyncio.run(run(True))
    assert seen_cfg["translation"] == {"type": "one_way", "target_language": "vi"}  # default unchanged
    assert seen_cfg["context"] == {"translation_terms": TT}, seen_cfg.get("context")


def test_recorded_wav(tmp_path=None):
    """The recording holds exactly the audio sent to Soniox; finalize marks are not audio."""
    import tempfile
    import wave
    from mt import session, soniox
    tmp = Path(tmp_path or tempfile.mkdtemp())
    path = str(tmp / "rec.wav")
    pcm = [bytes([i]) * 640 for i in range(1, 4)]

    async def src():
        for chunk in (pcm[0], soniox.FINALIZE, pcm[1], b"", pcm[2]):
            yield chunk

    async def run():
        return [x async for x in session.recorded(src(), path)]
    out = asyncio.run(run())
    assert out.count(soniox.FINALIZE) == 1 and pcm[2] in out  # stream passes untouched
    with wave.open(path, "rb") as w:
        assert (w.getnchannels(), w.getsampwidth(), w.getframerate()) == (1, 2, soniox.IN_RATE)
        assert w.readframes(w.getnframes()) == b"".join(pcm)
    # an unwritable path only warns; translation audio still flows
    warns = []

    async def run_bad():
        return [x async for x in session.recorded(src(), str(tmp / "no" / "such" / "x.wav"), warns.append)]
    assert len(asyncio.run(run_bad())) == 5 and warns


def test_voice_recording():
    """The translated voice is saved as the player plays it, on the clock of the run: the pauses
    between sentences are silence, and the file lasts until the direction stops."""
    import tempfile
    import wave
    import numpy as np
    from mt import audio, session
    tmp = Path(tempfile.mkdtemp())
    path = str(tmp / "listen-voice.wav")
    now = [100.0]
    rec = session.VoiceRecorder(path, 24000, clock=lambda: now[0])
    tone = (np.ones(24000 // 2) * 1000).astype(np.int16).tobytes()  # 0.5 s at the TTS rate
    rec.write(tone)  # spoken at once
    now[0] += 0.3
    rec.write(tone)  # back to back (the device buffer runs ahead of the clock): no silence between
    now[0] += 2.7    # a pause: the next sentence starts 3 s into the run
    rec.write(tone)
    now[0] += 1.0
    rec.close()      # stopped 4 s into the run
    rec.write(tone)  # the player's thread after close: ignored
    with wave.open(path, "rb") as w:
        assert (w.getnchannels(), w.getsampwidth(), w.getframerate()) == (1, 2, 16000)
        x = np.frombuffer(w.readframes(w.getnframes()), dtype=np.int16)
    sec = lambda a, b: x[int(a * 16000):int(b * 16000)]  # noqa: E731
    assert abs(len(x) - 4 * 16000) <= 160, len(x) / 16000
    assert np.abs(sec(0.05, 0.95)).min() > 500       # the first two sentences, one after the other
    assert np.abs(sec(1.05, 2.95)).max() == 0        # the pause
    assert np.abs(sec(3.05, 3.45)).min() > 500       # the third sentence where it was said
    assert np.abs(sec(3.55, 4.0)).max() == 0         # quiet until the end of the run

    # the player hands over what it plays, at the device's rate, before the volume setting
    got = []

    class Rec:
        def write(self, pcm): got.append(np.frombuffer(pcm, np.int16))

    p = _mix_player(rate=48000)
    p.gain, p.recorder = 0.0, Rec()  # volume 0: the device hears nothing, the recording has the voice
    p.rs = audio.Resampler(24000, 1, 48000)
    p._play(tone)
    assert abs(sum(len(g) for g in got) - 24000) <= 1000 and np.concatenate(got)[1000:20000].min() > 900
    assert not np.concatenate(p.out).any()
    # two voices at once: recorded mixed (mono: the mean of left and right), the older one ducked
    got.clear()
    p = _mix_player()
    p.gain, p.recorder = 0.0, Rec()
    for k, v, s in ((0, 1000, 1.0), (1, 2000, 0.5)):
        p.start_sentence(k)
        p.write((np.ones(int(16000 * s), np.int16) * v).tobytes(), k)
        p.end_sentence(k)
    p.q.put(None)
    p._run()
    rec = np.concatenate(got)
    (lg, rg), duck = audio.Player.PAN[0], audio.Player.DUCK
    left, right = 1000 * duck * lg + 2000 * audio.Player.PAN[1][0], 1000 * duck * rg + 2000 * audio.Player.PAN[1][1]
    assert len(rec) == 16000 and abs(int(rec[4000]) - (left + right) / 2) <= 2, (rec[4000], left, right)

    # a session with a voice: the recorder is given to its player and closed when the direction stops
    played, made = [], []

    class FakePlayer:
        recorder = echo_ref = None
        in_rate, name, gain, max_speed = 24000, "CABLE Input (fake)", 1.0, 1.0

        def __init__(self, spec, **kw): made.append(self)
        def write(self, pcm, track=0):
            played.append(pcm)
            if self.recorder is not None:
                self.recorder.write(pcm)
        def start_sentence(self, track=0): pass
        def end_sentence(self, track=0): pass
        def active(self): return False
        def close(self, wait=True): pass

    async def fake_capture(kind, spec, rate, chunk_ms=100):
        for _ in range(5):
            yield b"\0" * 3200
            await asyncio.sleep(0.01)

    async def fake_speak(source, emit, **kw):
        emit("audio", tone)
        async for _ in source:
            pass

    from mt import soniox
    saved = audio.Player, audio.capture, soniox.speak
    audio.Player, audio.capture, soniox.speak = FakePlayer, fake_capture, fake_speak
    try:
        events, done = [], threading.Event()

        def on_event(d, k, p):
            events.append((d, k, p))
            if k == "stopped":
                done.set()
        s = session.Session("test-key", on_event)
        vpath = str(tmp / "speak-voice.wav")
        s.start("speak", session.Plan(src="vi", dst="en", capture="mic", device=None, voice_out="CABLE Input",
                                      voice_record_path=vpath))
        assert done.wait(10), events
        s.shutdown()
    finally:
        audio.Player, audio.capture, soniox.speak = saved
    assert len(made) == 1 and played == [tone] and made[0].recorder is not None, events
    with wave.open(vpath, "rb") as w:  # closed: the header holds the real length
        assert w.getframerate() == 16000 and w.getnframes() >= 8000, w.getnframes()

    # an unwritable path only warns
    warns = []
    bad = session.VoiceRecorder(str(tmp / "no" / "such" / "x.wav"), 24000, warns.append)
    bad.write(tone)
    bad.close()
    assert warns


def test_diagnostics_switches():
    """Finalize requests are reported for the raw log; translation terms reach Soniox's context."""
    import app as app_mod
    from mt import session, soniox
    assert app_mod.parse_translation_terms("rent roll, cap rate = tỷ suất vốn hoá;  , T12") == [
        {"source": "rent roll", "target": "rent roll"},  # bare term: kept untranslated
        {"source": "cap rate", "target": "tỷ suất vốn hoá"},
        {"source": "T12", "target": "T12"}]
    assert app_mod.parse_translation_terms("") == []
    # the provider is named in logs, generic in the app's UI
    try:
        soniox._check({"error_code": 401, "error_type": "unauthenticated", "error_message": "bad key"}, "STT")
    except RuntimeError as e:
        raw = str(e)
    assert raw.startswith("Soniox STT 401"), raw  # what the raw log / stderr keep
    shown = app_mod.ui_text(raw)
    assert "soniox" not in shown.lower() and shown.startswith("Dịch vụ dịch (nhận dạng) 401"), shown
    assert "soniox" not in app_mod.ui_text("connect to wss://stt-rt.soniox.com/x failed").lower()

    async def src():
        for chunk in (b"a", soniox.FINALIZE, b"b", soniox.FINALIZE):
            yield chunk

    marks = []

    async def run():
        return [x async for x in session.mark_finalize(src(), lambda: marks.append(1))]
    out = asyncio.run(run())
    assert len(marks) == 2 and out.count(soniox.FINALIZE) == 2 and b"a" in out  # audio passes untouched


def test_gui_smoke():
    tmp = tempfile.mkdtemp()
    os.environ["APPDATA"] = tmp
    from mt import settings
    s = settings.Settings()
    s.hotkeys = False  # do not grab global hotkeys from a test
    s.transcript_dir = str(Path(tmp) / "tr")
    settings.save(s)
    import app as app_mod
    from mt import winutil

    class FakePassthrough:  # your own voice into the cable, without real devices
        opened, closed = [], []

        def __init__(self, mic, out, off, own=None):
            self.args, self.own = (mic, out, off()), own
            FakePassthrough.opened.append(self)

        def close(self):
            FakePassthrough.closed.append(self)
    real_passthrough = app_mod.audio.Passthrough
    app_mod.audio.Passthrough = FakePassthrough
    # the real keyboard (Ctrl held by another test's simulated copy, or by you) must not grab the captions
    winutil.vk_down = lambda vk: False
    a = app_mod.App()

    def settle(cond, timeout=3.0):
        t0 = time.time()
        while time.time() - t0 < timeout:
            a.root.update()
            if cond():
                return True
            time.sleep(0.02)
        return False
    try:
        a.root.update()
        # not translating your voice yet: the meeting (listening to the cable) hears you as you are
        assert settle(lambda: a._idle_voice is not None), "own voice goes to the cable while not started"
        assert a._idle_voice.args == (None, "CABLE Input", False)
        assert a._idle_voice.own is a.own_voice  # your own-voice settings apply here too
        for enabled, mode in ((True, "always"), (True, "key"), (True, "real"), (False, "always")):
            a.cfg.speak.enabled, a.cfg.speak.mode = enabled, mode
            a.redraw_state()  # the status next to the switch says only on/off, never "giọng thật"
            assert "giọng thật" not in a.dot_speak.cget("text"), (enabled, mode)
        a.cfg.speak.enabled, a.cfg.speak.mode = True, "always"
        a.cfg.speak.voice_out = "Speakers (Realtek)"  # real speakers: never echo your voice in the room
        assert settle(lambda: a._idle_voice is None)
        a.cfg.speak.voice_out = "CABLE Input"
        assert settle(lambda: a._idle_voice is not None)
        first = a._idle_voice
        a.active, a.cfg.speak.enabled, a.state["speak"] = True, True, "starting"  # speak takes over
        assert settle(lambda: a._idle_voice is None) and first in FakePassthrough.closed
        a.state["speak"] = "off"  # it stopped (or failed): back to your own voice
        assert settle(lambda: a._idle_voice is not None)
        a.cfg.speak.enabled = False  # "Nói" switched off while running: your own voice as well
        assert settle(lambda: a._idle_voice is not None and a._idle_target is not None)
        a.active = False
        sw = a.root.winfo_screenwidth()  # first position: against the right edge of the screen
        assert sw - (a.root.winfo_x() + a.root.winfo_width()) < 60 and a.root.winfo_x() > sw // 3, (a.root.winfo_x(), a.root.winfo_width(), sw)
        ov = a.overlays["listen"]
        assert a.cfg.listen_overlay.typewriter  # default: words appear one by one
        a.set_overlay("listen", "typewriter", False)  # the checks below read the whole text at once
        assert not ov.shown  # nothing to show yet
        for k, p in (("src", "Good morning."), ("dst", "Chào buổi sáng."), ("endpoint", "")):
            a.on_event("listen", k, p)
        ov.tick()  # what the app's poll does: draws what came
        a.root.update()
        assert ov.shown and "Chào buổi sáng." in ov.text.get("1.0", "end")
        # bilingual (default for listen): the original sits above, in the smaller "src" style
        assert a.cfg.listen_overlay.show_source
        assert ov.text.get("1.0", "end").index("Good morning.") < ov.text.get("1.0", "end").index("Chào buổi sáng.")
        assert "src" in ov.text.tag_names("1.0")
        a.set_bilingual("listen", False)
        ov.tick()  # what the app's poll does: draws what came
        a.root.update()
        assert "Good morning." not in ov.text.get("1.0", "end")
        # lines layout (default): the box is exactly `rows` rows tall, the rows setting follows
        assert a.cfg.listen_overlay.layout == "lines"
        a.set_overlay("listen", "rows", 3)
        h3 = a.cfg.listen_overlay.h
        a.set_overlay("listen", "rows", 5)
        assert a.cfg.listen_overlay.h > h3 and a.v_rows_listen.get() == 5
        spins = a._layout_spins["listen"]
        assert str(spins["rows"].cget("state")) == "normal" and str(spins["history"].cget("state")) == "disabled"
        a.set_overlay("listen", "rows", 2)  # a box too short for 3 sentences
        h_lines = a.cfg.listen_overlay.h
        a.set_overlay("listen", "layout", "sentences")  # the sentence checks below
        # back to sentences: the box holds the kept sentences again; only "Giữ câu trước" applies
        assert a.cfg.listen_overlay.h > h_lines, (a.cfg.listen_overlay.h, h_lines)
        assert str(spins["rows"].cget("state")) == "disabled" and str(spins["history"].cget("state")) == "normal"
        h0 = a.cfg.listen_overlay.h
        a.set_bilingual("listen", True)
        a.set_overlay("listen", "history", 4)
        assert a.cfg.listen_overlay.h > h0  # the box grew to fit 4 kept bilingual pairs + the live one
        a.set_bilingual("listen", False)
        h1 = a.cfg.listen_overlay.h
        a.set_overlay("listen", "history", 8)
        assert a.cfg.listen_overlay.h > h1  # more kept sentences grow the box even when not bilingual
        a.set_overlay("listen", "history", 4)
        a.set_bilingual("listen", True)
        if winutil.IS_WIN:
            assert winutil.is_click_through(ov.win)  # locked: clicks go to the meeting app
        # typewriter: a new translation appears word by word, then complete
        a.set_overlay("listen", "typewriter", True)
        a.on_event("listen", "src", "One two three four five six seven eight. ")
        a.on_event("listen", "dst", "Một hai ba bốn năm sáu bảy tám.")
        a.on_event("listen", "endpoint", "")
        ov.tick()  # what the app's poll does: draws what came
        a.root.update()
        txt = lambda: ov.text.get("1.0", "end")  # noqa: E731
        assert "tám" not in txt(), txt()  # not all there at once
        t0 = time.monotonic()
        while "tám" not in txt() and time.monotonic() - t0 < 3:
            time.sleep(0.03)
            ov.tick()
            ov.tick()  # what the app's poll does: draws what came
            a.root.update()
        assert "Một hai ba bốn năm sáu bảy tám." in txt(), txt()
        # the next original arrives together with the completed translation: it must still type out
        a.on_event("listen", "src", "Nine ten eleven twelve thirteen fourteen fifteen sixteen. ")
        a.on_event("listen", "dst", "Chín mười mười một mười hai mười ba mười bốn mười lăm mười sáu.")
        a.on_event("listen", "src", "Seventeen eigh")  # next sentence starts: the line above is no longer the last
        ov.tick()  # what the app's poll does: draws what came
        a.root.update()
        assert "mười sáu" not in txt(), txt()
        t0 = time.monotonic()
        seen_partial = False
        while "mười sáu" not in txt() and time.monotonic() - t0 < 4:
            seen_partial = seen_partial or "Chín" in txt()
            time.sleep(0.05)
            ov.tick()
            ov.tick()  # what the app's poll does: draws what came
            a.root.update()
        assert seen_partial and "mười sáu" in txt(), txt()
        assert time.monotonic() - t0 > 0.5  # visibly typed, not flashed
        a.set_overlay("listen", "typewriter", False)
        a.toggle_edit()
        ov.tick()  # what the app's poll does: draws what came
        a.root.update()
        assert a.overlays["speak"].shown  # edit mode shows both, even empty
        if winutil.IS_WIN:
            assert not winutil.is_click_through(ov.win)
        a.toggle_edit()
        a.set_dir("listen", "captions", False)
        ov.tick()  # what the app's poll does: draws what came
        a.root.update()
        assert not ov.shown
        a.set_overlay("speak", "preset", "top")
        # each direction reads at its own speed; the hotkey changes only the voice you hear (Nghe)
        a.bump_speed(0.05)
        assert abs(a.live["listen"].tts_speed - 1.15) < 1e-9 and abs(a.v_speed["listen"].get() - 1.15) < 1e-9
        assert abs(a.live["speak"].tts_speed - 1.1) < 1e-9
        a.set_speed("speak", 0.9)
        assert a.cfg.speak_tts_speed == 0.9 and a.live["speak"].tts_speed == 0.9 and a.cfg.tts_speed == 1.15
        # a voice for each direction: the speak box changes only what the meeting hears
        a.v_voice_name.set("Maya")
        a.set_voice_name("listen")
        a.v_speak_voice_name.set("0b6c1f0e-1234-4abc-9def-000000000001")  # a cloned voice ID
        a.set_voice_name("speak")
        assert a.plan("listen").voice_name == "Maya"
        assert a.plan("speak").voice_name == "0b6c1f0e-1234-4abc-9def-000000000001"
        a.v_voice_name.set("daniel, Adiran")  # a typo: refused, nothing saved
        a.set_voice_name("listen")
        assert a.cfg.voice_name == "Maya" and "Adiran" in a.status.cget("text")
        a.v_voice_name.set("daniel, adrian")  # a list for the meeting's speakers, names tidied
        a.set_voice_name("listen")
        assert a.cfg.voice_name == "Daniel, Adrian" == a.plan("listen").voice_name
        a.v_speak_voice_name.set("Maya, Owen")  # your own voice: one only
        a.set_voice_name("speak")
        assert a.cfg.speak_voice_name.startswith("0b6c1f0e")
        a.cfg.voice_name = "Daniel, Adiran"  # saved by the version before the check
        assert a.plan("listen").voice_name == "Daniel"
        assert "Adiran" in a.status.cget("text") and "Daniel" in a.status.cget("text")  # and said so
        a.cfg.voice_name = "Daniel, Adrian"
        a.v_per_speaker.set(True)  # many voices for the meeting, never for your own
        a.set_voice_per_speaker()
        assert a.live["listen"].voice_per_speaker and not a.live["speak"].voice_per_speaker
        a.v_per_speaker.set(False)
        a.set_voice_per_speaker()
        assert not a.live["listen"].voice_per_speaker
        assert not a.sw_by_gender.enabled  # no voice per speaker: man/woman would do nothing
        a.v_per_speaker.set(True)
        a.set_voice_per_speaker()
        a.set_dir("listen", "voice", True)  # no translated voice, no voices to choose between
        a.set_dir("listen", "translate", False)
        assert not (a.sw_per_speaker.enabled or a.sw_by_gender.enabled or a.sw_overlap.enabled)
        a.set_dir("listen", "translate", True)
        assert a.sw_per_speaker.enabled and a.sw_overlap.enabled and a.sw_by_gender.enabled
        a.on_event("listen", "pitch", {"speaker": "9", "hz": 100, "frames": 30, "gender": "m", "voice": "Owen"})
        assert not list(a.raw_log_dir().glob("pitch-*.log"))  # not choosing by gender: nothing logged
        a.v_by_gender.set(True)  # man/woman by pitch: the meeting only
        a.set_voice_by_gender()
        assert a.live["listen"].voice_by_gender and not a.live["speak"].voice_by_gender
        # every pitch measurement: a line in logs/pitch-*.log, debug log or not; old files pruned
        a.raw_log_dir().mkdir(parents=True, exist_ok=True)
        for i in range(app_mod.PITCH_LOGS_KEPT + 3):
            (a.raw_log_dir() / f"pitch-20200101-0000{i:02d}.log").write_text("old", encoding="utf-8")
        a.on_event("listen", "pitch", {"speaker": "2", "hz": 212, "frames": 85, "gender": "f", "voice": "Maya"})
        assert len(list(a.raw_log_dir().glob("pitch-*.log"))) == app_mod.PITCH_LOGS_KEPT
        a.on_event("listen", "pitch", {"speaker": "1", "hz": None, "frames": 0, "gender": None, "voice": None})
        a.on_event("listen", "voice_pick", {"speaker": "2", "gender": "f", "voice": "Maya", "by": "dst",
                                            "hz": 214, "frames": 63, "from": "sentence",
                                            "text": "Hello  grandpa,\nhow are you today? " * 5})
        a.on_event("listen", "voice_pick", {"speaker": None, "gender": None, "voice": "Adrian", "by": "src",
                                            "hz": None, "frames": 0, "from": "speaker", "text": "Hi."})
        log = sorted(a.raw_log_dir().glob("pitch-*.log"))[-1].read_text(encoding="utf-8").splitlines()
        assert log[0].startswith("# đo") and "160 Hz" in log[0] and log[1].startswith("# câu"), log
        assert " đo " in log[2] and "Người 2" in log[2] and "212 Hz" in log[2] and "nữ" in log[2], log
        assert "Maya" in log[2] and "Người 1" in log[3] and "chưa rõ" in log[3], log
        assert " câu " in log[4] and "Người 2 (nhãn theo bản dịch)" in log[4] and "giọng Maya" in log[4], log
        assert "nữ theo câu (câu 214 Hz/63 khung)" in log[4], log
        assert "“Hello grandpa, how are you" in log[4] and log[4].endswith("…”"), log  # one line, cut short
        assert "Người ? (nhãn theo câu gốc)  chưa rõ theo người nói (câu không đo được)" in log[5], log
        assert "giọng Adrian" in log[5], log
        assert len(log) == 6, log
        a._close_pitch_log()
        assert a._pitch_file is None
        a.cfg.voice_by_gender = False
        a.live["listen"].voice_by_gender = False
        # Ctrl+Alt+V: to your own voice and back to the translating mode used before
        assert not a.vars_speak.get("voice"), "speak has no voice switch: the mode decides"
        a.set_dir("speak", "mode", "key")
        a.toggle_real_voice()
        assert a.cfg.speak.mode == "real" and a.v_mode.get() == app_mod.SPEAK_MODE_LABELS["real"]
        assert a.live["speak"].voice is True and a.plan("speak").own_voice
        a.toggle_real_voice()
        assert a.cfg.speak.mode == "key" and a.v_mode.get() == app_mod.SPEAK_MODE_LABELS["key"]
        a.v_mode.set(app_mod.SPEAK_MODE_LABELS["always"])  # picked in the box: also remembered
        a.mode_box.event_generate("<<ComboboxSelected>>")
        a.toggle_real_voice()
        a.toggle_real_voice()
        assert a.cfg.speak.mode == "always" and a.v_mode.get() == app_mod.SPEAK_MODE_LABELS["always"]
        # language keys: Ctrl+Alt+1/2/3 each translate your words into their own language
        shown = []
        real_show = a.toast.show
        a.toast.show = lambda kind, text: shown.append((kind, text))
        a.set_dir("speak", "dst", "en")
        a.set_quick_lang(0, "en")
        a.set_quick_lang(1, "")
        a.pick_speak_lang(1)
        assert a.cfg.speak.dst == "en" and shown[-1][0] == "error" and "Ctrl+Alt+2" in shown[-1][1], shown
        a.v_quick_langs[1].set(app_mod.LANG_NAMES["ko"])
        a.set_quick_lang(1, "ko")
        a.pick_speak_lang(1)
        assert a.cfg.speak.dst == "ko" and shown[-1][0] == "ok", shown
        assert a.v_speak_dst.get() == app_mod.lang_label("ko") and a.plan("speak").dst == "ko"
        a.pick_speak_lang(1)  # again: stays, and says so
        assert a.cfg.speak.dst == "ko" and "đang được dịch" in shown[-1][1], shown
        a.pick_speak_lang(0)
        assert a.cfg.speak.dst == "en" and a.cfg.speak.quick_langs[:2] == ["en", "ko"]
        assert a.lang_fields["lang1_hotkey"].cget("text") == "Ctrl+Alt+1"
        assert a.hotkey_conflict("transcript_hotkey", "Ctrl+Alt+2") and not a.hotkey_conflict("lang2_hotkey", "Ctrl+Alt+2")
        a.set_hotkey("lang3_hotkey", "Ctrl+Alt+F9")  # rebound: shown on its button, registered
        assert a.lang_fields["lang3_hotkey"].cget("text") == "Ctrl+Alt+F9"
        a.toast.show = real_show
        # sliders follow the mouse

        def scales(w):
            for c in w.winfo_children():
                if isinstance(c, app_mod.Slider):
                    yield c
                yield from scales(c)
        a.root.deiconify()
        a.root.update()
        checked = 0
        for tab in a.nb.tabs():  # sliders live on several tabs; only the visible one is mapped
            a.nb.select(tab)
            a.root.update()
            for sc in scales(a.root):
                if not sc.winfo_ismapped():
                    continue
                lo, hi = sc.lo, sc.hi
                for frac in (0.25, 0.5, 0.75):
                    x = int(8 + frac * (sc.winfo_width() - 16))
                    sc.event_generate("<Button-1>", x=x, y=sc.winfo_height() // 2)
                    a.root.update()
                    got = (float(sc.get()) - lo) / (hi - lo)
                    assert abs(got - frac) < 0.03, (lo, hi, frac, got)
                checked += 1
        a.nb.select(0)
        assert checked >= 7, checked  # Họp 2 + Phụ đề 2 + Giọng dịch 3
        # the "Giọng gốc" slider (0.1–1.0) was last clicked at 75%
        assert abs(a.cfg.original_volume - (0.1 + 0.75 * 0.9)) < 0.03, a.cfg.original_volume
        # level meter + silence hint
        a.on_event("listen", "level", 0.6)
        x0, _, x1, _ = a.meter_listen.coords("bar")
        assert 40 <= x1 - x0 <= 44, (x0, x1)
        a.active, a.state["listen"] = True, "on"
        a._started_at["listen"] = a._heard["listen"] = time.monotonic() - 60
        a._silence_check()
        assert "chưa nghe thấy" in a.status.cget("text"), a.status.cget("text")
        a.on_event("listen", "level", 0.6)  # sound arrives later: the warning goes away
        assert a.status.cget("text") == "" and not a._silence_warned["listen"]
        a.active, a.state["listen"] = False, "off"
        assert a.cfg.listen.src == "auto"  # new installs detect the source language
        a.set_voice_volume("speak", 1.5)
        a.set_original_volume(0.05)
        assert a.cfg.speak.voice_volume == 1.5 and a.cfg.original_volume == 0.1  # floor
        # input volume per direction: clamped, read live by the capture gain (mic too)
        a.set_input_volume("speak", 1.5)
        a.set_input_volume("listen", 0.0)
        assert a.cfg.speak.input_volume == 1.5 and a.cfg.listen.input_volume == 0.2
        g = a.plan("speak").capture_gain
        assert abs(g() - 1.5) < 1e-9
        a.set_input_volume("speak", 0.5)
        assert abs(g() - 0.5) < 1e-9  # no restart needed
        assert abs(a.plan("listen").capture_gain() - 0.2 / max(0.1, a.orig.level)) < 1e-9
        a.set_input_volume("speak", 1.0)
        a.set_input_volume("listen", 1.0)
        # meeting timer: counts while running, the last duration stays (muted) after stopping
        import app as app_mod
        assert app_mod.fmt_duration(0) == "0:00:00" and app_mod.fmt_duration(3725.9) == "1:02:05"
        a._update_timer()
        assert a.timer_lbl.cget("text") == "" and a.compact.timer.cget("text") == ""  # not started yet
        a.active, a._run_started = True, time.monotonic() - 65
        a._update_timer()
        assert a.timer_lbl.cget("text") == "⏱ 0:01:05" and a.compact.timer.cget("text") == "0:01:05"
        a.active, a._run_elapsed = False, 125
        a._update_timer()
        assert a.timer_lbl.cget("text") == "⏱ 0:02:05", a.timer_lbl.cget("text")
        a._run_elapsed = 0.0
        a._update_timer()
        # listen without translation: the plan asks for none; the speak direction is always translated
        assert a.plan("listen").translate and a.plan("speak").translate
        a.set_dir("listen", "translate", False)
        assert not a.cfg.listen.translate and not a.plan("listen").translate
        a.cfg.speak.translate = False
        assert a.plan("speak").translate  # your own voice cannot go into the meeting untranslated
        a.cfg.speak.translate = True
        a.set_dir("listen", "translate", True)
        assert a.plan("listen").translate
        # diagnostics: fast finalize switch, partial captions, raw event log
        assert not a.cfg.fast_finalize and a.plan("listen").finalize_pause == 0  # off by default (measured)
        a.set_fast_finalize(True)
        assert a.plan("listen").finalize_pause > 0
        # a sentence misheard as the target language: translated again by the AI, unless switched off
        # (then no meeting sentence goes to an AI provider)
        assert a.cfg.mishear_ai and a.plan("listen").repair is not None and a.plan("speak").repair is not None
        a.set_mishear_ai(False)
        assert a.plan("listen").repair is None and a.plan("speak").repair is None
        a.set_mishear_ai(True)
        a.v_tterms.set("rent roll")
        a.set_translation_terms()
        assert a.plan("listen").translation_terms == [{"source": "rent roll", "target": "rent roll"}]
        assert a.tterms_box.get("1.0", "end-1c") == "rent roll"  # the box shows what was set
        # keywords: many lines, one term per comma or per line; the box grows with its text
        a.terms_box.delete("1.0", "end")
        a.terms_box.insert("1.0", "rent roll, T12\nvacancy\n\n  rehab ,QA")
        a.root.update()
        assert a.v_terms.get() == "rent roll, T12\nvacancy\n\n  rehab ,QA"
        a.set_terms()
        assert a.plan("listen").terms == ["rent roll", "T12", "vacancy", "rehab", "QA"]
        assert int(a.terms_box.cget("height")) >= 4
        a.terms_box.delete("1.0", "end")
        a.root.update()
        a.set_terms()
        assert a.plan("listen").terms is None and int(a.terms_box.cget("height")) == 2
        # typed and Start pressed (by hotkey) before the box lost the focus: they count for this start
        a.terms_box.insert("1.0", "Vic")
        a.root.update()
        a._take_typed_terms("listen")
        assert a.cfg.terms == "Vic" and a.plan("listen").terms == ["Vic"]
        a.terms_box.delete("1.0", "end")
        a.root.update()
        a.set_terms()
        # speak modes: always offered, all three
        labels = app_mod.SPEAK_MODE_LABELS
        assert list(a.mode_box.cget("values")) == [labels["real"], labels["key"], labels["always"]]
        assert a.v_mode.get() == labels["always"]
        p = a.plan("speak")
        assert not p.ptt and not p.passthrough and not p.own_voice

        def pick(mode):
            a.v_mode.set(labels[mode])
            a.mode_box.event_generate("<<ComboboxSelected>>")
            a.root.update()
        pick("key")
        assert a.key_box.winfo_ismapped(), "the key choice shows in key mode"
        a.v_key.set("F9")
        a.key_box.event_generate("<<ComboboxSelected>>")
        a.root.update()
        p = a.plan("speak")
        assert a.cfg.speak.mode == "key" and a.cfg.speak.ptt_key == "F9" and p.ptt and p.passthrough
        assert "F9" in a.mode_hint.cget("text") and "giọng thật" in a.mode_hint.cget("text")
        pick("real")
        p = a.plan("speak")
        assert p.own_voice and not p.ptt and not a.key_box.winfo_ismapped()
        assert "không tính phí" in a.mode_hint.cget("text")
        pick("always")
        p = a.plan("speak")
        assert a.cfg.speak.mode == "always" and not p.ptt and not p.own_voice
        a.set_debug_log(True)
        a._open_raw("listen")
        for k, p in (("src_partial", "Hel"), ("level", 0.4), ("finalize", ""), ("dst", "Xin chào.")):
            a.on_event("listen", k, p)
        logf = a._raw["listen"][0].name
        a._close_raw("listen")
        rows = [json.loads(x) for x in Path(logf).read_text(encoding="utf-8").splitlines()]
        assert [r["kind"] for r in rows] == ["config", "src_partial", "finalize", "dst"], rows  # no level spam
        assert rows[0]["text"]["finalize_pause"] > 0
        assert rows[0]["text"]["translation_terms"] == [{"source": "rent roll", "target": "rent roll"}]
        a.set_fast_finalize(False)
        a.set_debug_log(False)
        a._open_raw("listen")
        assert "listen" not in a._raw  # off: nothing written
        # save audio: the plan sent to the session carries a WAV path next to the logs
        started = []
        real_start = a.session.start
        a.session.start = lambda n, p: started.append(p)
        try:
            assert not a.cfg.save_audio
            a._start_dir("listen")
            assert started[-1].record_path is None and started[-1].voice_record_path is None
            a.set_save_audio(True)
            a._start_dir("listen")
            rp = Path(started[-1].record_path)
            assert rp.parent == a.raw_log_dir() and rp.name.startswith("listen-") and rp.suffix == ".wav"
            vp = Path(started[-1].voice_record_path)  # the translated voice, beside it, same time stamp
            assert vp.parent == rp.parent and vp.name == rp.name.replace("listen-", "listen-voice-")
            a.set_save_audio(False)
        finally:
            a.session.start = real_start
            a.state["listen"] = "off"
        # changing a running direction's languages: no restart, the session moves to a new connection itself
        real_running = a.session.running
        a.session.running = lambda n: True
        a.active = True
        try:
            for n, key, value in (("listen", "dst", "en"), ("listen", "src", "ko"), ("speak", "dst", "ja")):
                a.set_dir(n, key, value)
                d = getattr(a.cfg, n)
                assert a.live[n].langs == (d.src, d.dst) and n not in a._restart_jobs, (n, a._restart_jobs)
            a.set_dir("listen", "source", "device")  # anything else still reconnects
            assert "listen" in a._restart_jobs
            # ... and a language key right after it does not cancel that restart (it runs in the new
            # languages too), while a restart waiting only for languages is cancelled
            job = a._restart_jobs["listen"]
            a.set_dir("listen", "dst", "ja")
            assert a._restart_jobs.get("listen") == job and a.live["listen"].langs[1] == "ja"
            a._cancel_restart("listen")
            a.restart_later("listen", langs_only=True)
            a.set_dir("listen", "dst", "en")
            assert "listen" not in a._restart_jobs
        finally:
            a.active = False
            a.session.running = real_running
            for n in ("listen", "speak"):
                a._cancel_restart(n)
            a.set_dir("listen", "source", "system")
            a.set_dir("listen", "src", "auto")
            a.set_dir("listen", "dst", "vi")
            a.set_dir("speak", "dst", "en")
        a.on_event("listen", "target", ("ko", "en"))  # the session says it moved: captions and transcript follow
        # Ctrl+Alt+P: pause and go on in the same transcript, the timer counting on; Ctrl+Alt+S then stops
        toasts, started, stopped = [], [], []
        real_show, real_stop = a.toast.show, a.session.stop
        a.toast.show = lambda kind, text: toasts.append((kind, text))
        a.session.start = lambda n, p: started.append(n)
        a.session.stop = lambda n: stopped.append(n)
        key, keep_tr = os.environ.get("SONIOX_API_KEY"), a.cfg.save_transcript
        os.environ["SONIOX_API_KEY"] = "test-key"
        try:
            a.toggle_pause()  # not started: says so
            assert not a.paused and toasts[-1][0] == "error" and "Ctrl+Alt+S" in toasts[-1][1]
            a.cfg.save_transcript = True
            a.toggle_run()
            tr = a.transcript
            assert a.active and tr is not None and started
            a.transcript.feed("listen", "dst", "Hello.")
            a.transcript.feed("listen", "endpoint", "")
            a._run_started -= 30  # half a minute in
            a.toggle_pause()
            assert a.paused and not a.active and a.transcript is tr and set(stopped) >= {"listen"}
            assert a.timer_lbl.cget("text").startswith("⏸ 0:00:3"), a.timer_lbl.cget("text")
            assert a.state_lbl.cget("text") == "Tạm dừng" and a.pause_btn.cget("text") == "▶  Tiếp tục"
            assert a.run_btn.cget("text") == "■  Dừng dịch" and a._overall() == "paused"
            assert a.compact.pause.cget("text") == "▶"
            started.clear()
            a.toggle_pause()
            assert a.active and not a.paused and a.transcript is tr and started
            assert a.timer_lbl.cget("text").startswith("⏱ 0:00:3"), a.timer_lbl.cget("text")  # counts on
            assert "Tạm dừng" in tr.text() and "Hello." in tr.text()
            a.toggle_pause()
            a.toggle_run()  # paused -> stopped for good: the transcript is closed and kept
            assert not a.active and not a.paused and a.transcript is None and tr.path.exists()
            assert a.run_btn.cget("text") == "▶  Bắt đầu dịch" and not a.pause_btn.winfo_ismapped()
            # both keys are the user's: rebound, the header and the messages name the new ones
            assert "Ctrl+Alt+S" not in app_mod.FIXED_HOTKEYS and "Ctrl+Alt+P" not in app_mod.FIXED_HOTKEYS
            assert a.run_fields["run_hotkey"].cget("text") == "Ctrl+Alt+S"
            assert a.hotkey_conflict("transcript_hotkey", "Ctrl+Alt+S")  # taken by start / stop
            a.set_hotkey("run_hotkey", "Ctrl+Shift+F7")
            a.set_hotkey("pause_hotkey", "Ctrl+Shift+F8")
            assert a.run_fields["run_hotkey"].cget("text") == "Ctrl+Shift+F7"
            assert a.state_sub.cget("text") == "Phím tắt bắt đầu / dừng: Ctrl+Shift+F7", a.state_sub.cget("text")
            assert not a.hotkey_conflict("transcript_hotkey", "Ctrl+Alt+S")  # free for other uses now
            a.toggle_run()
            a.toggle_pause()
            assert "Ctrl+Shift+F8: tiếp tục" in toasts[-1][1] and "Ctrl+Shift+F7: dừng hẳn" in toasts[-1][1]
            assert a.state_sub.cget("text") == "Ctrl+Shift+F8: tiếp tục · Ctrl+Shift+F7: dừng hẳn"
            a.toggle_run()
            a.set_hotkey("run_hotkey", "")  # turned off: the header says where to set one
            assert "tab Cài đặt" in a.state_sub.cget("text")
            a.set_hotkey("run_hotkey", "Ctrl+Alt+S")
            a.set_hotkey("pause_hotkey", "Ctrl+Alt+P")
            # caption position: its own key too, with a toast each way (you look at the meeting, not the app)
            assert a.run_fields["edit_hotkey"].cget("text") == "Ctrl+Alt+E"
            assert "Chỉnh vị trí phụ đề" in a.hotkey_conflict("transcript_hotkey", "Ctrl+Alt+E")
            a.set_hotkey("edit_hotkey", "Ctrl+Shift+F6")
            a.toggle_edit(True)
            assert a.overlays["listen"].editing and "Ctrl+Shift+F6" in toasts[-1][1], toasts[-1]
            a.toggle_edit(True)
            assert not a.overlays["listen"].editing and toasts[-1][1] == "Đã khoá vị trí phụ đề."
            n = len(toasts)
            a.toggle_edit()
            a.toggle_edit()  # the button: no toast, the app shows it
            assert len(toasts) == n
            a.set_hotkey("edit_hotkey", "Ctrl+Alt+E")
            # hold Ctrl: drag the captions without the edit mode (moved, not resized); let go: click-through
            import types
            o = a.overlays["listen"]
            styles = []
            real_style = app_mod.winutil.overlay_style
            app_mod.winutil.overlay_style = lambda w, click_through, **_k: styles.append(click_through)
            real_vk = app_mod.winutil.vk_down
            held = set()
            app_mod.winutil.vk_down = lambda vk: vk in held
            try:
                o._want_visible = lambda: True  # captions on screen
                o.render(force=True)
                a.root.update()
                x0, y0, w0, h0 = o.win.winfo_x(), o.win.winfo_y(), o.win.winfo_width(), o.win.winfo_height()
                held.add(app_mod.winutil.VK_LCONTROL)
                a._caption_grab()
                assert o.grab and styles[-1] is False and o.text.cget("cursor") == "fleur"
                ev = lambda x, y: types.SimpleNamespace(x_root=x, y_root=y)  # noqa: E731
                o._press(ev(100, 100))
                held.clear()
                a._caption_grab()  # Ctrl let go mid-drag: the drag goes on
                assert not o.grab and styles[-1] is False
                o._drag(ev(140, 70))
                o._release(ev(140, 70))
                a.root.update()
                assert styles[-1] is True  # clicks pass through again
                assert (o.cfg.preset, o.cfg.x, o.cfg.y) == ("custom", x0 + 40, y0 - 30), (o.cfg.x, o.cfg.y, x0, y0)
                assert (o.cfg.w, o.cfg.h) == (w0, h0)  # moved only
                # Ctrl+click without a drag (on what is under the captions): the preset stays, nothing saved
                o.cfg.preset = "bottom"
                held.add(app_mod.winutil.VK_LCONTROL)
                a._caption_grab()
                o._press(ev(10, 10))
                o._release(ev(10, 10))
                held.clear()
                a._caption_grab()
                assert o.cfg.preset == "bottom"
                o.cfg.preset = "custom"
                o._press(ev(0, 0))
                o._drag(ev(50, 50))  # no Ctrl, not editing: nothing moves
                assert not o._moving and o.win.winfo_x() == x0 + 40
                # talking on right Ctrl (push-to-talk) does not grab the captions; left Ctrl still does
                a.cfg.speak.enabled, a.cfg.speak.mode, a.cfg.speak.ptt_key = True, "key", "RCTRL"
                held.add(app_mod.winutil.VK_RCONTROL)
                a._caption_grab()
                assert not o.grab
                held.add(app_mod.winutil.VK_LCONTROL)
                a._caption_grab()
                assert o.grab
            finally:
                held.clear()
                a._caption_grab()
                del o._want_visible
                o.render(force=True)
                app_mod.winutil.overlay_style, app_mod.winutil.vk_down = real_style, real_vk
                a.cfg.speak.enabled, a.cfg.speak.mode = False, "always"
        finally:
            a.toast.show, a.session.start, a.session.stop = real_show, real_start, real_stop
            if key is None:
                os.environ.pop("SONIOX_API_KEY", None)
            else:
                os.environ["SONIOX_API_KEY"] = key
            a.active = a.paused = False
            a.cfg.save_transcript = keep_tr
            for n in ("listen", "speak"):
                a.state[n] = "off"
            a._run_elapsed = 0.0
            a.redraw_state()
            a._update_timer()
        assert a.root.winfo_height() <= a.root.winfo_screenheight() - 80
        # settings page scrolls with the wheel at once, with the pointer over any widget on it
        from tkinter import ttk
        pages = {a.nb.tab(str(p), "text").strip(): (p, c) for p, c in a._scrollers}
        assert "Giọng dịch" in pages, "the voice tab scrolls: its keyword boxes grow with their text"
        page, cv = pages["Cài đặt"]
        a.nb.select(str(page))
        a.root.deiconify()
        a.root.update()

        def widgets(w):
            for c in w.winfo_children():
                yield c
                yield from widgets(c)
        entry = next(w for w in widgets(page) if isinstance(w, ttk.Entry) and not isinstance(w, ttk.Combobox))
        combo = next(w for w in widgets(page) if isinstance(w, ttk.Combobox))

        class Wheel:
            def __init__(self, w, delta):
                self.x_root = w.winfo_rootx() + 5
                self.y_root = w.winfo_rooty() + 5
                self.delta, self.widget = delta, w
        cv.yview_moveto(0)
        a.root.update()
        a._wheel_scroll(Wheel(entry, -120))
        assert cv.yview()[0] > 0, "wheel over an entry must scroll the page"
        cv.yview_moveto(0)
        off = Wheel(entry, -120)
        off.x_root = off.y_root = -10000  # pointer position unknown (window covered): use the event's widget
        a._wheel_scroll(off)
        assert cv.yview()[0] > 0, "falls back to the widget the event was delivered to"
        top = cv.yview()[0]
        cv.yview_moveto(0)
        a.root.update()
        before = combo.get()
        combo.event_generate("<MouseWheel>", delta=-120, x=5, y=5, rootx=combo.winfo_rootx() + 5,
                             rooty=combo.winfo_rooty() + 5)
        a.root.update()
        assert combo.get() == before, "wheel must not change a drop-down's value"
        assert top > 0
        # DeepSeek guide: buttons on the Settings page open one window (a second press reuses it)
        guide_btns = [w for w in widgets(page) if isinstance(w, ttk.Button) and "Hướng dẫn" in str(w.cget("text"))]
        assert guide_btns, "a Hướng dẫn button beside the DeepSeek key"
        guide_btns[0].invoke()
        a.root.update()
        win = a._guide_win
        assert win.winfo_exists() and "DeepSeek" in win.title()
        texts = [w for w in widgets(win) if isinstance(w, app_mod.tk.Text)]
        body = texts[0].get("1.0", "end")
        assert "API keys" in body and "Lưu khoá" in body and "Trung Quốc" in body
        a.show_deepseek_guide()
        assert a._guide_win is win
        win.destroy()
        # the user's hotkeys: checked against the app's own and each other
        assert a.hotkey_conflict("transcript_hotkey", "F8") is None
        assert "Cần thêm" in a.hotkey_conflict("transcript_hotkey", "Y")
        assert "việc khác" in a.hotkey_conflict("transcript_hotkey", "Ctrl+Alt+V")
        assert "Bắt đầu / Dừng dịch" in a.hotkey_conflict("transcript_hotkey", "Ctrl+Alt+S")  # the user's start key
        assert "ngôn ngữ 1" in a.hotkey_conflict("transcript_hotkey", "Ctrl+Alt+1")
        # the live transcript: its key is checked like the others, its window opens and hides with it
        assert a.cfg.transcript_hotkey == "Ctrl+Alt+L"
        assert "Transcript trực tiếp" in a.hotkey_conflict("run_hotkey", "Ctrl+Alt+L")
        assert "việc khác" in a.hotkey_conflict("transcript_hotkey", "Ctrl+Alt+C")
        a.toggle_transcript_win()
        a.root.update()
        assert a.transcript_win.is_shown
        ok, why = a.replay_ready()  # not translating: the buttons are off, and say why
        assert not ok and "Bật đường Nói" in why
        a.toggle_transcript_win()
        a.root.update()
        assert not a.transcript_win.is_shown
        a.set_transcript_opacity(5)
        assert a.cfg.transcript_opacity == 1.0 and a.transcript_win.opacity == 1.0
        # the notes window: its key is checked like the others, it opens and hides with it
        assert a.cfg.notes_hotkey == "Ctrl+Alt+N"
        assert "Ghi chú" in a.hotkey_conflict("transcript_hotkey", "Ctrl+Alt+N")
        a.toggle_notes_win()
        a.root.update()
        assert a.notes_win.is_shown and a.notes_win.win.title() == "Ghi chú"
        a.toggle_notes_win()
        a.root.update()
        assert not a.notes_win.is_shown
        a.set_notes_opacity(0.1)
        assert a.cfg.notes_opacity == 0.3 and a.notes_win.opacity == 0.3
        a._notes_opacity_changed(0.7)  # Ctrl + wheel on the window: the slider follows
        assert a.cfg.notes_opacity == 0.7 and a.v_notes_opacity.get() == 0.7
        # a note line read into the meeting: not translating, the notes window says why; its progress
        # goes to the notes window, not the transcript's
        from mt.noteswin import note_entry
        a.replay_line(note_entry("- Hỏi Morgan"), "en")
        assert not a.notes_win.enabled and "Bật đường Nói" in a.notes_win.reason
        nid = note_entry("- Hỏi Morgan")["id"]
        a._replay_done((1, nid, "en"), {"error": "AI không trả lời kịp."})
        assert a.notes_win.status["en"] == (nid, "error", "AI không trả lời kịp.")
        a._update_transcript_win()  # the poll: both windows follow the speak languages
        assert a.notes_win.langs == a.transcript_win.langs == [c for c in a.cfg.speak.quick_langs if c]
        # notes.txt (the test's own APPDATA): written whole, read back
        from unittest import mock
        npath = app_mod.settings.notes_path()
        assert npath.parent == app_mod.settings.path().parent
        assert a._save_notes("Chương trình\n- Demo") is True
        assert npath.read_text(encoding="utf-8") == "Chương trình\n- Demo"
        assert not npath.with_suffix(".tmp").exists() and a._load_notes() == "Chương trình\n- Demo"
        with mock.patch.object(Path, "write_text", side_effect=OSError("disk full")):
            assert a._save_notes("mới") is False  # the window tries again later
        assert npath.read_text(encoding="utf-8") == "Chương trình\n- Demo" and "Không lưu được" in a.status.cget("text")
        # not UTF-8 (edited elsewhere): kept under another name, never written over
        npath.write_bytes(b"\xff\xfeghi ch\xfa c\x0e")
        assert a._load_notes() == "" and "Không đọc được ghi chú" in a.status.cget("text")
        kept = list(npath.parent.glob("notes.unreadable-*.txt"))
        assert len(kept) == 1 and kept[0].read_bytes() == b"\xff\xfeghi ch\xfa c\x0e" and not npath.exists()
        assert a._save_notes("sau") is True and npath.read_text(encoding="utf-8") == "sau"
        # locked and cannot be renamed: what is typed goes to a file of its own
        with mock.patch.object(Path, "read_text", side_effect=PermissionError("locked")), \
                mock.patch.object(Path, "replace", side_effect=PermissionError("locked")):
            assert a._load_notes() == ""
        assert a._notes_file.name.startswith("notes-") and a._notes_file != npath
        assert a._save_notes("khác") is True
        assert npath.read_text(encoding="utf-8") == "sau" and a._notes_file.read_text(encoding="utf-8") == "khác"
        a._notes_file = npath
        # speak running: the buttons are on; a line already in the language goes straight to the voice
        sent, real_running, real_replay = [], a.session.running, a.session.replay
        a.session.running = lambda n: True
        a.session.replay = lambda name, text, lang, token: sent.append((name, text, lang, token))
        try:
            a.active, a.state["speak"] = True, "on"
            a.cfg.speak.enabled, a.cfg.speak.mode, a.cfg.speak.voice_out = True, "always", "CABLE Input"
            a._update_transcript_win()
            assert a.transcript_win.enabled
            from mt.transcript import Transcript
            a.transcript = Transcript(None)
            a.transcript.listeners.append(a.transcript_win.add)
            a.transcript.set_langs("speak", "vi", "en")
            a.transcript.feed("speak", "src", "Tôi đồng ý.")
            a.transcript.feed("speak", "dst", "I agree.")
            a.transcript.feed("speak", "endpoint", "")
            entry = a.transcript_win.records[-1]["entry"]
            assert entry["who"] == "Tôi" and entry["dst"] == "I agree."
            notes = []
            a.transcript.listeners.append(notes.append)
            a.replay_line(entry, "en")
            assert settle(lambda: sent), "sent to the speak voice"
            assert sent[0][:3] == ("speak", "I agree.", "en")
            assert a.transcript_win.by_id[entry["id"]]["status"]["en"][0] == "speaking"
            a.on_event("speak", "replayed", {"token": sent[0][3], "text": "I agree.", "lang": "en"})
            assert a.transcript_win.by_id[entry["id"]]["status"]["en"] == ("done", "I agree.")
            assert notes and notes[-1]["note"] == "Phát lại EN: I agree."
            a.on_event("speak", "replayed", {"token": sent[0][3], "error": "TTS lỗi"})
            assert a.transcript_win.by_id[entry["id"]]["status"]["en"][0] == "error"
            # a meeting line: hovering translates it ahead (once), the click then reads that translation
            asked = []
            real_tl = app_mod.linetrans.translate_line
            app_mod.linetrans.translate_line = lambda text, lang, terms=None, ref=None, **kw: (
                asked.append((text, lang, ref)) or f"[{lang}] {text}")
            try:
                a.cfg.speak.quick_langs = ["en", "ko", ""]
                a.transcript.set_langs("listen", "auto", "vi")
                a.transcript.feed("listen", "src", "안녕하세요.")
                a.transcript.feed("listen", "dst", "Xin chào.")
                a.transcript.feed("listen", "endpoint", "")
                line = a.transcript_win.records[-1]["entry"]
                a.prefetch_line(line, "ko")  # resting on the KO button: only Korean
                assert settle(lambda: len(asked) == 1), asked
                a.prefetch_line(line, "ko")
                a.replay_line(line, "ko")
                assert settle(lambda: len(sent) == 2), sent
                assert sent[1][:3] == ("speak", "[ko] 안녕하세요.", "ko")
                assert len(asked) == 1  # nothing translated twice
                assert asked[0] == ("안녕하세요.", "ko", ("vi", "Xin chào.")), asked  # original + reference
            finally:
                app_mod.linetrans.translate_line = real_tl
            a.cfg.speak.mode = "real"  # your own voice: nothing can be read in
            a._update_transcript_win()
            assert not a.transcript_win.enabled and "giọng thật" in a.transcript_win.reason
        finally:
            a.session.running, a.session.replay = real_running, real_replay
            a.active, a.state["speak"], a.cfg.speak.mode = False, "off", "always"
            a.transcript = None
            a._update_transcript_win()
        assert not a.transcript_win.enabled

        class FakeHotkeys:  # records what would be registered, without taking the keys from Windows
            def __init__(self, bindings):
                self.bindings, self.failed = list(bindings.items()), []

            def stop(self):
                pass
        real_hotkeys, app_mod.winutil.Hotkeys = app_mod.winutil.Hotkeys, FakeHotkeys
        a.cfg.hotkeys = True
        a.set_hotkey("transcript_hotkey", "Ctrl+Shift+F11")
        registered = [spec for spec, _fn in a.hotkeys.bindings]
        assert "Ctrl+Shift+F11" in registered and "Ctrl+Alt+L" not in registered, registered
        assert "Ctrl+Alt+N" in registered  # the notes window
        # only the meeting's keys: none of the removed translate features' keys
        assert not {"Ctrl+Alt+T", "Ctrl+Alt+Y", "Ctrl+Alt+R", "Ctrl+Alt+M", "Ctrl+Alt+H"} & set(registered)
        field = a.run_fields["transcript_hotkey"]
        assert field.cget("text") == "Ctrl+Shift+F11"
        field.listen()  # while choosing, no global hotkey is registered
        assert a.hotkeys is None and field.cget("text") == "Bấm phím…"
        field.stop()
        assert a.hotkeys is not None and field.cget("text") == "Ctrl+Shift+F11"
        # pause came later (Ctrl+Alt+P was free before): a key the user chose there is kept and pause is
        # turned off, instead of pausing the meeting when they mean something else
        a.cfg.transcript_hotkey = "Ctrl+Alt+P"
        a._free_newer_hotkeys()
        a._start_hotkeys()
        assert a.cfg.pause_hotkey == "" and a.cfg.transcript_hotkey == "Ctrl+Alt+P"
        assert len([s for s, _fn in a.hotkeys.bindings if s == "Ctrl+Alt+P"]) == 1
        a.set_hotkey("transcript_hotkey", "Ctrl+Alt+L")
        a._free_newer_hotkeys()  # nothing to free
        a.set_hotkey("pause_hotkey", "Ctrl+Alt+P")
        assert a.cfg.pause_hotkey == "Ctrl+Alt+P" and a.cfg.transcript_hotkey == "Ctrl+Alt+L"
        a.cfg.hotkeys = False
        a._start_hotkeys()
        app_mod.winutil.Hotkeys = real_hotkeys
        a.nb.select(0)
        # compact mode: a small floating bar, top right by default, and back to the full window
        a.root.update()
        a.enter_compact()
        a.root.update()
        bar = a.compact
        assert a.cfg.compact and a.root.state() == "withdrawn" and bar.winfo_ismapped()
        sw = bar.winfo_screenwidth()
        assert (bar.winfo_x(), bar.winfo_y()) == (sw - bar.W - bar.MARGIN, bar.MARGIN), (bar.winfo_x(), bar.winfo_y())
        assert "Bắt đầu" in bar.run.cget("text")
        a.active = True
        a.redraw_state()
        assert "Dừng" in bar.run.cget("text") and "Đang" in bar.state.cget("text")
        a.active = False
        a.redraw_state()
        bar._press(type("E", (), {"x_root": bar.winfo_x() + 5, "y_root": bar.winfo_y() + 5})())  # drag it
        bar._drag(type("E", (), {"x_root": 105, "y_root": 205})())
        a.root.update()
        bar._release(None)
        assert (a.cfg.compact_x, a.cfg.compact_y) == (100, 200)
        bar.place_default()
        assert (bar.winfo_x(), bar.winfo_y()) == (100, 200)  # the dragged spot is remembered
        a.leave_compact()
        a.root.update()
        assert not a.cfg.compact and a.root.state() == "normal" and not bar.winfo_ismapped()
        # the title bar's minimize button opens the compact bar instead of going to the taskbar
        a.root.iconify()
        t0 = time.monotonic()
        while not a.cfg.compact and time.monotonic() - t0 < 3:
            a.root.update()
            time.sleep(0.02)
        a.root.update()
        assert a.cfg.compact and a.root.state() == "withdrawn" and bar.winfo_ismapped()
        # the bar's x button: everything hides, the tray icon is the way back
        notes = []
        icon = type("I", (), {"notify": lambda self, msg, title: notes.append(msg)})()
        real_tray, a.tray = a.tray, type("T", (), {"icon": icon})()
        a.cfg.tray_hint_shown = False
        a.go_background()
        a.root.update()
        assert a.root.state() == "withdrawn" and not bar.winfo_ismapped()
        a.go_background()  # closed again (also after a restart: the flag is saved)
        assert len(notes) == 1 and a.cfg.tray_hint_shown, notes
        assert "tray_hint_shown" not in settings.snapshot(a.cfg)  # app-wide, not part of a profile
        a.tray = real_tray
        a.show_window()  # what the tray's "Hiện cửa sổ" does
        a.root.update()
        assert a.root.state() == "normal" and not a.cfg.compact and not bar.winfo_ismapped()
        a.cfg.compact_x = a.cfg.compact_y = -1
        assert "compact" not in settings.snapshot(a.cfg)  # app-wide, not part of a meeting profile
        # profiles: save, change, switch back (rebuilds the UI)
        a.cfg.current_profile = "A"
        a.save_profile()
        a.set_dir("listen", "src", "ja")
        a.switch_profile("A")
        a.root.update()
        assert a.cfg.listen.src == "auto" and a.cfg.current_profile == "A"
        assert a.overlays["listen"].cfg is a.cfg.listen_overlay
        a.save()
        saved = json.loads(settings.path().read_text(encoding="utf-8"))
        assert saved["speak_overlay"]["preset"] == "top" and saved["speak"]["voice"] is True
        assert "A" in saved["profiles"]
        # your own voice: the settings card changes the object every passthrough reads
        assert a.own_voice.auto_level and a.own_voice.reduce_room
        a.set_own_voice("own_volume", 1.5)
        a.set_own_voice("own_reduce_room", False)
        assert a.own_voice.volume == 1.5 and not a.own_voice.reduce_room and a.plan("speak").own is a.own_voice
        a.v_own_auto.set(False)
        a.set_own_voice("own_auto_level", a.v_own_auto.get())
        assert not a.own_voice.auto_level and not a.cfg.own_auto_level
        for k, v in (("own_volume", 1.0), ("own_reduce_room", True), ("own_auto_level", True)):
            a.set_own_voice(k, v)
        # switching while running to a profile with a direction off closes that direction's raw log
        b = settings.snapshot(a.cfg)
        b["speak"]["enabled"] = False
        a.cfg.profiles["B"] = b
        a.cfg.speak.enabled = True
        a.set_debug_log(True)
        a.active = True
        try:
            a._open_raw("speak")
            f = a._raw["speak"][0]
            a.switch_profile("B")
            assert not a.cfg.speak.enabled
            assert "speak" not in a._raw and f.closed, "raw log of the switched-off direction left open"
            assert "speak" not in a._restart_jobs
        finally:
            a.active = False
            for n in ("listen", "speak"):
                a._cancel_restart(n)
                a._close_raw(n)
            a.set_debug_log(False)

        # "Nghe từ" is on the Thiết bị tab, beside the listen devices; the loopback choice is gone where
        # per-app capture works, and one saved by an older version becomes "Toàn bộ âm thanh của máy"
        assert a.source_box.winfo_exists() and ("listen", "device") not in a.dev_boxes
        tab = a.source_box
        while tab.master is not None and tab.master.winfo_class() != "TNotebook":
            tab = tab.master
        assert tab.master.tab(tab, "text").strip() == "Thiết bị"
        if app_mod.proc_capture.supported():
            a.refresh_sources()
            assert "device" not in dict(a._src_values)
            a.cfg.listen.source = "device"
            assert a.plan("listen").capture == "system"
            a.refresh_sources()
            assert a.cfg.listen.source == "system" and a.v_source.get() == app_mod.SRC_SYSTEM

        # the meeting stays audible while the listen direction is not running: the cable is played on
        class FakeRelay:
            opened, closed = [], []

            def __init__(self, cable, out, level):
                self.args, self.follow, self.names = (cable, out, level()), False, (cable, "Headphones")
                self.raised = 0.3
                FakeRelay.opened.append(self)

            def close(self):
                FakeRelay.closed.append(self)
        real_relay, real_notes = app_mod.audio.Relay, app_mod.session.cable_level_notes
        app_mod.audio.Relay = FakeRelay
        app_mod.session.cable_level_notes = lambda r: ["Teams 30%"]  # not the real mixer
        said = []
        real_note = a.note
        a.note = lambda text, *rest, **kw: (said.append(text), real_note(text, *rest, **kw))
        try:
            a.cfg.listen.source = "cable:Hi-Fi Cable Output (VB-Audio Hi-Fi Cable)"
            assert settle(lambda: a._idle_relay is not None), "the cable played on while not translating"
            assert a._idle_relay.args == ("Hi-Fi Cable Output (VB-Audio Hi-Fi Cable)", a.cfg.listen.voice_out
                                          if a.cfg.listen.voice_out != "none" else "speakers", 1.0)
            first = a._idle_relay
            assert settle(lambda: "Nghe: Teams 30%" in said)  # the mixer levels on the way are told
            a.cfg.listen.source = "system"  # not a cable: nothing to play on
            assert settle(lambda: a._idle_relay is None and first in FakeRelay.closed)
            a.cfg.listen.source = "cable:Hi-Fi Cable Output (VB-Audio Hi-Fi Cable)"  # opened again...
            assert settle(lambda: a._idle_relay is not None and a._idle_relay is not first)
            for _ in range(20):
                a.root.update()
                time.sleep(0.02)
            assert said.count("Nghe: Teams 30%") == 1  # ...but said once per run
            a.cfg.listen.source = "system"
            assert settle(lambda: a._idle_relay is None)
        finally:
            app_mod.audio.Relay, app_mod.session.cable_level_notes = real_relay, real_notes
            a.note = real_note
    finally:
        a.quit()
        app_mod.audio.Passthrough = real_passthrough
    assert all(p in FakePassthrough.closed for p in FakePassthrough.opened), "quitting releases the cable"


def test_hotkey_specs():
    """Translate hotkeys are the user's choice: "Ctrl+Alt+Y", or one key nobody types with (F8)."""
    from mt import winutil as w
    assert w.parse_hotkey("Ctrl+Alt+Y") == (w.MOD_CONTROL | w.MOD_ALT, ord("Y"))
    assert w.parse_hotkey("ctrl + shift + f8") == (w.MOD_CONTROL | w.MOD_SHIFT, 0x77)
    assert w.parse_hotkey("Ctrl+Alt+Up") == (w.MOD_CONTROL | w.MOD_ALT, 0x26)
    assert w.hotkey_spec(w.MOD_CONTROL | w.MOD_ALT, ord("Y")) == "Ctrl+Alt+Y"
    assert w.hotkey_spec(w.MOD_WIN | w.MOD_SHIFT, 0x13) == "Shift+Win+Pause"
    assert w.hotkey_spec(0, 0x91) == "ScrollLock" and w.hotkey_spec(0, 0xFF) == ""
    for spec in ("F8", "Pause", "Insert", "Shift+F9", "Ctrl+Alt+Y", "Win+Q", "Alt+1"):
        assert w.hotkey_problem(spec) is None, spec
        assert w.parse_hotkey(w.hotkey_spec(*w.parse_hotkey(spec))) == w.parse_hotkey(spec), spec
    for spec in ("Y", "Shift+A", "Space", "Ctrl+Nope", "Hyper+Y", ""):
        assert w.hotkey_problem(spec), spec  # would block typing, or is not a key
    if w.IS_WIN:  # stop() waits for the old thread to let go of its keys: registering them again works
        spec = "Ctrl+Alt+Shift+F24"  # a combination no keyboard has
        for _ in range(20):
            h = w.Hotkeys({spec: lambda: None})
            assert h.failed == [], h.failed
            h.stop()
            assert not h.t.is_alive()


class FakeView:
    def __init__(self):
        self.log = []

    def start(self, original): self.log.append(("start", original))
    def append(self, chunk): self.log.append(("append", chunk))
    def finish(self, text=None, error=None): self.log.append(("finish", text, error))


def test_usage_counts_tokens_per_feature():
    """Every AI call is counted with its feature, tokens (comparable across providers), retries and
    failures; the report groups them."""
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
    from mt import llm, usage

    class H(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["content-length"])))
            if "fail" in self.path:
                self.send_response(500)
                self.end_headers()
                self.wfile.write(b"{}")
                return
            self.send_response(200)
            self.end_headers()
            if self.path.endswith("/chat/completions"):
                assert body["model"] == "m1", body
                self.wfile.write(json.dumps({
                    "choices": [{"message": {"content": "Xin chào"}}],
                    "usage": {"prompt_tokens": 120, "completion_tokens": 30,
                              "prompt_tokens_details": {"cached_tokens": 100},
                              "completion_tokens_details": {"reasoning_tokens": 4}}}).encode())
            else:  # Gemini, not streamed: thinking is billed as output
                self.wfile.write(json.dumps({
                    "candidates": [{"content": {"parts": [{"text": "## Tóm tắt"}]}}],
                    "usageMetadata": {"promptTokenCount": 900, "candidatesTokenCount": 200,
                                      "thoughtsTokenCount": 50}}).encode())

    srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{srv.server_address[1]}"
    keys = ("OPENAI_BASE_URL", "GEMINI_BASE_URL", "MT_USAGE_PATH")
    old = {k: os.environ.get(k) for k in keys}
    log = Path(tempfile.mkdtemp()) / "usage.jsonl"
    os.environ.update(OPENAI_BASE_URL=base, GEMINI_BASE_URL=base + "/v1beta", MT_USAGE_PATH=str(log))
    try:
        with usage.feature("other"):
            assert llm.chat("openai", "s", "Hello", "k", "m1") == "Xin chào"
            with usage.retry():
                llm.chat("openai", "s", "Hello", "k", "m1")
        with usage.feature("summary"):
            assert llm.chat("gemini", "s", "t", "k", "g1") == "## Tóm tắt"
            os.environ["GEMINI_BASE_URL"] = base + "/fail"
            try:
                llm.chat("gemini", "s", "t", "k", "g1")
                raise AssertionError("expected an error")
            except RuntimeError:
                pass

        es = usage.load(log)
        assert [e["feature"] for e in es] == ["other", "other", "summary", "summary"], es
        r = es[0]
        assert (r["provider"], r["model"], r["input"], r["output"], r["cache_read"], r["reasoning"], r["retry"]) ==             ("openai", "m1", 120, 30, 100, 4, False), r
        assert es[1]["retry"] is True and "error" not in es[1]
        assert (es[2]["input"], es[2]["output"], es[2]["reasoning"]) == (900, 250, 50), es[2]
        assert es[3]["error"] and es[3]["input"] == 0
        assert "Hello" not in log.read_text(encoding="utf-8")  # numbers only, never the text

        rows = {r["feature"]: r for r in usage.summarize(es)}
        assert list(rows) == ["summary", "other"]  # most tokens first
        assert rows["other"]["calls"] == 2 and rows["other"]["retries"] == 1 and rows["other"]["retry_tokens"] == 150
        assert rows["summary"]["errors"] == 1 and rows["summary"]["avg_input"] == 900  # failures not averaged
        assert abs(sum(r["share"] for r in rows.values()) - 1) < 1e-9

        # Anthropic: input_tokens leaves out the cache, which counts as input here
        assert usage.from_anthropic({"input_tokens": 10, "output_tokens": 5, "cache_read_input_tokens": 90,
                                     "cache_creation_input_tokens": 20}) ==             {"input": 120, "output": 5, "cache_read": 90, "cache_write": 20}

        import io
        from contextlib import redirect_stdout
        sys.path.insert(0, str(ROOT / "tools"))
        import usage_report
        buf = io.StringIO()
        with redirect_stdout(buf):
            usage_report.main(["--file", str(log)])
        assert "Tóm tắt biên bản" in buf.getvalue() and "Khác" in buf.getvalue(), buf.getvalue()
    finally:
        srv.shutdown()
        for k, v in old.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v


def _m1_files(starts_py, starts_rs):
    """A fictional WAV of four 1 s tones at 0.5, 4.0, 8.0 and 12.0 s, and two logs whose audio_start
    lines come at the given times among other events."""
    import math
    import wave
    from array import array
    d = Path(tempfile.mkdtemp())
    rate, samples = 16000, array("h", bytes(2 * 16000 * 15))
    for on in (0.5, 4.0, 8.0, 12.0):
        for k in range(rate):
            samples[int(on * rate) + k] = int(9000 * math.sin(2 * math.pi * 440 * k / rate))
    with wave.open(str(d / "m1.wav"), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(samples.tobytes())
    for name, starts in (("python", starts_py), ("rust", starts_rs)):
        recs = [{"t": 0.9, "kind": "src", "text": "Xin chào"}, {"t": 1.1, "kind": "endpoint", "text": ""}]
        recs += [{"t": t, "kind": "audio_start", "text": ""} for t in starts]
        (d / f"{name}.jsonl").write_text("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in recs),
                                         encoding="utf-8")
    return d


def test_m1_latency_compares_two_runs():
    """M1's tool finds the WAV's sentences, takes each one's first audio_start before the next sentence,
    and prints both runs' latencies, median, p90, the difference and the sentences only one run answered."""
    import io
    from contextlib import redirect_stdout
    sys.path.insert(0, str(ROOT / "tools"))
    import m1_latency
    # python: 1.2, 1.5 (a second voice start in that sentence is not the latency), 1.0, none
    # rust: 1.0, 1.8, none, 2.0; and a stray audio_start before any speech
    d = _m1_files([1.7, 5.5, 6.5, 9.0], [0.2, 1.5, 5.8, 14.0])
    assert m1_latency.sentences(d / "m1.wav") == [0.5, 4.0, 8.0, 12.0]
    onsets = m1_latency.sentences(d / "m1.wav")
    a = m1_latency.latencies(onsets, m1_latency.audio_starts(d / "python.jsonl"))
    b = m1_latency.latencies(onsets, m1_latency.audio_starts(d / "rust.jsonl"))
    assert a == [1.2, 1.5, 1.0, None] and b == [1.0, 1.8, None, 2.0], (a, b)
    rows, summary = m1_latency.compare(onsets, a, b)
    assert [r["diff"] for r in rows] == [-0.2, 0.3, None, None], rows
    assert summary["a"] == {"count": 3, "median": 1.2, "p90": 1.5}, summary
    assert summary["b"] == {"count": 3, "median": 1.8, "p90": 2.0}, summary
    assert summary["diff"] == {"count": 2, "median": 0.05, "p90": 0.3}, summary
    assert summary["only_a"] == [3] and summary["only_b"] == [4] and summary["neither"] == [], summary
    assert m1_latency.p90(list(range(1, 11))) == 9 and m1_latency.p90([5]) == 5

    buf = io.StringIO()
    with redirect_stdout(buf):
        code = m1_latency.main(["--wav", str(d / "m1.wav"), str(d / "python.jsonl"), str(d / "rust.jsonl")])
    out = buf.getvalue()
    assert code == 0, out
    assert "| 2 | 4.000 | 1.500 | 1.800 | 0.300 |" in out, out
    assert "| 3 | 8.000 | 1.000 | n/a | n/a |" in out, out
    assert "| rust - python | 2 of 4 | 0.050 | 0.300 |" in out, out
    assert "answered by only python: 3" in out and "answered by only rust: 4" in out, out


def test_m1_latency_refuses_unusable_logs():
    """An empty log, a log with no audio_start, a line that is not a log line and a silent WAV each end
    the tool with exit 2 and a message naming the file and the problem, never a traceback."""
    import io
    from contextlib import redirect_stderr
    sys.path.insert(0, str(ROOT / "tools"))
    import m1_latency
    d = _m1_files([1.7], [1.5])
    (d / "empty.jsonl").write_text("\n", encoding="utf-8")
    (d / "voiceless.jsonl").write_text('{"t": 0.9, "kind": "src", "text": "Xin chào"}\n', encoding="utf-8")
    (d / "broken.jsonl").write_text('{"t": 1.0, "kind": "audio_start", "text": ""}\n{"t": 2.0\n', encoding="utf-8")
    (d / "silent.wav").write_bytes((d / "m1.wav").read_bytes()[:44] + bytes(32000))
    cases = [("empty.jsonl", "m1.wav", "empty.jsonl: the log is empty"),
             ("voiceless.jsonl", "m1.wav", "voiceless.jsonl: no audio_start event"),
             ("broken.jsonl", "m1.wav", "broken.jsonl:2: not a log line"),
             ("python.jsonl", "silent.wav", "silent.wav: no speech louder than"),
             ("missing.jsonl", "m1.wav", "missing.jsonl: cannot read the log")]
    for log, wav, said in cases:
        err = io.StringIO()
        with redirect_stderr(err):
            code = m1_latency.main(["--wav", str(d / wav), str(d / "python.jsonl"), str(d / log)])
        assert code == 2 and said in err.getvalue(), (log, code, err.getvalue())
        assert "Traceback" not in err.getvalue()


def test_usage_window():
    """The token window groups the counted calls, lists the selected group's latest calls, follows
    the period and the grouping chosen, and clears the data only when the user confirms."""
    import tkinter as tk
    from datetime import datetime, timedelta
    from tkinter import messagebox
    from mt import usage, usagewin

    old = os.environ.get("MT_USAGE_PATH")
    log = Path(tempfile.mkdtemp()) / "usage.jsonl"
    os.environ["MT_USAGE_PATH"] = str(log)
    now, long_ago = datetime.now(), datetime.now() - timedelta(days=40)
    rows = [("meeting_speak", "haiku", 1000, 200, False, None, now), ("meeting_speak", "haiku", 1100, 250, True, None, now),
            ("meeting_listen", "sonnet", 3000, 400, False, None, now), ("summary", "opus", 0, 0, False, "429", now),
            ("summary", "opus", 9000, 900, False, None, long_ago)]
    with open(log, "w", encoding="utf-8") as f:
        for feat, model, i, o, retry, err, t in rows:
            e = {"time": t.isoformat(timespec="seconds"), "feature": feat, "provider": "anthropic", "model": model,
                 "ms": 800, "retry": retry, "input": i, "output": o}
            if err:
                e["error"] = err
            f.write(json.dumps(e) + "\n")
    try:
        root = tk.Tk()
    except tk.TclError as e:
        if old is None:
            os.environ.pop("MT_USAGE_PATH", None)
        else:
            os.environ["MT_USAGE_PATH"] = old
        raise Skip(f"no display: {e}")
    root.withdraw()
    asked = []
    ask = messagebox.askyesno
    try:
        w = usagewin.UsageWindow(root)
        w.show()
        root.update()
        names = [w.tree.item(i, "values")[0] for i in w.tree.get_children()]
        assert names == ["Họp: Nghe (phụ đề/giọng dịch)", "Họp: Nói (giọng dịch vào cuộc họp)", "Tóm tắt biên bản"], names  # 30 days
        assert w.tiles["calls"].cget("text") == "4" and w.tiles["errors"].cget("text") == "1"
        assert w.tiles["retry"].cget("text") == "$0", w.tiles["retry"].cget("text")  # these models have no price
        assert w.tiles["cost"].cget("text") == "$0 +?" and "chưa có giá" in w.tile_subs["cost"].cget("text")
        assert w.tree.selection() == ("0",) and len(w.recent.get_children()) == 1  # the top group's calls

        w.tree.selection_set("1")
        root.update()
        notes = [w.recent.item(i, "values")[-1] for i in w.recent.get_children()]
        assert notes[0].startswith("Hỏi lại (sai ngôn ngữ)") and "Hỏi lại" not in notes[1], notes  # newest first
        assert all("chưa có giá" in n for n in notes), notes  # "haiku" is not a priced model id

        w.period.set("Tất cả")
        w.refresh()
        assert w.tree.item(w.tree.selection()[0], "values")[0] == "Họp: Nói (giọng dịch vào cuộc họp)"  # the selection is kept
        assert w.tree.item("0", "values")[0] == "Tóm tắt biên bản"
        w.group.set("Model")
        w.refresh()
        assert [w.tree.item(i, "values")[0] for i in w.tree.get_children()] == ["opus", "sonnet", "haiku"]

        usage.listeners.append(w.refresh)  # as the app does (through its Tk queue)
        usage.record("anthropic", "haiku", {"input": 5, "output": 1}, 10)  # a new call: shown at once
        root.update()
        assert w.tiles["calls"].cget("text") == "6"

        messagebox.askyesno = lambda *a, **k: asked.append(a) or False
        w._clear()
        assert asked and log.exists()  # asked, the user said no
        messagebox.askyesno = lambda *a, **k: True
        w._clear()
        assert not log.exists() and not w.tree.get_children()
        assert w.empty.winfo_manager() == "place" and "Chưa có lượt gọi" in w.empty.cget("text")  # the empty note shown
        w.close()
        assert not w.is_open
    finally:
        messagebox.askyesno = ask
        usage.listeners.clear()
        root.destroy()
        if old is None:
            os.environ.pop("MT_USAGE_PATH", None)
        else:
            os.environ["MT_USAGE_PATH"] = old


def test_raw_log_write_failure_closes_handle():
    import app as app_mod

    class BrokenFile:
        def __init__(self): self.closed = False
        def write(self, _text): raise OSError("disk full")
        def close(self): self.closed = True

    app = app_mod.App.__new__(app_mod.App)
    file = BrokenFile()
    app._raw = {"listen": (file, time.monotonic())}
    notes = []
    app.note = lambda message, error=False: notes.append((message, error))
    app._raw_write("listen", "src", "hello")
    assert file.closed and "listen" not in app._raw and len(notes) == 1 and notes[0][1]
    app._raw_write("listen", "src", "again")
    assert len(notes) == 1


def test_mic_routing_kept_while_paused():
    """Nói into a cable: a pause keeps the meeting apps' mic on the cable (your own voice goes into it
    then, OwnVoice); only a full stop puts the real mic back. Moved back on pause, a call's mic opened
    during the pause would stay on the real mic after going on."""
    import threading
    import app as app_mod
    from mt import approute, settings

    class FakeRouter:
        held = ()

        def __init__(self): self.calls = []
        def pending(self): return True
        def route(self, target, also=()): self.calls.append(("route", target)); return []
        def restore(self, only=None): self.calls.append(("restore",)); return []

    real_supported = approute.supported
    approute.supported = lambda: True
    try:
        a = app_mod.App.__new__(app_mod.App)
        a.cfg = settings.Settings()
        a.cfg.speak.enabled, a.cfg.speak.voice_out, a.cfg.mic_auto = True, "CABLE Input", True
        a.cfg.listen.enabled = False  # only the mic side is under test
        a.state = {}
        a.router, a.mic_router = FakeRouter(), FakeRouter()
        a._route_lock, a._route_failed, a._mic_route_failed = threading.Lock(), None, None

        def tick():
            a._route_result, a._route_at, a._route_job = None, 0.0, None
            a._update_routing(force=True)
            if a._route_job is not None:
                a._route_job.join(2)
            return [c[0] for c in a.mic_router.calls]

        a.active, a.paused = True, False
        assert a._mic_routing_wanted() == "CABLE Input"
        a.active, a.paused = False, True  # what toggle_pause sets
        assert a._mic_routing_wanted() == "CABLE Input"
        assert "restore" not in tick()
        a.active, a.paused = False, False  # stopped: the real mic back
        assert a._mic_routing_wanted() == ""
        assert tick()[-1] == "restore"
    finally:
        approute.supported = real_supported


def test_pricing():
    """The estimated cost follows each provider's way of billing: cache, long prompts, DeepSeek's
    off-peak hours, OpenRouter's own figure or its vendor's price, Soniox's audio time; prices.json
    overrides the built-in table, a model without a price is reported as unknown."""
    from datetime import datetime, timezone
    from mt import pricing, usage
    pr = pricing.Prices()
    close = lambda a, b: abs(a - b) < 1e-9  # noqa: E731

    # Claude Opus 5.5: $4 in, $20 out, $0.20 cache read; input counts the cached part too
    e = {"provider": "anthropic", "model": "claude-opus-5-5", "input": 1_000_000, "cache_read": 500_000,
         "output": 100_000}
    assert close(pr.cost(e), 0.5 * 4 + 0.5 * 0.20 + 0.1 * 20)
    assert close(pr.cost({**e, "model": "claude-opus-5-5-20261101"}), pr.cost(e))  # a dated id
    # Haiku 5.5 beyond 100K input tokens: $0.50 / $2.50
    assert close(pr.cost({"provider": "anthropic", "model": "claude-haiku-5-5", "input": 200_000, "output": 0}),
                 0.2 * 0.50)

    # DeepSeek: peak prices on weekdays 01-04 and 06-10 UTC, half otherwise
    def local(y, mo, d, h):  # a UTC time written the way usage.jsonl stores it (local, no zone)
        return datetime(y, mo, d, h, tzinfo=timezone.utc).astimezone().replace(tzinfo=None).isoformat()
    ds = {"provider": "deepseek", "model": "deepseek-flash", "input": 1_000_000, "output": 0}
    assert close(pr.cost({**ds, "time": local(2026, 11, 18, 7)}), 0.30)       # Wednesday 07:00 UTC
    assert close(pr.cost({**ds, "time": local(2026, 11, 18, 12)}), 0.15)      # Wednesday noon
    assert close(pr.cost({**ds, "time": local(2026, 11, 21, 7)}), 0.15)       # Saturday

    # OpenRouter: the cost it reported, else the vendor's price
    assert pr.cost({"provider": "openrouter", "model": "x/y", "input": 5, "cost_usd": 0.0123}) == 0.0123
    assert close(pr.cost({"provider": "openrouter", "model": "anthropic/claude-haiku-5.5", "input": 50_000,
                          "output": 1_000_000}), 0.05 * 0.10 + 0.50)
    assert usage.from_openai({"prompt_tokens": 1, "completion_tokens": 2, "cost": 0.5})["cost_usd"] == 0.5

    # Soniox: an hour of meeting audio, 15,000 text tokens back; 10 minutes of speech made
    assert close(pr.cost({"provider": "soniox", "model": "stt-rt-v6", "audio_s": 3600, "output": 15_000}),
                 0.06 + 0.06)
    assert close(pr.cost({"provider": "soniox", "model": "tts-rt-v2", "audio_out_s": 600, "input": 0}), 0.70 / 6)

    # no price: unknown when it used something, free when it failed before any token
    assert pr.cost({"provider": "openai", "model": "gpt-9", "input": 10}) is None
    assert pr.cost({"provider": "openai", "model": "gpt-9", "error": "429"}) == 0.0

    # prices.json: a model changed, one added, the rest kept; a broken file keeps the defaults
    f = Path(tempfile.mkdtemp()) / "prices.json"
    assert pricing.write_template(f) == f and pricing.Prices.load(f).table == pricing.DEFAULTS
    f.write_text(json.dumps({"usd_vnd": 25000, "prices": {"openai": {"gpt-9": {"in": 1, "out": 2}},
                                                          "anthropic": {"claude-opus-5-5": {"in": 3, "out": 15}}}}),
                 encoding="utf-8")
    custom = pricing.Prices.load(f)
    assert close(custom.cost({"provider": "openai", "model": "gpt-9", "input": 1_000_000}), 1.0)
    assert close(custom.cost({"provider": "anthropic", "model": "claude-opus-5-5", "output": 1_000_000}), 15.0)
    assert custom.find("anthropic", "claude-haiku-5-5") == pricing.DEFAULTS["anthropic"]["claude-haiku-5-5"]
    assert custom.vnd(2) == 50000
    f.write_text("{not json", encoding="utf-8")
    assert pricing.Prices.load(f).table == pricing.DEFAULTS
    # a hand-edited entry missing "out" (or with a word for a number) keeps the default, never breaks cost()
    f.write_text(json.dumps({"prices": {"anthropic": {"claude-opus-5-5": {"in": 3},
                                                      "claude-sonnet-5-5": {"in": "2", "out": 10}},
                                        "openai": {"gpt-9": {"out": 2}}}}), encoding="utf-8")
    broken = pricing.Prices.load(f)
    assert broken.find("anthropic", "claude-opus-5-5") == pricing.DEFAULTS["anthropic"]["claude-opus-5-5"]
    assert broken.find("anthropic", "claude-sonnet-5-5") == pricing.DEFAULTS["anthropic"]["claude-sonnet-5-5"]
    assert broken.find("openai", "gpt-9") is None
    assert close(broken.cost({"provider": "anthropic", "model": "claude-opus-5-5", "output": 1_000_000}), 20.0)
    f.write_text(json.dumps({"prices": [1]}), encoding="utf-8")
    assert pricing.Prices.load(f).table == pricing.DEFAULTS
    f.write_text(json.dumps({"prices": {"deepseek": {"deepseek-flash": {
        "in": 0.3, "out": 1.0, "peak": {"offpeak": 0.5, "utc": ["ab"]}}}}}), encoding="utf-8")
    malformed = pricing.Prices.load(f)
    assert malformed.find("deepseek", "deepseek-flash") == pricing.DEFAULTS["deepseek"]["deepseek-flash"]
    assert close(malformed.cost({**ds, "time": local(2026, 11, 18, 7)}), 0.30)

    # the summary: the costliest group first, its share of the cost, retries priced too
    es = [{"feature": "meeting_listen", "provider": "soniox", "model": "stt-rt-v6", "audio_s": 3600, "output": 0},
          {"feature": "summary", "provider": "anthropic", "model": "claude-haiku-5-5", "input": 100_000, "output": 0},
          {"feature": "summary", "provider": "anthropic", "model": "claude-haiku-5-5", "input": 100_000, "output": 0,
           "retry": True}]
    rows = usage.summarize(es, prices=pr)
    assert [r["feature"] for r in rows] == ["meeting_listen", "summary"]  # fewer tokens, more money
    assert close(rows[0]["cost"], 0.06) and rows[0]["audio_s"] == 3600
    assert close(rows[1]["cost"], 0.02) and close(rows[1]["retry_cost"], 0.01)
    assert close(rows[0]["share"], 0.75)
    assert pricing.fmt_usd(0.0004) == "$0.0004" and pricing.fmt_usd(12.345) == "$12.35"
    assert pricing.fmt_vnd(26000.4) == "26.000 đ"


def test_toast_done():
    import tkinter as tk
    from mt.toast import Toast
    try:
        root = tk.Tk()
    except tk.TclError as e:
        raise Skip(f"no display: {e}")
    root.withdraw()
    try:
        toast = Toast(root)
        toast.show("busy", "Đang dịch…")
        assert toast.shown and toast._job
        toast.show("done", "")  # quick translate finished: the note goes, nothing replaces it
        assert not toast.shown and toast._job is None and float(toast.win.attributes("-alpha")) == 0.0
        toast.show("done", "")  # nothing shown: still nothing
        assert not toast.shown
        toast.show("error", "Khoá không hợp lệ")  # errors are still shown
        assert toast.shown and toast.label.cget("text") == "Khoá không hợp lệ"
        toast.destroy()
    finally:
        root.destroy()

def test_hide_ttk_monitor():
    """ttk's hidden theme listener ("TtkMonitorWindow") showed as a blank window after a restart:
    if anything makes it visible, the helper hides it again."""
    from mt import winutil
    if not winutil.IS_WIN:
        raise Skip("Windows only")
    import ctypes
    import tkinter as tk
    from tkinter import ttk
    u = ctypes.windll.user32
    root = tk.Tk()
    try:
        ttk.Style().theme_use("vista")
        ttk.Button(root, text="x").pack()
        root.update()
        from ctypes import wintypes
        mine = []

        def each(h, _lparam):
            b, pid = ctypes.create_unicode_buffer(64), wintypes.DWORD()
            u.GetClassNameW(h, b, 64)
            u.GetWindowThreadProcessId(h, ctypes.byref(pid))
            if b.value == winutil.TTK_MONITOR_CLASS and pid.value == os.getpid():
                mine.append(h)
            return True
        u.EnumWindows(ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)(each), 0)
        if not mine:
            raise Skip("this Tk has no theme monitor window")
        assert winutil.hide_ttk_monitor() == 0  # hidden already: nothing to do
        u.ShowWindow(mine[0], 4)  # SW_SHOWNOACTIVATE: what the user saw
        assert u.IsWindowVisible(mine[0])
        assert winutil.hide_ttk_monitor() == 1 and not u.IsWindowVisible(mine[0])
        # the hook hides it the moment it shows, while Tk pumps messages
        guard = winutil.TtkMonitorGuard()
        guard.start()
        u.ShowWindow(mine[0], 4)
        for _ in range(20):
            root.update()
            if guard.hidden:
                break
            time.sleep(0.02)
        assert guard.hidden == 1 and not u.IsWindowVisible(mine[0]), guard.hidden
        guard.stop()
    finally:
        root.destroy()


def test_ttk_monitor_tamed():
    """ttk's helper window ("TtkMonitorWindow", seen as a blank window when the app was started from a
    terminal) stays invisible even if something shows it: off screen, transparent, not on the taskbar.
    Runs in a fresh interpreter: ttk makes that window once per process, with the first Tk, so after
    the other GUI tests there is none left to check."""
    if sys.platform != "win32":
        raise Skip("Windows only")
    import subprocess
    import textwrap
    code = textwrap.dedent("""
        import ctypes, os, sys, tkinter as tk
        from ctypes import wintypes
        from tkinter import ttk
        sys.path.insert(0, sys.argv[1])
        from mt import winutil
        u = ctypes.windll.user32
        root = tk.Tk()
        ttk.Style().theme_use("clam")  # as the app
        ttk.Button(root, text="x").pack()
        root.update()
        mine = []
        def cb(h, _):
            b = ctypes.create_unicode_buffer(64)
            u.GetClassNameW(h, b, 64)
            pid = wintypes.DWORD()
            u.GetWindowThreadProcessId(h, ctypes.byref(pid))
            if b.value == winutil.TTK_MONITOR_CLASS and pid.value == os.getpid():
                mine.append(h)
            return True
        u.EnumWindows(ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)(cb), 0)
        if not mine:
            print("NONE"); raise SystemExit(0)
        winutil.hide_ttk_monitor()
        h = mine[0]
        u.ShowWindow(h, 4)  # whatever shows it ...
        r = wintypes.RECT()
        u.GetWindowRect(h, ctypes.byref(r))
        alpha, flags = ctypes.c_ubyte(), wintypes.DWORD()
        u.GetLayeredWindowAttributes(h, None, ctypes.byref(alpha), ctypes.byref(flags))
        ex = u.GetWindowLongW(h, -20) & 0xFFFFFFFF
        u.ShowWindow(h, 0)
        root.destroy()
        print("OK" if r.right <= 0 and r.bottom <= 0 and flags.value & 2 and alpha.value == 0
              and ex & 0x80 and not ex & 0x40000
              else f"BAD rect={(r.left, r.top, r.right, r.bottom)} alpha={alpha.value} ex={ex:#x}")
    """)
    root = str(Path(__file__).resolve().parent.parent)
    r = subprocess.run([sys.executable, "-c", code, root], capture_output=True, text=True, timeout=60)
    out = r.stdout.strip()
    if out == "NONE":
        raise Skip("this Tk has no theme monitor window")
    # ... off screen, fully transparent, a tool window (not on the taskbar, not in Alt+Tab)
    assert r.returncode == 0 and out == "OK", (out, r.stderr[-500:])


def test_approute_lint_clean():
    """mt/approute.py has no pyflakes warnings (an unused COM pointer once sat in endpoints())."""
    import subprocess
    r = subprocess.run([sys.executable, "-m", "pyflakes", str(ROOT / "mt" / "approute.py")],
                       capture_output=True, text=True)
    assert r.returncode == 0 and not r.stdout.strip(), r.stdout + r.stderr


def test_runner_names_failures():
    """The runner keeps going after a failure, names each failing test and ends with a pytest-style
    summary: sdlc's ship.py reads these to match failures to .sdlc/baseline.md."""
    import contextlib
    import io
    import re as re_
    from runner import Skip as RunnerSkip, run
    ran = []

    def test_good():
        ran.append("good")

    def test_bad():
        ran.append("bad")
        assert False, "boom"

    def test_absent():
        raise RunnerSkip("no display")

    def test_after():
        ran.append("after")
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = run({"test_good": test_good, "test_bad": test_bad, "test_absent": test_absent,
                    "test_after": test_after, "helper": lambda: ran.append("helper")})
    text = out.getvalue()
    assert code == 1 and ran == ["good", "bad", "after"], (code, ran)
    assert re_.findall(r"^FAILED (\S+)", text, re_.M) == ["test_bad", "test_bad"], text
    assert re_.search(r"^1 failed, 2 passed, 1 skipped in [\d.]+s$", text, re_.M), text
    assert "boom" in err.getvalue()
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        assert run({"test_good": test_good}) == 0
    assert re_.search(r"^1 passed in [\d.]+s$", out.getvalue(), re_.M), out.getvalue()


def test_overlay_settings_written_by_rust_load():
    """The desktop app (Rust) saves a dragged caption box under the same keys: this app reads that file back."""
    from mt import settings
    path = ROOT / "apps" / "desktop" / "fixtures" / "overlay-settings-after.json"
    s = settings.load(path)
    o = s.listen_overlay
    assert (o.preset, o.x, o.y, o.w, o.h, o.rows) == ("custom", 100, 691, 1000, 309, 8), o
    assert (o.layout, o.font_size, o.show_source) == ("lines", 22, True), o
    assert s.listen.source == "app:ms-teams.exe", s.listen
    data = json.loads(path.read_text(encoding="utf-8"))
    assert data["future_flag"] == {"a": 1, "b": [True, None, 2.5]}, data
    assert data["listen_overlay"]["glow"] == "kept by the app that wrote it", data


def test_settings_window_file_written_by_rust_loads():
    """The desktop app's settings window (Rust) writes only the keys it changed: this app reads that file back."""
    from mt import settings
    path = ROOT / "apps" / "desktop" / "fixtures" / "settings-window-after.json"
    s = settings.load(path)
    assert s.current_profile == "Họp nội bộ", s.current_profile
    assert (s.listen.src, s.listen.dst, s.tts_speed) == ("en", "vi", 1.0), (s.listen, s.tts_speed)
    assert (s.listen_overlay.layout, s.listen_overlay.font_size) == ("paragraph", 20), s.listen_overlay
    assert s.run_hotkey == "Ctrl+Alt+R", s.run_hotkey  # app-wide: kept when the profile was used
    assert sorted(s.profiles) == ["Họp nội bộ", "Khách hàng"], s.profiles
    assert s.profiles["Khách hàng"]["tts_speed"] == 1.23, s.profiles["Khách hàng"]
    assert s.profiles["Khách hàng"]["terms"] == "Acme, rent roll", s.profiles["Khách hàng"]
    assert "run_hotkey" not in s.profiles["Khách hàng"], s.profiles["Khách hàng"]
    data = json.loads(path.read_text(encoding="utf-8"))
    assert data["future_flag"] == {"a": 1, "b": [True, None, 2.5]}, data
    assert data["listen"]["glow"] == "kept by the app that wrote it", data
    assert data["speak"]["legacy_x"] == [1, 2, 3], data
    assert data["profiles"]["Họp nội bộ"]["extra"] == "a key of a newer version", data


if __name__ == "__main__":
    sys.exit(run(globals()))

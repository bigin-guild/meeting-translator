---
paths:
  - "mt/audio.py"
  - "mt/proc_capture.py"
  - "mt/approute.py"
  - "mt/echo.py"
  - "mt/echoguard.py"
  - "mt/volume.py"
  - "mt/winutil.py"
---

# Audio rules

- Capture is per-process by default, falling back to the speakers (new Teams) and to a virtual cable. Don't simplify the fallbacks — why: [capture decision](../../knowledge/decisions/2026-12-audio-capture-per-process.md)
- Create PyAudio only via `_new_pa()` / `_end_pa()` (under `_PA_LOCK`); call `com_init()` on new WASAPI threads; open streams on worker threads, never on the Tk thread — [PortAudio and COM](../../knowledge/gotchas/portaudio-com-threading.md)
- Capture is PCM16 mono 16 kHz in, TTS 24 kHz out; `Player` is the single playback queue.
- `Player.echo_ref` must receive exactly the audio that was played, including mixed or tempo-changed audio — [echo loops](../../knowledge/gotchas/echo-and-feedback-loops.md)
- `approute.py` and `volume.py` change system-wide per-app devices and volume: write the restore file BEFORE each change, and restore on stop, pause, quit and source change.
- `echoguard.py` drops a mic sentence only when the words match AND the timing overlaps meeting speech; transcript "Me" lines depend on its ~2 s wait — [echo guard](../../knowledge/decisions/2026-12-echo-guard.md)
- Silence thresholds (`CAPTURE_SILENT`, `APP_AUDIBLE`) were tuned from real logs; re-measure before changing — [silent capture](../../knowledge/gotchas/process-loopback-silence-fallback.md)
- Global hotkeys and click-through window styles live in `winutil.py` — [Tk and hotkeys](../../knowledge/gotchas/tk-windows-overlays-focus-hotkeys.md)
- Process capture needs Windows 10 build 20348+. Check what a process sounds like with `python tools/probe_app_audio.py <seconds> <exe>`.

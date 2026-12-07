# Meeting Translator

Real-time meeting translation for Windows. It captures audio at the OS level, so it works with Teams, Zoom and browser meetings.

- **Listen:** other people speak → live captions and/or a translated voice for you.
- **Speak:** you speak → a translated voice goes into the meeting through a virtual microphone.

Powered by Soniox (STT, translation, TTS). The command line also supports OpenAI `gpt-realtime-translate`.

## Download

**[Download the Windows installer](https://github.com/x088labs/meeting-translator/releases/latest)** (`MeetingTranslator-Setup-<version>.exe`). It installs for the current user without admin rights; Python is not needed. The installer is not code-signed, so if Windows SmartScreen warns, click **More info → Run anyway**. Then enter your Soniox API key in the app.

## Requirements

- Windows 10 build 20348 / Windows 11 (per-process audio capture)
- From source only: Python 3.12 recommended (PyAudioWPatch wheels may be missing on other versions)
- A [Soniox](https://soniox.com) API key (optional: OpenAI, Anthropic, Gemini, DeepSeek or OpenRouter for AI features)
- [VB-Audio Virtual Cable](https://vb-audio.com/Cable/) for the Speak direction; optionally VB-CABLE A+B or Hi-Fi Cable for listening through a cable

## Setup

```powershell
py -m venv .venv; .venv\Scripts\activate
pip install -r requirements.txt
copy .env.example .env    # fill in SONIOX_API_KEY (keys can also be entered in the app)
```

In Teams/Zoom select `CABLE Output` as the microphone. The app plays the translated voice into `CABLE Input`.

## Run and build

```powershell
start.bat    # run the desktop app from source (or: python app.py)
build.bat    # package dist\MeetingTranslator\ and the installer dist\MeetingTranslator-Setup-<version>.exe
```

The installer needs [Inno Setup 6](https://jrsoftware.org/isinfo.php) and installs per user without admin rights. Set the version with `set APP_VERSION=1.2.0`. Virtual cables are not bundled. The installer points users to the VB-Audio download page.

## Features

- **Listen sources:** all system audio except the app's own voice, a single meeting app, or a virtual cable. The source language can be `auto`.
- **Speak modes:** real voice, translate while holding a key, or always translate. The app can move the meeting apps' microphone and speaker to the cable automatically and restore them afterwards.
- **Captions:** floating and click-through, in three layouts (line by line, running text, sentence by sentence), with speaker labels.
- **Voices:** Soniox or cloned voices, one voice per speaker, male/female voice picked by pitch, optional overlapping voices, and catch-up speed.
- **Live transcript (Ctrl+Alt+L) and Notes (Ctrl+Alt+N):** floating windows. Any line can be translated by AI and read into the meeting.
- **Minutes:** a Markdown file per meeting in `Documents\MeetingTranslator`, with fillers removed, and an AI summary.
- **Echo guard:** speech the microphone picks up from the speakers is not read into the meeting.
- **Misheard-language fix:** an AI retranslates sentences that Soniox heard in the wrong language (can be turned off).
- **Profiles, compact bar, tray icon and custom global hotkeys.**

| Hotkey | Action |
|---|---|
| Ctrl+Alt+S / P | Start/stop, pause/resume |
| Ctrl+Alt+V | Toggle real voice / translation |
| Ctrl+Alt+1/2/3 | Switch the speak target language |
| Ctrl+Alt+C / E | Show/hide captions, adjust their position |
| Ctrl+Alt+↑/↓ | Reading speed |
| Ctrl+Alt+L / N | Live transcript, Notes |

API keys are stored in Windows Credential Manager. Settings, logs and notes are stored in `%APPDATA%\MeetingTranslator`.

See the [user guide](docs/user-guide.md) for how each feature works, cable routing, latency figures, CLI options and the engine comparison.

## Command line

```powershell
python tests/smoke_test.py                   # check API keys with generated speech (~$0.01)
python main.py devices                       # list audio devices
python main.py listen --engine soniox        # or --engine openai
python main.py speak --engine soniox --out speakers
```

Useful options: `--terms`, `--voice`, `--device/--mic/--out`, `--file in.wav`, `--log run.jsonl`, `--save-wav out.wav`, `--tts-speed`, `--max-speed`, `--max-lag`.

## Tests

```powershell
python tests/mock_test.py    # engine message flow against a mock server
python tests/pace_test.py    # catch-up logic
python tests/app_test.py     # settings, captions, session, minutes, UI
python tests/golden_test.py  # parity goldens in tests/golden/ still match the Python modules
cargo test --workspace       # Rust core (being ported), checked against those goldens
```

The Rust tests need [rustup](https://rustup.rs) and the MSVC build tools; `rust-toolchain.toml` picks the pinned Rust version with clippy and rustfmt.

## Limitations

- The translated voice starts only after a sentence has been heard, so it lags a few seconds behind the speaker.
- There is no automatic reconnect after a network drop. A Soniox stream is limited to 300 minutes.
- Meeting audio is sent to third-party services. Check your NDA before you use the app in real meetings.

## Project layout

```
app.py, main.py     desktop app (Tkinter), CLI
mt/                 engines (soniox, openai_rt), audio capture/playback, session, UI windows, minutes, AI helpers
tests/              mock, pace, app and smoke tests
tools/              icon, audio probes, overlap and usage reports
build.bat, installer.iss, MeetingTranslator.spec   packaging
Cargo.toml, crates/, apps/   Rust core being ported (mt-core, mt-dsp, mt-engine, mt-platform, mt-cli); not shipped yet
```

## License

Proprietary. Copyright (c) 2026 Bigin. All rights reserved.
The source is published for viewing only; see [LICENSE](LICENSE).
For a commercial license, contact Bigin through https://bigin.vn.

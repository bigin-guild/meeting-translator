# Meeting Translator user guide

Detailed behaviour of the desktop app and the command line. For setup, see the [README](../README.md).

## Installer and virtual cables

The packaged app is a folder (about 80 MB). Copy the whole folder to another PC and it runs without Python. That PC still needs VB-Cable for the speak direction. The desktop app uses the Soniox engine only.

The installer (about 30 MB) needs [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`winget install JRSoftware.InnoSetup`; without it `build.bat` skips this step). It installs for the current user into `%LOCALAPPDATA%\Programs\MeetingTranslator`, needs no admin rights, and adds a Start Menu shortcut and an uninstaller under *Apps*. Set the version with `set APP_VERSION=1.2.0` before running `build.bat`. Uninstalling keeps the settings (`%APPDATA%\MeetingTranslator`) and API keys.

The installer checks whether the PC already has virtual audio cables (it looks for Windows playback devices by driver name): *VB-Audio Virtual Cable* for the speak direction, and a second cable (*VB-Audio Hi-Fi Cable* or *VB-Cable A+B*) for listening "Through a virtual cable". For each missing cable it shows a page that explains it, and the last page has checkboxes that open the VB-Audio download page (VB-Cable is checked by default, the second cable is not because it is optional). The cables are VB-Audio donationware drivers and are not bundled (redistribution needs a VB-Audio licence): users download them, run `VBCABLE_Setup_x64.exe` as administrator and restart. The app installs and runs without the cables.

In Teams/Zoom select `CABLE Output` as the microphone, and lower noise suppression so the TTS voice is not distorted. If `pip` cannot find a wheel for PyAudioWPatch, use Python 3.12.

## Directions and audio sources

- **Two independent directions:** *Listen* (others speak → captions and/or a voice for you) and *Speak* (you speak → translated voice into the virtual mic, with captions so you can check yourself). Listen has On / Translate / Captions / Translated voice switches; Speak has On / Captions, and whether the meeting hears the translated voice or your real voice is set by *Mode*. All of them can be changed while running.
- **Source language `auto`** (the listen default): Soniox detects the language each person speaks. Speech in another language is translated into the target language; speech already in the target language is shown as is (Soniox returns `translation_status: "none"` for it). In the speak direction, anything you say in the target language is read into the meeting as well, because the meeting only hears the virtual mic.
- **Level meters** next to each direction show whether the app hears any sound. After 12 seconds of complete silence the app tells you where to look.
- **Listen from** (Listen card, Devices tab): *All system audio except the app's translated voice* (default), *One meeting app only* (Teams, Zoom, Chrome/Edge for Meet…), or *Through a virtual cable*. Listening to a playback device (loopback) is only offered on Windows versions without per-process capture; that choice saved by an older version is converted to *All system audio*. The first two options use Windows per-process audio capture (Windows 10 build 20348 / Windows 11 or later), so a translated voice played on the same speakers is not translated again. When Windows refuses per-process capture (Teams calls), the app falls back to the speakers and the translated voice can leak in; use *Through a virtual cable* then.
- **Through a virtual cable** (*Listen from*): install [VB-CABLE A+B](https://vb-audio.com/Cable/) as well (the regular VB-Cable is already the speak-direction microphone and cannot be shared). In Teams (Settings → Devices → Speaker) or in the Windows Volume Mixer for the browser, set the output to `CABLE-A Input`; in the app choose *Through a virtual cable: CABLE-A Output*. That app no longer plays to the speakers: Meeting Translator captures the cable at full level for Soniox and plays the original audio back (stereo kept, ~30 ms extra delay) to the translated-voice device (or the default speakers), with its own *Original voice* level and without touching the Windows volume. The translated voice never goes into the cable, so it can never be heard back. A free cable works too: VB-Audio *Hi-Fi Cable* (`Hi-Fi Cable Input` / `Hi-Fi Cable Output`).
  - With *Move app audio to the cable while translating* on (default), starting translation sets the output of every app currently playing sound, and of Teams, Zoom and browsers that are running (before they play), to the cable, through the Windows "app volume and device preferences" setting (an undocumented API, as used by EarTrumpet); stopping, pausing, changing source or quitting gives each app back the device it had. Every change is written to `route_restore.json` first, so after a crash the next launch restores it (an app that is not running then is restored when it starts).
  - Windows only moves audio streams opened *after* the change: pause and resume a playing video (or reload the page). An app that picked its own speaker in its settings (Teams: Devices → Speaker) must be set to *Default* or to the cable; new Teams has no *Default* entry, so pick the cable itself. Teams only shares the screen with sound when its speaker is the Windows default device: to share with sound, temporarily pick your headset from the arrow next to the Teams Mic button, then pick the cable again afterwards.
  - While the listen direction is not running (not started, paused, stopped) and the app is open, the app keeps playing the cable to the speakers so you still hear the meeting; after quitting the app, pick your real speakers in Teams again. If the move fails (Windows changed the API), the app says so and explains how to set it by hand. With the switch off or a manual setup, set the output back to the real speakers when you quit, or you will hear nothing. Playing the translated voice into the cable being captured (e.g. when the Windows default speaker is the cable) is refused with a message. If the cable is silent while the PC plays sound elsewhere, the app reminds you to set the output.
  - New Teams does not let per-app capture record call audio (the Volume Mixer shows Teams playing but the capture is silent). The app detects this after about 2 seconds and switches to the Windows default speakers. A translated voice on the same speakers/headset still works: the app knows exactly what it just played and subtracts it from the captured audio (`mt/echo.py`), so the meeting is still heard in full while the translated voice is speaking.
  - Latency (measured on a 57-second English → Vietnamese talk): captions lag ~2 s on average, ~2.8 s at most. The app ends a sentence when the speaker pauses for 0.3 s; otherwise Soniox waits longer and long sentences lag up to ~4.7 s. The translated voice lags ~4–5 s: it can only read a phrase once that phrase has been spoken and translated, and reading the Vietnamese phrase takes about as long again. The voice reads each phrase as soon as Soniox has translated it, without waiting for the end of the sentence.
  - To check what the app hears: `.venv\Scripts\python tools\probe_app_audio.py 60 ms-teams.exe`, then click *Make a test call* in Teams.

## Speak modes and microphone

**Mode** (speak direction) always has three options. In the meeting app select CABLE Output as the microphone, and set "Play translated voice into" to CABLE Input:

- *Real voice (no translation)*: the microphone goes straight into the meeting (full quality, about 30 ms delay). No Soniox, no cost.
- *Translate while holding a key* (Right Ctrl, Right Alt, F8, F9, Pause, side mouse button): normally the meeting hears your real voice. Holding the key fades your real voice out (no click) and the app translates while you speak: each segment Soniox finishes translating is read into the meeting without waiting for you to release the key. Releasing the key ends translation: the untranslated rest is closed as a sentence, translated and read. Your real voice only comes back after the translated voice has finished (at most 10 seconds if Soniox does not answer), so the meeting never hears two voices at once. The Soniox connection is opened only when you press the key (with 0.3 s of audio from before the press so the first word is not lost) and closed after reading, so there is no cost while the key is not held. Successive presses are translated in order.
- *Always ready to translate*: everything you say is translated, with Soniox connected the whole time.

**Move microphones** (Devices tab, Speak card, *Move the Teams, Zoom and browser microphone to the virtual cable while translating*, on by default): when "Play translated voice into" is a virtual mic (e.g. `CABLE Input`) and the speak direction is on, starting translation sets the microphone of Teams, Zoom and browsers to the other end of the cable (`CABLE Output`), through the same Windows setting as *Through a virtual cable*. Only meeting apps are moved; the app itself and recording software (OBS…) keep the real microphone. Pausing keeps the microphone on the cable (your real voice goes into the cable then); stopping, turning Speak off or quitting gives each app back the microphone it had. Every change is written to `mic_route_restore.json` first, so after a crash the next launch restores it. An app that picked its own microphone in its settings must be set to *Default* or `CABLE Output` (new Teams: pick `CABLE Output` itself); a call in progress may need the microphone muted and unmuted.

**When the speak direction is not running** (translation not started, Speak off, or the speak direction failed) and the app is open, even minimised or in the tray, your microphone is routed into the cable: the meeting hears your real voice instead of silence. This only applies when "Play translated voice into" is a virtual mic (name contains CABLE, Virtual, VB-Audio or Voicemeeter), so your voice is never played to the speakers. After quitting the app the meeting no longer hears you: when not using the app, switch the meeting app's microphone back to the real one.

## Speed and volume

- **Speed:** *Reading speed* (0.7–1.3, Meeting tab: one slider each for Listen and Speak) and *Catch up* (1.0–1.5, Translated voice tab), changeable while running; Ctrl+Alt+↑/↓ changes the listen reading speed.
- *Original voice* (10–100%, Meeting tab, Listen card) sets the meeting app's volume in the Volume Mixer. By default it is only lowered while the translated voice is speaking and then restored; untick that box to lower it for the whole meeting. The app amplifies the captured audio again so recognition is not affected. The original volume is restored on stop or quit, and on the next launch after a crash.
- *Translated for you* and *Translated into the meeting* (0–200%, Translated voice tab) set the translated-voice volume of each direction.
- *Your real voice* (Translated voice tab): the microphone going straight into the meeting (Real voice mode, while the translate key is not held, when the speak direction is not running). *Auto level* raises a quiet microphone to the level of the translated voice (at most +20 dB, without clipping); *Reduce background sound* lowers anything more than 14 dB quieter than your voice (distant speakers, TV, room speakers) while you are not speaking; *Volume* 0–200% is applied after that. Changeable while running.

## Voices

*Translated voice* (Translated voice tab) reads the meeting translation to you (listen direction); *Speaking voice* is your voice into the meeting (speak direction, always one voice). Enter a Soniox voice name (Adrian, Maya, Daniel…) or the ID of a voice you cloned in the Soniox Console (Project → Voices); a wrong name is reported as soon as you press Enter.

- *One voice per speaker* (listen direction): each person in the meeting is read in their own voice. The *Translated voice* box accepts several voices separated by commas, in speaker order (`Daniel, Maya, Owen`); when the list runs out the app picks other voices. This relies on Soniox telling speakers apart, so it can be wrong when two people talk over each other or sound alike; speaker numbers restart when the listen direction restarts.
- *Pick a male/female voice by speaker*: the app measures voice pitch (`mt/pitch.py`) and reads with a voice of the same kind, preferring the voices in the *Translated voice* box. Each sentence is judged by the pitch of its own source sentence (Soniox sends the translation right after each source segment, so the app knows which audio a translated sentence belongs to): below 150 Hz is male, above 175 Hz is female. Sentences that are too short or in between follow the overall verdict for that speaker (below 160 Hz is male). So when Soniox merges a man and a woman into the same *Speaker N*, each sentence is still read with the right kind of voice; very short sentences of a merged speaker can still be wrong. Children are classed as female. The log `%APPDATA%\MeetingTranslator\logs\pitch-<date>-<time>.log` records each speaker's pitch (when it changes by 5 Hz) and every sentence read: whose it was, its pitch, whether the gender came from the sentence or the speaker, and the voice used (the 20 newest files are kept).
- *Speaker names*: once the app has measured a voice (with *Pick a male/female voice by speaker* on), captions and the transcript show **Male 2** / **Female 3** instead of *Speaker 2* (the number is Soniox's, recounted when the listen direction reconnects; measured in real meetings: known 0.1–1.6 s after the person starts speaking). Captions show the name even when only one person has spoken (toggle with *Show speaker*). In *Line by line* and *Running text*, when one person talks long enough that the name at the start has scrolled out of the box, the top line starts again with that name ("Male 2: …", replacing a few of the oldest words) so you always know who is speaking.
- *Allow 2 translated voices at once when the speaker changes* (Meeting tab, Listen card; off by default, applies immediately while running): when one person speaks right after another, the new person's translated voice starts at once instead of waiting for the previous voice to finish. Measured on logs of real meetings: at a speaker change, the new voice's wait drops from a median of 1.2 s to 0.5 s, p90 3.6 s → 1.1 s (`docs/goals/overlap-voices.report.md`; that is an estimate). At most 2 voices at a time; a third person waits until one voice finishes. On headphones (2-channel devices) the first voice leans left and the second leans right, not fully, so a single voice is still heard in both ears; when a new voice starts, the one already speaking drops to 60% until the end of its sentence. A person only gets a separate voice after 2 of their sentences have been read (a speaker label Soniox creates by mistake for a moment is still read in turn as before). Each voice has its own TTS connection at no extra cost (TTS is billed per character). With *Raw log* on, the `played` event records when each sentence actually starts playing; to measure the real wait: `.venv\Scripts\python tools\measure_overlap.py real --calib calib.json` (calib.json: see the report).

## Captions

Preset or free position, font size, background opacity, source text, auto-hide on silence. Only final text is shown, so text on screen is never rewritten; the exception is other people speaking in the target language already (e.g. a Vietnamese speaker speaking Vietnamese while you translate into Vietnamese), whose non-final text is shown too, dimmed and still subject to change: Soniox finalises that kind of speech very late (measured in real meetings: ~5.4 s, versus ~1 s for translated speech), and waiting for final text would leave captions far behind the voice. Three *Display* styles:

- *Line by line* (default, like live TV subtitles): the box is exactly *Lines* tall (1–12; dragging the box taller/shorter also changes the line count). Text flows from the top line down; once the box is full, new text is always on the bottom line and the whole block moves up one line at a time.
- *Running text (like the transcript)*: each turn is one flowing paragraph of translation (not split into source/translation pairs per sentence), with the source as a small separate paragraph above if enabled; a new paragraph starts when the speaker changes, when the speaker stops, or after a pause of ≥0.6 s at the end of a sentence; the speaker name is shown only when the speaker changes; text appears at once (not word by word); the box is exactly *Lines* tall with new text on the bottom line.
- *Sentence by sentence*: *Keep previous sentences* (0–10 finished sentences plus the current one); an old sentence only leaves the box when the translation of a new sentence starts to appear; the box grows for long sentences.

Listen captions show *Speaker 1:*, *Speaker 2:*… (one colour per person) on the sentence whenever the speaker changes, even when only one person has spoken; turn off with *Show speaker*.

Normally the mouse clicks through the captions; hold Ctrl to drag them elsewhere, Ctrl+Alt+E to drag and resize the box.

## Minutes and summary

Each translation run writes a two-way Markdown file to `Documents\MeetingTranslator`. *Minutes* tab → *Summarise with Claude* (model `claude-opus-5-5`, with a fallback when refused) creates a `.tomtat.md` file with a summary, decisions, action items and open questions.

- Other people in the meeting are separated by voice: *Speaker 1*, *Speaker 2*… (Soniox tells them apart and can be wrong; numbers restart when the listen direction restarts). Source and translation always share one entry, split by the segments Soniox returns.
- Fillers (um, uh, mm-hmm, ờ, ừm) and stutters ("I, I, I think", "tôi sẽ tôi sẽ") are removed from the minutes and from the translated voice; captions remove fillers as soon as they appear but keep stutters (the following words are needed to know). "Kiểu như," used as a filler (the translation of "like,", between two commas or at the start of a sentence) is removed too; "kiểu như Python" is kept. An entry that is only backchannel noise is neither written nor read. "Yeah", "Okay", "Ừ" are kept in captions and minutes because they are answers, but the translated voice does not read a sentence that is only "Ừ.", "Ờ.", "À." or "Vâng.". The raw log keeps everything verbatim.
- **Microphone picking up the speakers** (no headset): a sentence the listen direction just recognised, if the microphone picks it up again, is not read into the meeting, not written as *Me* and not shown in the speak captions (right after someone in the meeting spoke, speak captions appear about 1 second later to allow the comparison). The app matches words and speaking time (`mt/echoguard.py`): a sentence is only dropped when it was spoken exactly while the meeting side was speaking (by Soniox's audio timestamps), so an answer you give right after a question is kept even when it repeats the question's words. The app does not cancel echo, so badly mis-recognised sentences can still get through (tried on a real meeting: 88 *Me* entries went down to 20, with nothing you actually said lost). The app warns once per session when this happens; a headset is still the safest option.

## Sentences misheard as another language

When a speaker switches language (e.g. Korean right after Vietnamese), Soniox can hear the first few words of the sentence as the target language. Words in the target language are not translated, so that part is lost (`아침에 메일` became "À, chị mê mấy"). The app detects this when, within one sentence of one speaker, at most 5 target-language words come right before source speech in another language. It then holds the translation of the rest up to the end of the first sentence and asks an AI to translate the whole sentence again, guessing the beginning from how it sounds. If the AI takes more than 2 seconds or fails, Soniox's translation is used as before.

That sentence is sent to the AI provider; turn this off in the Settings tab under *Retranslate misheard sentences with AI* (on by default), and then no meeting sentence is sent to an AI. The app picks the fastest AI among the providers you entered keys for (measured through OpenRouter on real sentences: GPT-5.6 Luna, about 1.5 seconds; so OpenAI or OpenRouter are preferred). With *Raw log* or *Save audio* on, each retranslated sentence is written as a line to `logs\mishear.log` (the source, the AI's translation and Soniox's); with *Save audio* on, the audio clip `logs\mishear-<direction>-<time>.wav` is saved too. With both off, nothing is written to disk. A sentence misheard entirely, with no word in another language, cannot be detected.

## Live transcript (Ctrl+Alt+L)

A floating window showing every finished sentence of the meeting in both directions (time, *Speaker N* or *Me*, source and translation), even with *Save minutes* off. Open it with the hotkey (changeable in the Settings tab under "Meeting hotkeys"), the *Live transcript* button on the Meeting tab or the tray menu; press the hotkey again or ✕ to hide it, and new sentences keep arriving while hidden.

- Each line has a button for each language assigned to Ctrl+Alt+1/2/3 on the Speak card: clicking it reads that sentence into the meeting with the speak direction's translated voice, in that language (e.g. an American missed a Korean sentence: click EN), after the sentence currently being read; the speak direction's target language does not change. If the sentence is already in that language it is read directly; otherwise an AI translates the **source** (the existing translation is sent along as a reference for misheard words; a sentence already corrected for a language mishearing is translated from the corrected translation), with only the *Translation terms* that occur in the sentence.
- AI: Claude Haiku 5.5 first (measured through OpenRouter: ~1.3 s, ~$0.00003 per sentence), then other fast AIs you have keys for. Resting the mouse on a language button for ~0.15 s pre-translates that line (only while the speak direction is running), so clicking reads sooner. In *Translate while holding a key* mode, replayed sentences go through a TTS connection kept open (at no cost).
- Progress shows right under the sentence (*translating…*, *reading…*, *read*, errors), and the minutes get an extra line *Replayed EN: …*. Buttons are dimmed when the speak direction is not running, is using the real voice, or has no translated-voice output selected (hover to see why).
- The window stays on top, does not take focus from the meeting app, and lets the mouse click through until you hold Ctrl (hold Ctrl to click language buttons, drag or resize; Ctrl + Shift + wheel to scroll). Ctrl + mouse wheel (or *Transcript opacity* in the Settings tab) sets the opacity 30–100%; position, size and opacity are remembered.
- A line ends when the speaker changes, when Soniox detects that the speaker stopped (~1.5 s of silence), or after a pause of ≥0.6 s at the end of a sentence; target-language speech without pauses is cut at a sentence end after ~800 characters. The 500 newest sentences are kept (the minutes file keeps everything). What someone else is saying right now appears at once at the bottom (dimmed, *speaking…*, no buttons yet) and updates like the captions. Your own sentences appear ~2 seconds late (waiting for the echo check); replayed sentences use the main voice, not the per-speaker voice.

## Notes (Ctrl+Alt+N)

A floating window to write and view notes during the meeting (agenda, names, figures, points to make). Open it with the hotkey (changeable in the Settings tab), the *Notes* button on the Meeting tab or the tray menu; press the hotkey again or ✕ to hide it. The app saves after every keystroke to `%APPDATA%\MeetingTranslator\notes.txt`. The window stays on top; drag the title bar to move it, an edge or corner to resize. Ctrl + mouse wheel (or *Notes opacity* in the Settings tab) sets the opacity 30–100%, Ctrl + Shift + wheel changes the font size; all are remembered. Unlike the live transcript, this window takes mouse and keyboard like a normal window.

**Reading a note line into the meeting:** each line ending with Enter is one sentence. Hovering over a line shows a button for each language assigned to Ctrl+Alt+1/2/3. Clicking it has an AI translate the line into that language and the speak direction's translated voice reads it into the meeting, after the sentence currently being read. Bullets (`-`, `•`, `1.`, `2)`) are not read. Resting the mouse on a button for ~0.15 s pre-translates. Progress shows on the bottom line of the window, and the minutes get an extra line *Replayed EN (notes): …*. Buttons are dimmed under the same conditions as in the live transcript.

## Other settings

- **Profiles:** save languages, terms, devices, captions and speed as a profile per customer or meeting type; switch with the *Profile* box at the top of the window.
- **No translation** (listen direction): with *Translate* off the app only recognises speech and shows the source as captions (the minutes mark it as *Source*), with no translation cost. The speak direction always translates.
- **Translation quality (experimental)** (Settings tab):
  - *Fast sentence end*: the listen direction closes a sentence whenever the speaker pauses for 0.3 s; off is ~1–2 s slower but Soniox translates the whole sentence.
  - *Raw log*: each run writes every Soniox event, including interim results and sentence ends, to `%APPDATA%\MeetingTranslator\logs\<listen|speak>-<date>-<time>.jsonl` (the first line is the configuration; the `language` event records the language Soniox detects each time it changes).
  - *Save audio*: writes exactly the audio sent to Soniox (16 kHz mono WAV, about 115 MB/hour) to a `.wav` file of the same name, and the translated voice the app played to `<listen|speak>-voice-<date>-<time>.wav` (overlapping voices mixed as played, sped up if it had to catch up, before volume; silence where the app did not speak, so it lines up in time with the captured audio). Logs and audio files contain meeting content; delete them when no longer needed.
- **Compact mode:** the *Compact* button (or tray menu) turns the app into a small floating bar, by default top-right: *Start / Stop* to translate, *Expand* to return. The position and mode are remembered.
- **System tray:** the icon colour shows the state (grey off, yellow connecting, green translating, red error). Right-click menu: start/stop, use real voice, captions, adjust position, live transcript, notes, open minutes, quit. Closing the window minimises the app to the tray.
- **API keys** (Settings tab): stored in Windows Credential Manager, never written to a file. A `.env` file next to the app is still read and takes precedence.
- **Global hotkeys:** Ctrl+Alt+S start/stop, Ctrl+Alt+P pause/resume (writes to the same minutes, no cost while paused), Ctrl+Alt+V switch between real voice and translation, Ctrl+Alt+1/2/3 translate your speech into the language assigned to that key without reconnecting, Ctrl+Alt+C show/hide captions, Ctrl+Alt+E adjust position, Ctrl+Alt+↑/↓ reading speed.
- **Custom hotkeys:** in the Settings tab (*Meeting hotkeys*) and on the Speak card (*Language keys*), click a key box and press the new combination (Esc keeps the old key, Delete disables it). A single key F1–F24, Pause, Scroll Lock or Insert also works. The app rejects a key that clashes with another hotkey, and tells you when a key is already taken by another app.
- Settings are stored in `%APPDATA%\MeetingTranslator\settings.json`. Only one instance of the app can run per PC.

## Command line

```powershell
python main.py devices                       # list devices

# Listen: open a meeting or an English video, then run
python main.py listen --engine soniox
python main.py listen --engine openai

# Speak
python main.py speak --engine soniox --out speakers     # try it first, hear it on the speakers
python main.py speak --engine soniox                    # play into the virtual mic (CABLE Input)
python main.py speak --engine openai

# Hear an English video in Vietnamese: in the Volume Mixer set the browser output to CABLE Input
python main.py speak --engine soniox --src en --dst vi --mic "CABLE Output" --out speakers --max-speed 1.2
```

Stop with `Ctrl+C`. Options:

- `--terms "BigIn, corBase, sprint"`: glossary for Soniox. OpenAI does not support a glossary.
- `--voice Adrian`: Soniox TTS voice.
- `--device`, `--mic`, `--out`: pick devices by index or part of the name.
- `--log run.jsonl`: log every event with its time (seconds since start).
- `--save-wav out.wav`: save the translated voice (before speed-up or skipping).
- `--tts-speed 1.1`: Soniox TTS reading speed (0.7–1.3), default 1.1 because Vietnamese translations are usually longer than the source.
- `--max-speed 1.2`: a sentence already synthesised but still waiting its turn is read faster, up to 1.2× (on top of `--tts-speed`), keeping the pitch. Default 1.0 is off. Soniox only.
- `--max-lag 5`: when the translated voice falls more than 5 seconds behind, drop old sentences and jump to new ones; the newest sentence is never dropped. Default 0 is off. Soniox only. Not recommended in meetings.

The smoke test (`python tests/smoke_test.py`) uses Soniox TTS to generate sample English and Vietnamese speech, streams it through STT + translation like a real meeting, and prints the recognised text, the translation and the latency. The audio is saved in `smoke_out/`. TTS audio is very clean, so the result is the best case.

## Comparing the engines

Record about 10 minutes of Vietnamese speech as in a real meeting (with English terms mixed in), saved as 16-bit WAV:

```powershell
ffmpeg -i recording.m4a -ac 1 -ar 16000 -c:a pcm_s16le vi.wav

python main.py speak --engine soniox --file vi.wav --out none --log soniox.jsonl --save-wav soniox.wav
python main.py speak --engine openai --file vi.wav --out none --log openai.jsonl --save-wav openai.wav
```

The file is streamed in real time. In the log, `src` is the recognised source, `dst` the translation, `endpoint` the end of a turn, and `audio_start` when the translated voice starts after a silence. Compare the share of `dst` sentences with a wrong meaning (checked by hand) and the delay from `src` to the next `audio_start`. Do the same for the listen direction with `listen --file`. Cost for 10 minutes: Soniox about $0.03 for STT + translation (TTS not included), OpenAI about $0.34.

| | Soniox (cascade) | OpenAI (single model) |
|---|---|---|
| Control over a sentence before playback | Yes: only final text is read, sentence by sentence | No |
| Glossary | Yes (`context.terms`) | No |
| Voice | Selectable | Follows the speaker's voice, not selectable |
| Mixing Vietnamese and English in one sentence | `language_hints: [vi, en]` | The docs warn it may stutter, or stay silent for parts already in English |
| Latency | Waits for the end of the sentence before TTS | Speaks progressively once it has enough context |

## Engine details and limitations

- Soniox `speak` reads a sentence 0.2 seconds after its final punctuation (`end_flush`), or after 1.2 seconds without new translated text if the sentence has no final punctuation (`idle_flush` in `mt/soniox.py`). Hesitating mid-sentence can split it into two pieces.
- The TTS connection is opened in advance and kept alive with `keep_alive` every 25 seconds. Recognition uses `max_endpoint_delay_ms` 1500 (change it with `SONIOX_ENDPOINT_DELAY_MS`).
- The translated voice only starts after the source sentence has been heard, so a 4-second sentence lags at least about 4 seconds behind the moment the speaker started it.
- No automatic reconnect when the network drops. Soniox limits a stream to 300 minutes.
- Proxy: the app uses the Windows proxy (Settings > Network > Proxy, manual setup) or the `HTTP_PROXY`, `HTTPS_PROXY` and `NO_PROXY` environment variables, which win when set. The Anthropic summary uses the same proxy but ignores the Windows bypass list; it honours only `NO_PROXY`. Soniox and OpenAI realtime need an `http://` proxy: a SOCKS or `https://` proxy stops the session with an error and never connects directly. A proxy script (PAC) or automatic detection is not read.
- Command line only: the microphone is always open (no hold-to-translate), captions appear in the console, and the translated voice only goes to the virtual mic.
- Default models: `stt-rt-v6`, `tts-rt-v2`, `gpt-realtime-translate`, `gpt-realtime-whisper` (source transcript). Change them with environment variables; see the top of each engine file.

## Source files

```
app.py              desktop app (Tkinter)
main.py             CLI, logging, orchestration
build.bat           PyInstaller packaging; tools/make_icon.py creates the icon
installer.iss       Inno Setup installer (called by build.bat)
mt/session.py       runs the Listen/Speak directions in the background for the app
mt/soniox.py        STT + translation, TTS
mt/openai_rt.py     gpt-realtime-translate
mt/audio.py         WASAPI loopback / mic / playback, WAV reading, resampling
mt/proc_capture.py  per-process audio capture (WASAPI process loopback, ctypes)
mt/approute.py      move apps' audio devices to the cable and restore them
mt/echo.py          subtract the app's own voice from captured audio
mt/echoguard.py     detect meeting audio the microphone picked up from the speakers
mt/pitch.py         voice pitch for male/female voice choice
mt/pace.py          catch up: speed up queued sentences
mt/overlay.py       floating caption window
mt/captions.py      turns events into caption lines
mt/transcript.py    two-way meeting minutes
mt/transcriptwin.py live transcript window, replay buttons
mt/noteswin.py      floating notes window
mt/linetrans.py     translate one sentence to replay it into the meeting
mt/mishear.py       retranslate sentences misheard as another language
mt/fillers.py       remove fillers and stutters
mt/summary.py       summarise the minutes with Claude or another provider
mt/llm.py           AI providers (Anthropic, OpenAI, Gemini, DeepSeek, OpenRouter)
mt/usage.py         log token usage of every AI call (usage.jsonl)
mt/pricing.py       estimated cost of AI calls from published prices
mt/usagewin.py      AI token usage window
mt/volume.py        per-app volume (Windows Volume Mixer)
mt/keystore.py      API keys in Windows Credential Manager
mt/settings.py      app settings (JSON)
mt/tray.py          system tray icon
mt/toast.py         small notice next to the mouse pointer
mt/winutil.py       global hotkeys, click-through windows (ctypes)
mt/text.py          sentence splitting, console display
tests/mock_test.py  message-flow tests against a mock server
tests/pace_test.py  catch-up tests
tests/app_test.py   settings, captions, session, hold-to-translate, minutes, profiles, keys, summary, capture, UI
```

# Events and commands of the core

Every event of the Python version at tag `python-baseline-2026-12-03`, read from the code (not from the spec's list), and the commands the interface sends. The Rust types are in `crates/mt-core/src/events.rs` (`Event`, `Command`); names and payloads are Python's, with no rename and no merge (Q2 of `meeting-translator-spec@5e57783:handoff/loi-rust.md`). Spec: `meeting-translator-spec@5e57783:architecture/kien-truc-dich.md` ("Hợp đồng lệnh và sự kiện"). `python tests/golden_test.py` checks that the Events table names every kind the code emits (`mt/soniox.py`, `mt/session.py`, `mt/openai_rt.py`, the log writers of `main.py` and `app.py`) or reads (`App.on_event`, `mt/captions.py`, `mt/transcript.py`, `mt/text.py`, `mt/echoguard.py`, `mt/session.py`, `mt/soniox.py`, `main.Sink`), and nothing else; `cargo test` checks that it names every `Event` and `Command` variant.

**Direction.** `engine → session`: emitted by an engine (`soniox.translate`/`speak`, `openai_rt.translate`) through its `emit(kind, payload)`; the session passes it on to the app as `on_event(direction, kind, payload)` unless the row says otherwise. `session → app`: emitted by `Session` itself. `log only`: written by a log writer, never emitted.

**Payload.** The Python value. `str ""` means the payload is always the empty string (`ev("stopped")` defaults to it). A tuple is written to the log as a JSON list. `number` keeps Python's type, int or float, which depends on the path (Rust `Num`).

**Logged.** `app`: the app's raw log (`App._raw_write`, setting "Ghi log thô"; every event `on_event` gets except `level`). `cli`: the CLI log (`main.py --log`, `Sink._write_log`), which skips `dst_partial`, `tts_*`, `audio` and empty payloads except `endpoint`, and which only runs `soniox.translate` (listen), `soniox.speak` (speak, no diarization, no echo check, no repair) or `openai_rt.translate`. `no`: never written.

**The log line.** `{"t": <seconds since the log opened, round(…, 3)>, "kind": <name>, "text": <payload>}` through `json.dumps(…, ensure_ascii=False)` (the app adds `default=str`, which no logged payload needs), one per line; Rust `LogRecord`. Python writes `NaN`/`Infinity` for a non-finite float, which no JSON reader takes back; no logged payload can carry one. `tools/measure_overlap.py` reads these logs too (`speaking`, `played`, `error`). The writer writes any event whose payload has a JSON form; which kinds reach a log is the caller's filter (the Logged column), so the golden's `cli` lines are what `Sink._write_log` writes for each event, not what a `main.py --log` run contains.

**One payload rule per kind.** No kind has a payload that differs between its emitters. `tts_start`, `tts_end` and `audio` are bare on track 0 and `(track, payload)` on an overlap track (`soniox._on_track`); the session unwraps the pair before anything reaches the app, so the form follows the track, not the emitter (Rust: a `track` field, 0 = bare). `replayed` has two shapes, both written by every emitter that writes it.

## Events

| Event | Direction | Payload | Emitted by | Read by | Logged |
|---|---|---|---|---|---|
| `src` | engine → session | str: final original words | `soniox._transcribe`, `soniox._Mishear.final`, `openai_rt.translate` (text deltas) | `App.on_event`, `captions` (`Captions`, `Paragraphs`), `transcript.Transcript.feed`, `text.Display`, `echoguard.EchoGate`, `session.SelfEchoFilter` (boundary), `Session._run` (echo guard), `soniox.speak` (echo text) | app, cli |
| `dst` | engine → session | str: final translated words | `soniox._transcribe`, `soniox._Mishear` (its own or the AI's translation), `openai_rt.translate` (text deltas) | `App.on_event`, `captions`, `transcript`, `text.Display`, `echoguard.EchoGate`, `session.SelfEchoFilter` (boundary), `soniox.speak` (what is read out) | app, cli |
| `same` | engine → session | str: final words already in the target language | `soniox._transcribe`; `session.SelfEchoFilter` (a held phrase passed on) | `App.on_event`, `captions`, `transcript`, `text.Display`, `echoguard.EchoGate`, `session.SelfEchoFilter`, `Session._run` (echo guard), `soniox.speak` (read when `speak_same`) | app, cli |
| `src_partial` | engine → session | str: the unstable tail of the original (empty when it ends) | `soniox._transcribe` | `App.on_event`, `captions`, `transcript`, `Session._run` (echo guard activity) | app, cli |
| `dst_partial` | engine → session | str: the unstable tail of the translation | `soniox._transcribe` | `App.on_event`, `captions`, `transcript`, `text.Display`, `Session._run` (echo guard activity) | app |
| `same_partial` | engine → session | str: the unstable tail of target-language speech | `soniox._transcribe`; `session.SelfEchoFilter` (passed on) | `App.on_event` (listen only), `captions`, `session.SelfEchoFilter` | app, cli |
| `same_echo` | session → app | str: a `same` phrase (or `same_partial`) that is the app's own voice heard back | `session.SelfEchoFilter` (listen, while the voice plays on the captured device) | none (raw log only) | app |
| `speaker` | engine → session | str: the speaker label ("1", "2", …) before their first final words | `soniox._transcribe` (diarization) | `App.on_event`, `captions`, `transcript`, `session.SelfEchoFilter` (boundary), `soniox.speak` (voice per speaker) | app |
| `dst_speaker` | engine → session | str: whose words the arriving translation is | `soniox._transcribe` (diarization) | `App.on_event` (listen), `captions.Paragraphs`, `soniox.speak` (voice per speaker) | app |
| `language` | engine → session | str: the language the original is heard in, when it changes | `soniox._transcribe` | none (raw log only) | app, cli |
| `pause` | engine → session | number: ms of silence between two final original words (≥ `PAUSE_BREAK_MS`) | `soniox._transcribe` | `App.on_event`, `captions.Paragraphs`, `transcript`, `session.SelfEchoFilter` (boundary) | app, cli |
| `endpoint` | engine → session | str "": the utterance ended | `soniox._transcribe`, `openai_rt.translate` | `App.on_event`, `captions`, `transcript`, `text.Display`, `echoguard.EchoGate`, `session.SelfEchoFilter`, `Session._run` (echo guard), `soniox.speak` (flush) | app, cli |
| `fin` | engine → session | str "": the utterance was finalized on request (may stop mid-sentence) | `soniox._transcribe` | `App.on_event`, `captions`, `transcript`, `session.SelfEchoFilter` (boundary) | app |
| `mishear` | engine → session | dict {before, head, rest, langs, translation (None: Soniox's kept), soniox, error, speaker, start_ms, end_ms, ms}; `soniox.speak` adds `pcm` (bytes), the app drops it and may add `audio` (WAV file name) before logging | `soniox._Mishear.resolve` | `App.on_event` (`_mishear_save`), `transcript` | app |
| `echo` | engine → session | str: the original not read out because the mic heard the meeting | `soniox.speak` (speak, with the echo check) | `App.on_event` (one note) | app |
| `pitch` | engine → session | dict {speaker, hz (int or None), frames, gender ("m", "f" or None), voice (or None)} | `soniox.speak` (voices by gender) | `App.on_event` (pitch log, captions and transcript labels) | app |
| `voice_pick` | engine → session | dict {speaker (or None), gender, voice, hz (int or None), frames, from, by, text} | `soniox.speak` (voice per speaker by gender) | `App.on_event` (pitch log) | app |
| `target` | engine → session | tuple (src, dst): the languages moved to without a restart | `soniox.speak` (`_Relay` switch); `Session._run` (push-to-talk, a switch between presses) | `App.on_event`, `Session._run` (`shown`), `session.SelfEchoFilter` (boundary) | app |
| `replayed` | engine → session | dict {token, text, lang} or {token, error}; token = (count, transcript entry id, language) | `soniox._replay`, `soniox.speak` (worker stopped first), `Session._replay`, `Session._replay_alone` | `App.on_event` (`_replay_done`) | app |
| `tts_start` | engine → session | str: the sentence about to be read; (track, str) on an overlap track | `soniox._TTS.say`, `soniox._on_track` | `Session._run` (`deliver`, becomes `speaking`), `Session._replay_emit`, `main.Sink.emit` | no |
| `tts_end` | engine → session | str ""; (track, "") on an overlap track | `soniox._TTS.say`, `soniox._on_track` | `Session._run`, `Session._replay_emit`, `main.Sink.emit` | no |
| `audio` | engine → session | bytes: PCM16 mono 24 kHz; (track, bytes) on an overlap track; never sent to the interface | `soniox._TTS._say`, `soniox._on_track`, `openai_rt.translate` | `Session._run` (to the player), `Session._replay_emit`, `main.Sink.emit` (writes `audio_start`) | no |
| `error` | engine → session; session → app | str | `soniox._TTS._say`, `soniox._Tracks._run`, `soniox.speak`, `openai_rt.translate`, `Session._run` | `App.on_event`, `text.Display` | app, cli |
| `speaking` | session → app | str: the sentence the voice starts reading (from `tts_start`) | `Session._run` (`deliver`), `Session._replay_emit` | none in the app (raw log; `tools/measure_overlap.py`) | app |
| `played` | session → app | dict {track, tempo, text, delay}: a sentence went out of the player | `Session._run` (`on_played`) | none in the app (raw log; `tools/measure_overlap.py`) | app |
| `span` | session → app | tuple (start, end): when the speak direction's final words were said (monotonic s) | `Session._run` (`on_tokens`, speak) | `App.on_event` (`EchoGate`), `transcript`, `echoguard.EchoGate` | app |
| `level` | session → app | float 0..1: input level, about every 0.1 s | `Session._run` (`metered`) | `App.on_event` (level meter, silence warning) | no |
| `connect` | session → app | str "": a push-to-talk press opens a connection | `Session._run` (push-to-talk) | none (raw log only) | app |
| `finalize` | session → app | str "": a finalize request sent at a pause | `Session._run` (`mark_finalize`) | none (raw log only) | app |
| `started` | session → app | str: "src→dst", or "giọng thật" (own voice) | `Session._run` | `App.on_event` | app |
| `stopped` | session → app | str "" | `Session._run` | `App.on_event` | app |
| `warning` | session → app | str | `Session._run`, `session.follow_default` | `App.on_event` | app |
| `config` | log only | dict {src, dst, translate, capture, device (or None), finalize_pause, ptt, terms (or None), translation_terms (list of {source, target}, or None)} | `App._open_raw` (the raw log's first line) | none | app |
| `audio_start` | log only | str "": the voice (re)starts after 0.5 s without audio | `main.Sink.emit` | none | cli |

## Commands

What the interface asks of the core. They mirror the Python entry points and are not logged.

| Command | Python | Payload |
|---|---|---|
| `start` | `Session.start(name, plan)` | the direction; the plan comes from the settings |
| `stop` | `Session.stop(name)` | the direction |
| `pause` | `App.toggle_pause` (stops the directions, the transcript goes on) | the direction |
| `resume` | `App.toggle_pause` (starts them again) | the direction |
| `set_live` | a `soniox.Live` field changed while running: `voice`, `tts_speed`, `speak_same`, `voice_per_speaker`, `voice_by_gender`, `overlap` | the direction and the setting |
| `set_catch_up` | `Session.set_catch_up(value)` (every player) | the speed |
| `set_voice_gain` | `Session.set_voice_gain(name, value)` | the direction and the gain |
| `replay` | `Session.replay(name, text, lang, token)`; answered by `replayed` | the direction, text, language and token |
| `set_target` | `Live.langs = (src, dst)`; answered by `target` | the direction, source and target language |

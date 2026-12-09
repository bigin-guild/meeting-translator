# Python tests and where they go in the Rust port

Every test of the Python version, at tag `python-baseline-2026-12-03`, with the class it gets in the Rust port, its target crate, its parity tier and the change that carries it over. Spec: `meeting-translator-spec@5e57783:architecture/parity.md` ("Dữ liệu kiểm") and `meeting-translator-spec@5e57783:handoff/loi-rust.md` (the changes C01–C40). `python tests/golden_test.py` checks that this table names every top-level `test_*` function of `tests/app_test.py` and `tests/pace_test.py` and every case of `tests/mock_test.py`, and nothing else.

**Class.** `rust`: becomes a Rust test (logic). `ui`: becomes a test of the new interface (window). `drop-tk`: dropped, it checks only a Tkinter detail. `drop-tool`: dropped, it checks the Python version's own tooling, whose Rust counterpart already exists (`cargo test`, `cargo clippy -D warnings`); this fourth class was added by the product lead's decision in C01.

**Parity tier** (`architecture/parity.md`): `1` golden outputs, `2` event replay, `3` protocol against the fake servers, `4` audio samples within a tolerance; `test` a behaviour test with fakes (platform, clock, devices) outside the four tiers; `manual` a recorded hand check; `screenshot` an interface check by image. Hardware tests skip when the hardware is missing, in Rust as in Python.

**Change.** The handoff change that carries the test over; a test the handoff names in two changes lists both, the main one first. `UI` means the interface changes, which are outside the handoff. A change that ports only part of a test says which part.

## Points for the port

- `test_fillers` and `test_transcript_pairs_by_segment` use lines from a real meeting, and `test_fillers` has one more ("kiểu như", 2026-12-01). Rule 3 of the handoff ("Dữ liệu kiểm là hư cấu"): C02 and C08 rewrite these cases as fictional text with the same shape (the stammer, the comma cut, the joined segments) and do not copy them into a corpus.
- The handoff's `test_transcript*` (C08) does not cover `test_transcript_window`, `test_transcript_window_live` (interface: `UI`) or `test_transcript_settings` (C06, as the handoff says there).
- `test_echo_gate_and_transcript_audio_times` needs `captions` and `transcript`, which C20 does not require first; C20 ports the gate part and C08 the transcript part.
- `test_sentence_end` sits in `pace_test.py` but checks `mt/text.py`'s `SentenceBuffer.at_sentence_end`, which the text golden already covers; the handoff still gives it to C13, which only needs to confirm the case is in the text corpus.
- `test_gui_smoke` drives the whole Tk window for ~950 lines; its logic checks (hotkey conflicts, profiles, pause and stop, live language change, raw log switches) are already covered by the rows of C06, C29, C33, C35–C37. The UI change takes the rest.

## The table

| Test | Behaviour it checks | F-xx | Class | Target crate | Parity tier | Change |
|---|---|---|---|---|---|---|
| `tests/app_test.py › test_settings_roundtrip` | Missing file gives defaults; `_fill` migrates old fields (`dst`/`alt_dst` to `quick_langs`), cleans bad values; save and load round trip | F-50 | rust | mt-core | 1 | C06 |
| `tests/app_test.py › test_captions` | `Captions` pairs each original with its translation; a partial shows live after the final words | F-30, F-31 | rust | mt-core | 1 | C07 |
| `tests/app_test.py › test_overlay_place` | Overlay presets keep the box on screen; a box wider than the screen shrinks; `custom` keeps its geometry | F-34 | ui | ui (Tauri) | screenshot | UI |
| `tests/app_test.py › test_same_device` | A loopback device is matched to its output device by name | F-05 | rust | mt-platform | 1 | C24 |
| `tests/app_test.py › test_session` | A whole run against the fake Soniox servers: captions, voice and usage counted | F-01, F-02 | rust | mt-engine | test | C35 |
| `tests/app_test.py › test_push_to_talk` | Hold-to-translate sends only the audio while the key is held | F-11 | rust | mt-engine | test | C33 |
| `tests/app_test.py › test_transcript` | Minutes file with both directions, languages and pairs | F-43 | rust | mt-core | 1 | C08 |
| `tests/app_test.py › test_transcript_pairs_by_segment` | An original and its translation stay paired by segment when a translation is cut or segments join without a space | F-43 | rust | mt-core | 1 | C08 (real-meeting lines: rewrite) |
| `tests/app_test.py › test_echo_guard_reply_repeats_question` | A reply repeating the question after the meeting went quiet is yours, not an echo | F-16 | rust | mt-core | 1 | C20 |
| `tests/app_test.py › test_echo_guard_audio_times` | With audio times, a quick reply is yours and the same words during meeting speech are the echo | F-16 | rust | mt-core | 1 | C20 |
| `tests/app_test.py › test_echo_gate_and_transcript_audio_times` | Captions and transcript judge echo with the speak direction's `span` events | F-16, F-40 | rust | mt-core | 1 | C20, C08 |
| `tests/app_test.py › test_soniox_reports_audio_times` | Token `start_ms`/`end_ms` become times on the run's clock; the voice's echo check gets the span it judges | F-16 | rust | mt-engine | 2 | C10 |
| `tests/app_test.py › test_soniox_reports_times_per_utterance` | One message holding two utterances times each alone, right before its events | F-16 | rust | mt-engine | 2 | C10 |
| `tests/app_test.py › test_transcript_keeps_order_behind_held_entry` | Your entry held for the echo check keeps its place; a quick answer does not jump ahead | F-40, F-43 | rust | mt-core | 1 | C08 |
| `tests/app_test.py › test_echo_gate_captions` | Your caption is held, then shown or dropped as an echo; nothing held while listen hears nothing | F-16 | rust | mt-core | 1 | C20 |
| `tests/app_test.py › test_echo_gate_separate_endpoints_during_hold` | Two endpoints during one hold are judged as two utterances | F-16 | rust | mt-core | 1 | C20 |
| `tests/app_test.py › test_echo_gate_waits_hold_after_early_endpoint` | A short echo's verdict still waits the full `hold_s` | F-16 | rust | mt-core | 1 | C20 |
| `tests/app_test.py › test_echo_gate_after_endpoint_is_its_own_utterance` | What follows an endpoint during a hold is timed alone; `flush()` decides all that is held | F-16 | rust | mt-core | 1 | C20 |
| `tests/app_test.py › test_fillers` | `clean` drops stammers and fillers, keeps the words and answers; "kiểu như" as filler vs. as "such as" | F-44 | rust | mt-core | 1 | C02 (real-meeting lines: rewrite) |
| `tests/app_test.py › test_live_caption_fillers` | `live` drops fillers at once, keeps a stammer and a lone answer; `backchannel` marks an answer-only sentence | F-44 | rust | mt-core | 1 | C02, C07 |
| `tests/app_test.py › test_cut_off_repeats_read_once` | `Repeats.again`: a cut-off fragment said again within seconds is read once; whole sentences always | F-44 | rust | mt-core | 1 | C02, C16 |
| `tests/app_test.py › test_transcript_fillers` | Minutes drop fillers and stammers; an entry of only a filler is not written | F-43, F-44 | rust | mt-core | 1 | C08 |
| `tests/app_test.py › test_transcript_speakers_and_echo` | Minutes label speakers and leave out what the echo guard drops | F-16, F-43 | rust | mt-core | 1 | C08, C36 |
| `tests/app_test.py › test_transcript_listeners` | Listeners get every entry in file order, never what echo drops, notes as notes; no folder writes nothing | F-40, F-43 | rust | mt-core | 1 | C08 |
| `tests/app_test.py › test_transcript_window` | Transcript window: one entry per line, replay buttons per speak language only while speak runs, progress, opacity | F-40, F-41 | ui | ui (Tauri) | screenshot | UI |
| `tests/app_test.py › test_transcript_window_live` | The line in progress last, replaced as it grows; hover asks to translate ahead | F-40, F-41 | ui | ui (Tauri) | screenshot | UI |
| `tests/app_test.py › test_transcript_settings` | Transcript hotkey, opacity and geometry saved, loaded and clamped | F-50 | rust | mt-core | 1 | C06 |
| `tests/app_test.py › test_notes_window` | Notes window shows and saves what is typed, opacity and text size, close hides | F-42 | ui | ui (Tauri) | screenshot | UI |
| `tests/app_test.py › test_notes_line_buttons` | A note line can be read into the meeting by its per-language button, only while speak runs | F-41, F-42 | ui | ui (Tauri) | screenshot | UI |
| `tests/app_test.py › test_notes_settings` | Notes hotkey, opacity, font and geometry saved, loaded and clamped | F-50 | rust | mt-core | 1 | C06 |
| `tests/app_test.py › test_linetrans` | A line already in the wanted language is read as is; otherwise the AI gets the original | F-41 | rust | mt-engine | 1, 3 | C32 |
| `tests/app_test.py › test_transcript_pause_paragraphs` | A `pause` after a sentence end starts a new paragraph; with no pause, a long block is split | F-43 | rust | mt-core | 1 | C08 |
| `tests/app_test.py › test_speaker_names_by_gender` | Speakers are "Nam 2" / "Nữ 3" once pitch tells, "Người 2" before; a new connection numbers anew | F-23, F-32 | rust | mt-core | 1 | C14 (assignment), C07, C08 |
| `tests/app_test.py › test_transcript_live_line` | The block being said reaches the window as it grows, only when changed; written, it becomes an entry | F-40 | rust | mt-core | 1 | C08 |
| `tests/app_test.py › test_profiles` | A profile snapshot leaves out app-wide fields; applying it keeps them | F-51 | rust | mt-core | 1 | C06 |
| `tests/app_test.py › test_keystore` | Put and get a key in Credential Manager; empty clears it (skips off Windows) | F-52 | rust | mt-platform | test, manual | C26 |
| `tests/app_test.py › test_summary_request` | Summary against a fake Anthropic server: request shape and parsing | F-45 | rust | mt-engine | 3 | C31 (call), C32 |
| `tests/app_test.py › test_summary_other_providers` | OpenAI and Gemini summaries against fake servers: request, auth header, parsing, errors | F-45 | rust | mt-engine | 3 | C31 (call), C32 |
| `tests/app_test.py › test_toast_long_note_stays_readable` | A long toast note stays on screen long enough to read | F-54 | ui | ui (Tauri) | screenshot | UI |
| `tests/app_test.py › test_start_speak_flushes_held_gate_and_starts_plan` | Restarting speak while its echo gate holds words: they reach the captions and the session gets its plan | F-01, F-16 | rust | mt-engine | test | C33 |
| `tests/app_test.py › test_llm_deepseek_openrouter` | DeepSeek and OpenRouter: reasoning off for fast calls, asked again without it when refused, errors | F-45 | rust | mt-engine | 3 | C31 |
| `tests/app_test.py › test_process_capture_init_failure_releases_interfaces` | A failed per-app capture start releases its COM interfaces | F-03 | rust | mt-platform | test | C25 |
| `tests/app_test.py › test_process_capture` | Real per-process loopback hears a child's tone; excluding ourselves too (skips without VB-Cable) | F-03 | rust | mt-platform | test, manual | C25 |
| `tests/app_test.py › test_process_capture_keeps_up` | The per-app capture reader drains often enough that the whole stream arrives | F-03 | rust | mt-platform | test | C25 |
| `tests/app_test.py › test_cancel_once` | Stop then Start quickly cancels a run once; devices are not left open | F-01 | rust | mt-engine | test | C33 |
| `tests/app_test.py › test_on_demand` | Push-to-translate connects per press with the audio from just before it and a short tail | F-11 | rust | mt-engine | test | C33 |
| `tests/app_test.py › test_caption_speakers` | Each caption line knows its speaker; a label shows at a speaker change once two have spoken, not when off | F-32 | rust | mt-core | 1 | C07 (model; the drawing goes to UI) |
| `tests/app_test.py › test_soniox_same_partial` | `same_partial`: the unstable tail of speech already in the target language, only when it changes | F-02, F-31 | rust | mt-engine | 2 | C10 |
| `tests/app_test.py › test_soniox_pause` | A gap of `PAUSE_BREAK_MS` between final original words gives `pause`; translation tokens never count | F-43 | rust | mt-engine | 2 | C10 |
| `tests/app_test.py › test_overlay_same_language_tail` | The overlay draws a same-language tail faint after the final words and clears it at the endpoint | F-31 | ui | ui (Tauri) | screenshot | UI |
| `tests/app_test.py › test_caption_paragraphs` | `Paragraphs`: one paragraph per turn, a new one at speaker change, endpoint or pause after a sentence end | F-30 | rust | mt-core | 1 | C07 |
| `tests/app_test.py › test_caption_paragraphs_late_translation` | A late translation joins the previous speaker's paragraph, not the next one's | F-30, F-32 | rust | mt-core | 1 | C07 |
| `tests/app_test.py › test_overlay_paragraph_layout` | The paragraph layout draws labels, the original smaller, the newest bright, unstable words faint | F-30 | ui | ui (Tauri) | screenshot | UI |
| `tests/app_test.py › test_overlay_switch_from_paragraph` | Switching layouts with the typewriter on shows the latest words at once | F-30 | ui | ui (Tauri) | screenshot | UI |
| `tests/app_test.py › test_overlay_long_talk_keeps_name` | A long talk repeats the speaker's label at the top row once it rolled away | F-32 | ui | ui (Tauri) | screenshot | UI |
| `tests/app_test.py › test_overlay_deferred_redraw` | Words only mark the captions; `tick()` draws once, the paragraph layout at most every `PARAGRAPH_REDRAW_S` | F-30 | ui | ui (Tauri) | test | UI |
| `tests/app_test.py › test_overlay_resize` | Dragging the corner changes only the size; dragging the box moves it | F-33 | ui | ui (Tauri) | manual | UI |
| `tests/app_test.py › test_auto_level` | `AutoLevel` brings a quiet mic up near the voice, barely touches a loud one, no pumping, no clipping | F-14 | rust | mt-dsp | 4 | C12 |
| `tests/app_test.py › test_voice_gate` | `VoiceGate` turns room sound down in pauses; your speech passes untouched | F-14 | rust | mt-dsp | 4 | C12 |
| `tests/app_test.py › test_portaudio_threads` | Opening devices from several threads at once neither crashes nor locks a device (skips without devices) | F-03 | rust | mt-platform | test | C24 |
| `tests/app_test.py › test_overlay_sentences` | The sentence layout: each sentence its own paragraph, only the newest bright | F-30 | ui | ui (Tauri) | screenshot | UI |
| `tests/app_test.py › test_own_voice_gate` | Hold-to-translate: your voice stays off until the translated voice finished; a stuck one gives it back | F-11 | rust | mt-dsp | test | C12 |
| `tests/app_test.py › test_passthrough` | Your voice reaches the meeting except while the key is held, with a fade | F-11, F-13 | rust | mt-platform | test, manual | C30 |
| `tests/app_test.py › test_voice_gain` | The player applies the voice volume to what it writes | F-27 | rust | mt-dsp | 4 | C13 |
| `tests/app_test.py › test_player_tracks_mix` | Two voices mixed: panned left and right, the older ducked, no clipping, echo reference gets what plays | F-24 | rust | mt-dsp | 4 | C13 |
| `tests/app_test.py › test_player_one_voice_unchanged` | Overlap off: each piece written as it comes, centred, sentence starts reported | F-24 | rust | mt-dsp | 4 | C13 |
| `tests/app_test.py › test_overlap_track_survives_errors` | A second voice's TTS failure loses only that sentence; `idle()` never waits on an ended slot | F-24 | rust | mt-engine | 3 | C18 |
| `tests/app_test.py › test_overlap_tracks_choice` | `_Tracks`: who reads on which voice (keeps, minimum sentences, least recent, a third waits) | F-24 | rust | mt-engine | 1 | C18 |
| `tests/app_test.py › test_speak_overlap_voices` | Overlap end to end: a speaker's next sentence on its own TTS connection while the other is read | F-24 | rust | mt-engine | 2, 3 | C18 |
| `tests/app_test.py › test_speak_overlap_switch_and_stop` | Overlap on: a language key still reads old words first; stopping mid-synthesis ends cleanly | F-15, F-24 | rust | mt-engine | 3 | C18 |
| `tests/app_test.py › test_capture_compensation` | `amplified` applies the input gain to the captured audio | F-14 | rust | mt-dsp | test | C12 |
| `tests/app_test.py › test_original_volume_logic` | Turning the meeting down and back against a fake mixer: per-program memory, no compounding, crash recovery | F-26 | rust | mt-platform | test | C27 |
| `tests/app_test.py › test_original_volume` | Real Volume Mixer on a child process: down, quieter capture, restore, recover after a crash (skips without hardware) | F-26 | rust | mt-platform | test, manual | C27 |
| `tests/app_test.py › test_same_language` | Speech already in the target language is shown as is, spoken again only with `speak_same` | F-02 | rust | mt-engine | 2 | C10 |
| `tests/app_test.py › test_mishear` | A sentence misheard as the target language is translated again by the AI and replaces the held translation | F-46 | rust | mt-engine | 2, 3 | C10, C32 |
| `tests/app_test.py › test_mishear_prompt` | The mishear prompt names the languages, keeps the parts apart; the fastest provider with a key is chosen | F-46 | rust | mt-engine | 1 | C32 |
| `tests/app_test.py › test_t0_asked_at_first_sample` | A `t0` function is asked when the first sample is sent; word times count from it | F-15 | rust | mt-engine | 2 | C10 |
| `tests/app_test.py › test_mishear_saved_only_when_asked` | A retranslated sentence is written to disk only with recording or raw log on | F-46, F-57 | rust | mt-engine | test | C32 |
| `tests/app_test.py › test_echo_not_spoken` | What listen just recognized is not read into the meeting again; diarization asked for | F-16 | rust | mt-engine | 2, 3 | C36 |
| `tests/app_test.py › test_speak_switch_language` | A language key while speaking: a new connection takes the audio, older words still read in the old language first | F-15 | rust | mt-engine | 3 | C17 |
| `tests/app_test.py › test_speak_replay_line` | A transcript line read again in its own language after the sentence being read; the pending sentence after it | F-41 | rust | mt-engine | 3 | C17, C37 (session level) |
| `tests/app_test.py › test_replay_leaves_connection_language` | A line read again in another language leaves the shared connection's language as it was | F-41 | rust | mt-engine | 3 | C17 |
| `tests/app_test.py › test_self_echo_keeps_the_meeting` | While our voice plays, only our own words or a scrap heard in the target language are dropped | F-57 | rust | mt-engine | test | C34 |
| `tests/app_test.py › test_self_echo_filter_judges_phrases` | Final words are held while our voice plays and the whole phrase is judged at the next boundary | F-57 | rust | mt-engine | test | C34 |
| `tests/app_test.py › test_session_replay_needs_speak_running` | A replay asked while speak is not running is refused at once with the reason | F-41 | rust | mt-engine | test | C37 |
| `tests/app_test.py › test_session_replay_warm_connection` | Between presses, replays go over the kept connection, each in its language; `played` names the sentence | F-41 | rust | mt-engine | test | C37 |
| `tests/app_test.py › test_listen_switch_language` | Changing listen languages without restart: speakers numbered anew, times moved to where the audio sits | F-01 | rust | mt-engine | 3 | C17 |
| `tests/app_test.py › test_voice_per_speaker` | Each meeting speaker gets a voice of their own; a late translation keeps its speaker's voice; off gives one voice | F-22 | rust | mt-core, mt-engine | 1, 2 | C14, C16 |
| `tests/app_test.py › test_pitch_gender` | A man's and a woman's voice are told apart; silence not measured; the tape returns audio by Soniox times | F-23 | rust | mt-dsp | 4 | C21 |
| `tests/app_test.py › test_voice_by_gender_flow` | `speak()` measures each speaker's pitch and reads them in a voice of their kind; measurements logged | F-23 | rust | mt-engine | 2 | C16, C21 |
| `tests/app_test.py › test_voice_by_sentence_pitch` | Two people filed under one speaker: each sentence still read in a voice of its original's kind | F-23 | rust | mt-engine | 2, 4 | C21 |
| `tests/app_test.py › test_voice_skips_fillers` | The voice does not read "um", a stammer or a lone "Ừ."; raw events keep them | F-44 | rust | mt-engine | 2 | C16 |
| `tests/app_test.py › test_echo_guard` | `EchoGuard`: speech heard through the speakers is an echo even when recognized a little differently | F-16 | rust | mt-core | 1 | C20 |
| `tests/app_test.py › test_language_hints` | `language_hints` for `auto` and fixed source languages | F-02 | rust | mt-engine | 1 | C10 |
| `tests/app_test.py › test_metered` | `metered` reports the level of the audio passing through: silence 0, loud near 1 | F-08 | rust | mt-engine | test | C33 |
| `tests/app_test.py › test_hidden_stream_fallback` | Teams audio invisible to per-app capture: switch to the speaker loopback; real sound or a quiet app stays | F-04 | rust | mt-engine | test | C24, C33 (C24: the device it falls back to, the default speakers' loopback; C33: `with_fallback` and the rest) |
| `tests/app_test.py › test_cable_relay` | "Qua cáp ảo": the original from the cable to the speakers, stereo, ramped, cable ends paired by name | F-07 | rust | mt-platform | test, manual | C30 (the relay; cable ends paired by name: C24; `session.cable_watch`, the silent-cable notice: the session changes, C33–C35) |
| `tests/app_test.py › test_app_router` | Playing programs and meeting apps sent into the cable, backup before the change, restore, crash recovery | F-06 | rust | mt-platform | test | C28 |
| `tests/app_test.py › test_relay_follows_default` | The relay follows a new Windows default device, never the cable; an unknown device said once | F-07 | rust | mt-platform | test | C30 |
| `tests/app_test.py › test_mixer_levels_on_the_way` | Our own mixer level put back to 100% on the cable; a meeting app turned down is said, not changed | F-06, F-26 | rust | mt-platform | test | C27 |
| `tests/app_test.py › test_mic_router` | Only meeting apps get the cable as their input; moved when the cable changes; restore and recovery | F-12 | rust | mt-platform | test | C28 |
| `tests/app_test.py › test_mixer_peaks` | `volume.peaks()` sees an app playing (real Windows mixer; skips without it) | F-26 | rust | mt-platform | test, manual | C27 |
| `tests/app_test.py › test_echo_cancel` | Our voice in the speaker loopback (delayed, resampled, quieter) is subtracted; the meeting stays | F-05 | rust | mt-dsp | 4 | C22 |
| `tests/app_test.py › test_timed_tests_ignore_the_machine` | Added after the tag: the Python tests of timed behaviour keep their verdict when the machine's clock and sleeps stall | — | drop-tool | — | — | — |
| `tests/app_test.py › test_m1_latency_compares_two_runs` | Added after the tag: `tools/m1_latency.py` finds a WAV's sentences and compares two speak logs' latency per sentence, median, p90 and difference | — | drop-tool | — | — | — |
| `tests/app_test.py › test_m1_latency_refuses_unusable_logs` | Added after the tag: `tools/m1_latency.py` ends with a clear message and exit 2 on an empty, voiceless, broken or missing log and a silent WAV | — | drop-tool | — | — | — |
| `tests/app_test.py › test_finalize_on_pause` | A short pause after speech sends one finalize; silence before speech or a long pause sends nothing | F-20 | rust | mt-engine | test | C33 |
| `tests/app_test.py › test_typer` | The overlay's word-by-word reveal never changes or removes words on screen; `Captions` moves a finished sentence into the history and leaves drafts out of `lines(partials=False)` | F-30, F-31 | ui | ui (Tauri) | test | UI, C07 (the `Captions` assertions: history, drafts, `hearing`, `total`) |
| `tests/app_test.py › test_no_translation` | `translate=False` sends no translation request; recognized speech becomes the caption | F-02 | rust | mt-engine | 2, 3 | C10 |
| `tests/app_test.py › test_recorded_wav` | The recording holds exactly the audio sent to Soniox; finalize marks are not audio | F-57 | rust | mt-engine | test | C34 |
| `tests/app_test.py › test_voice_recording` | The translated voice is saved as played, on the run's clock, until the direction stops | F-57 | rust | mt-engine | test | C34 |
| `tests/app_test.py › test_diagnostics_switches` | Finalize requests are reported for the raw log; translation terms reach Soniox's context | F-57, F-58 | rust | mt-engine | test | C37 |
| `tests/app_test.py › test_gui_smoke` | The whole Tk app window: controls, overlays, hotkeys, profiles, compact bar, pause and stop, settings pages | F-33, F-34, F-51, F-53, F-54 | ui | ui (Tauri) | screenshot, manual | UI (logic parts: see "Points for the port") |
| `tests/app_test.py › test_hotkey_specs` | Translate hotkeys: a combination or a single key nobody types with; invalid ones refused | F-53 | rust | mt-core, mt-platform | 1, test, manual | C29 (C29a: parsing, `mt_core::hotkeys` golden; C29b: the register-again loop and the Windows `Hotkeys`, `mt-platform`) |
| `tests/app_test.py › test_usage_counts_tokens_per_feature` | Every AI call counted with feature, tokens, retries and failures; the report groups them | F-56 | rust | mt-core | 1 | C09 |
| `tests/app_test.py › test_usage_window` | The usage window groups calls, lists the latest, follows period and grouping, clears only on confirm | F-56 | ui | ui (Tauri) | screenshot | UI |
| `tests/app_test.py › test_raw_log_write_failure_closes_handle` | A raw log write that fails closes the file | F-57 | rust | mt-engine | test | C34 |
| `tests/app_test.py › test_mic_routing_kept_while_paused` | A pause keeps the meeting apps' mic on the cable; only a full stop puts the real mic back | F-12 | rust | mt-platform | test | C28, C36 |
| `tests/app_test.py › test_pricing` | Estimated cost per provider's billing (cache, long prompts, off-peak, Soniox audio time); `prices.json` overrides | F-56 | rust | mt-core | 1 | C09 |
| `tests/app_test.py › test_toast_done` | A "done" toast hides the busy note; errors are still shown | F-54 | ui | ui (Tauri) | screenshot | UI |
| `tests/app_test.py › test_hide_ttk_monitor` | ttk's hidden theme window is hidden again if something shows it | — | drop-tk | — | — | — |
| `tests/app_test.py › test_ttk_monitor_tamed` | ttk's helper window stays invisible: off screen, transparent, not on the taskbar | — | drop-tk | — | — | — |
| `tests/app_test.py › test_approute_lint_clean` | `mt/approute.py` has no pyflakes warnings | — | drop-tool | — | — | — |
| `tests/app_test.py › test_runner_names_failures` | The Python runner keeps going after a failure and ends with a pytest-style summary | — | drop-tool | — | — | — |
| `tests/app_test.py › test_overlay_settings_written_by_rust_load` | `mt.settings.load` reads the settings file the desktop app wrote after a caption box was dragged (fixture `apps/desktop/fixtures/overlay-settings-after.json`): the place under the Python keys, unknown keys kept | F-34 | ui | mt-desktop | 1 | UI |
| `tests/app_test.py › test_settings_window_file_written_by_rust_loads` | `mt.settings.load` reads the settings file the desktop app's settings window wrote (fixture `apps/desktop/fixtures/settings-window-after.json`): the changed values, a used profile, app-wide hotkeys kept, unknown keys kept at every level | F-50, F-51 | ui | mt-desktop | 1 | UI |
| `tests/pace_test.py › test_decide` | `pace.decide`: speed for keeping up, catching up, and dropping a sentence | F-25 | rust | mt-core | 1 | C04 |
| `tests/pace_test.py › test_stretch` | `pace.stretch` keeps the dominant frequency and changes the length by the speed | F-25 | rust | mt-dsp | 4 | C05 |
| `tests/pace_test.py › test_player_streaming_sentence_not_slowed` | A sentence still streaming in is not slowed down | F-25 | rust | mt-dsp | 4 | C13 |
| `tests/pace_test.py › test_sentence_end` | `SentenceBuffer.at_sentence_end`: true after ".", still true while "1." may become "1.2", false once a new word starts | F-20 | rust | mt-core | 1 | C13 (as the handoff says; `at_sentence_end` itself is already ported with `mt_core::text`, PR #6) |
| `tests/pace_test.py › test_player` | The player plays a backlog of sentences, speeding up to catch up and dropping when too far behind | F-25 | rust | mt-dsp | 4 | C13 |
| `tests/mock_test.py › test_cli_engines › soniox listen` | CLI `listen` with Soniox from a WAV: config sent, audio bytes, captions printed, JSONL log kinds | F-02, F-58 | rust | apps/cli | 3 | C19 (C11 reuses its fake server) |
| `tests/mock_test.py › test_cli_engines › soniox speak` | CLI `speak` with Soniox: terms, language hints, endpoint delay, TTS speed and texts, WAV length | F-20, F-58 | rust | apps/cli | 3 | C19 (C15, C16 reuse its fake servers) |
| `tests/mock_test.py › test_cli_engines › openai speak` | CLI `speak` with OpenAI realtime: session update, noise reduction, audio bytes, WAV, log | F-59 | rust | mt-engine, apps/cli | 3 | C38, C39 |
| `tests/mock_test.py › test_cli_engines › openai listen` | CLI `listen` with OpenAI: no noise reduction on system audio, audio output discarded | F-59 | rust | mt-engine, apps/cli | 3 | C38, C39 |

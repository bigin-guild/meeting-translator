# Meeting Translator: product requirements

<!-- Written by /sdlc:setup from the code and docs (brownfield), approved by the user.
     Yours from then on: sdlc never overwrites it, and eject keeps it. About 1–2 pages; Define reads it as background
     (goals, non-goals, audience) when a change touches product scope. A line setup guessed ends "(inferred, confirm)":
     confirm or fix it, then drop the marker. -->

## Problem

People in online meetings (Teams, Zoom, browser meetings) often don't share a language. They need to follow what others say and to be understood when they speak, live, without a human interpreter or a plugin for each meeting platform.

## Users and audience

- Individual meeting participants on Windows who speak one language (e.g. Vietnamese) in meetings held in another (e.g. English). (inferred, confirm)
- **Listen** users follow others through captions and/or a translated voice.
- **Speak** users talk in their own language, and the meeting hears a translated voice through a virtual microphone.
- Consumer or prosumer desktop use with the user's own API keys; there is no backend and there are no accounts. (inferred, confirm)

## Goals and non-goals

**Goals**
- Follow a live meeting in your own language through captions and a translated voice.
- Speak in your own language and have the meeting hear a translation.
- Work with any meeting app through OS-level audio capture, with no plugin.
- Keep a record of the meeting: live transcript, notes, and Markdown minutes with an AI summary.

**Non-goals**
- Virtual audio cables are not bundled; users install VB-Audio themselves (redistribution needs a VB-Audio licence).
- The desktop app uses the Soniox engine only; OpenAI realtime stays a command-line comparison.
- No other non-goals are stated yet (product lead to add).

## Core capabilities

1. **Listen:** per-process, all-system or virtual-cable capture → Soniox STT and translation → captions and a translated voice.
2. **Speak:** microphone → translation → TTS into VB-Cable, with modes real voice, hold-to-translate or always translate.
3. Floating, click-through captions in three layouts, with speaker labels.
4. **Voices:** Soniox or cloned voices, one voice per speaker, picked by pitch, overlapping voices (off by default), and catch-up speed.
5. Live transcript and Notes windows; AI translation of any line, read into the meeting.
6. Minutes per meeting in `Documents\MeetingTranslator`, with fillers removed and an AI summary.
7. Echo guard, and an AI fix for sentences Soniox heard in the wrong language.
8. Profiles, compact bar, tray icon, global hotkeys, and automatic app-audio routing with crash-safe restore.

## Constraints

- Windows 10 build 20348+ or Windows 11; Python 3.12 when run from source.
- Needs a Soniox API key, and VB-Cable for the Speak direction.
- API keys live in Windows Credential Manager, never in files.
- Meeting audio and text go to third-party services (Soniox, optional LLM providers); users check their NDA.
- Per-user installer, no admin rights, not code-signed.
- Latency: captions about 2 s, translated voice about 4–5 s behind the speaker.
- No automatic reconnect; a Soniox stream lasts at most 300 minutes.
- The core is being rewritten in Rust under a Tauri UI; until a part passes parity against tag `python-baseline-2026-12-03`, the Python app is the one that ships and its behaviour must not change for the rewrite.

## Success measures

- Captions lag about 2 s on average (2.8 s at most) behind the speaker. (inferred, confirm)
- The translated voice lags about 4–5 s. (inferred, confirm)
- The app's own voice is never translated again, and the echo guard keeps leaked meeting speech out of the Speak direction.
- Soniox costs about $0.03 per 10 minutes of STT and translation. (inferred, confirm)

## Voice and brand

- A practical utility; UI strings in English and Vietnamese, short and direct. (inferred, confirm)

## Commercial direction (draft, not decided)

The product lead's direction for a commercial version, written 2026-12-10. Nothing here is decided yet; no change builds on it until the open questions below are answered and the measurements exist.

| Plan | What the user gets | Likely stack | What has to hold |
|---|---|---|---|
| **Free** | What Fathom's free plan gives: record, transcript, AI summary, search past meetings | Transcription after the meeting (batch) or on the user's machine (local model); a cheap LLM for the summary | Cost per meeting hour close to zero, since free users meet without limit |
| **Paid** | Live translation: captions and a translated voice (what the app does today) | Soniox, one stream for STT and translation | Price covers the Soniox cost per hour |
| **Extra package** | Auto-dubbing with a cloned voice | Soniox for STT and translation; ElevenLabs (or similar) for voice cloning and TTS | Consent of the person whose voice is cloned; start with the user's own voice only |

- One provider does not fit every plan: `mt-engine` would need a provider layer (STT, translation, TTS) so that each plan plugs in its own set.
- Measure before building: cost per meeting hour and Vietnamese accuracy and latency of each option (local model, batch STT, Soniox, Gemini Live, ElevenLabs) on the same recorded meetings.
- Running locally can be a selling point for the free plan: the audio never leaves the machine.

## Open questions

- Commercial direction: does the free plan need live captions, or is a transcript after the meeting enough?
- Commercial direction: paid plans need accounts and billing, against today's "no backend, no accounts". Is a backend in scope, and when?
- Commercial direction: free-tier APIs (e.g. Gemini) may let the provider use the audio; is that acceptable for meeting audio, or must the free plan run locally?
- Commercial direction: whose voices may be cloned (only the user's own, or others' with recorded consent)?
- Which non-goals has the product lead decided?
- Is automatic reconnect (after a network drop or past 300 minutes) planned?
- Should the installer be code-signed?

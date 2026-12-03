---
type: reference
title: UI v2 research (Mobbin and Shadcn Studio Pro)
description: Reference screens per key screen and the Shadcn Studio Pro theme and blocks chosen as the starting point for UI v2.
tags: [design, ui, research]
updated: 2026-12-03
---

# UI v2 research

References for the UI v2 design change (`docs/sdlc/changes/2026-12-03-l-ui-v2-design.md`). All screens below are saved in
the private Mobbin collection "meeting-translator UI v2"
(https://mobbin.com/collections/c47073c7-0213-4473-88bc-bbf2a2429055/web/screens). What each reference contributes is
the pattern, never its branding or copy.

## Screen: first-run

API key and cable check before the first meeting.

- OpenAI Platform, first API key (https://mobbin.com/screens/3be9f24f-9cd4-4150-935a-7ece11551473): one centred card, a
  single primary action, "do this later" as a quiet link.
- Loops, connect API (https://mobbin.com/screens/19ed3ec0-72c1-436b-ba3d-3a9c621253ae): numbered steps inside one card;
  fits "1. Soniox key, 2. audio cables".
- Braintrust, enter API key (https://mobbin.com/screens/5528ccac-6193-49d8-926a-ae7f5ae2d32d): masked key field with a
  one-line note on where the key is stored.

Take: a centred card of 2 steps (key, cables) with a status badge per step; the key field masked with a reveal button;
"Kiểm tra" validates inline (invalid → destructive text under the field, not a dialog).

## Screen: main

Listen and Speak controls, the window open during a meeting.

- Lightfield, meeting record (https://mobbin.com/screens/41a4a338-1606-4667-859e-94782b4eb885): a recording strip
  (red dot, elapsed time, stop) above the content; empty state with one sentence.
- Manus, meeting minutes (https://mobbin.com/screens/0a45f7cc-5b5d-4b92-9cfc-a59e3c41d948): one live card with a level
  meter, timer and a single strong "Finish" button.
- Fireflies, live assist (https://mobbin.com/screens/a238e95c-72b6-47d9-8602-74caa1c36d07): a REC badge in the header,
  paused state as an inline banner with one action.

Take: two cards side by side, Nghe (Listen) and Nói (Speak), each with source and target language selects, a level meter
and one start/stop button; errors (no audio, key rejected) as an inline alert inside the card that failed.

## Screen: settings

Devices, Voices, Captions, AI, Hotkeys, Profiles.

- Discord, Voice & Video (https://mobbin.com/screens/dbb26083-0d44-4d90-9498-c07ee9df7a21): input/output device selects
  side by side, volume sliders, a mic test meter.
- Riverside, recording settings (https://mobbin.com/screens/14238232-3ecf-4c60-9196-e9231c229b43): grouped cards with
  a title, a one-line description and the control on the right; segmented choices.
- Slack, Audio & video preferences (https://mobbin.com/screens/5d5e51d0-7032-4faa-b8df-c6cd650aa73c): left nav of
  sections, checkboxes with helper text, a "Test speaker" button next to the select.

Take: a left list of the six sections (not top tabs: six labels don't fit 960 px), each section a stack of cards; every
row is label + description + control; device rows carry a test button and a level meter.

## Screen: captions-overlay

The translucent caption panel over the meeting video.

- Microsoft Teams, live captions (https://mobbin.com/screens/b5cec4e4-64ec-4a09-937f-70a6948df66f): speaker avatar and
  name above each line; caption styles (font colour, background, size, position) as plain selects.
- Google Meet, captions (https://mobbin.com/screens/af91ba99-198b-4b67-9ec6-16d14daa1b1e): large white text on the dark
  stage, one speaker label, at most two lines.
- Zoom, captions menu (https://mobbin.com/screens/3cbd83c1-13cb-4187-ac24-16765bff1f96): caption on/off and language
  in a small dark popover, not a settings window.

Take: dark translucent panel, newest line in `--caption-fg`, partial text in `--caption-partial`, older lines dimmer,
the source line small under the translation, speaker name in its speaker colour; position-edit mode shows a dashed edge
and a drag handle.

## Screen: live-transcript

The running transcript window with replay.

- Grain, transcript (https://mobbin.com/screens/7cb848ca-7570-47e3-ae14-675a636ce386): speaker avatar + name, the
  paragraph below, a search field on top.
- Mistral AI, speech to text (https://mobbin.com/screens/e437de43-5a95-43bd-8f7d-7e391f3e1c39): timestamp and a play
  button per line, coloured speaker initials; the replayed line highlighted.
- Fireflies, transcript panel (https://mobbin.com/screens/5e066b3a-b3b4-45cd-8bf0-47d65c2c2ca0): compact rows with a
  linked timestamp, "find" field.

Take: rows of time · speaker (colour dot) · translation with the source line muted below; a play icon per row that turns
into the replaying state (highlighted row, pulsing icon); search at the top; empty state centred.

## Screen: notes

Meeting notes, AI summary and action items.

- Otter AI, summary (https://mobbin.com/screens/60ed183e-4f63-4be1-a632-b35e1f69bd35): Overview, Action items as
  checkboxes, Outline; Summary and Transcript tabs.
- Fireflies, notes (https://mobbin.com/screens/b594ea9d-2160-4e9c-bbf9-217ee141fea0): bulleted summary with timestamps
  linking back to the transcript.
- Evernote, meeting notes (https://mobbin.com/screens/70824f33-5191-4aa3-be41-4fc029b77c88): plain editor with headings,
  an AI action as a small popover.

Take: a single-column editor with headings (Tóm tắt, Việc cần làm, Ghi chú), action items as checkboxes, and a toolbar
button "Tóm tắt bằng AI".

## Screen: compact-bar

The small always-on-top bar used instead of the main window.

- Fabric, recording bar (https://mobbin.com/screens/7865a0a4-8161-46b0-b5bf-f772cb6d2024): a dark pill with device
  label, level meter, red dot, timer and a white "Stop" button.
- Canva, recording controls (https://mobbin.com/screens/ec3936a0-a9e9-4d41-9837-257decc1cae2): a dark floating capsule
  with pause, timer and one primary action.
- ElevenLabs, recording strip (https://mobbin.com/screens/fb156afc-2936-42d0-8fb5-cfc38ee7905d): timer, restart and stop
  as one row of text buttons.

Take: a dark pill: Nghe and Nói toggles with their language pair, a level meter, the timer, and icon buttons for
transcript, captions and expand.

## Shadcn Studio Pro

Theme: radix-nova (style in `ui/components.json`, neutral base, Geist) as the starting point, re-coloured in
`ui/src/styles/globals.css` with a violet primary, made borderless, given the overlay tokens and moved to HugeIcons
Pro icons; the approved set is described in `knowledge/design/tokens/TOKENS-NOTES.md`. No Studio public theme is installed: `install-theme` belongs to Studio's refine workflow and would
overwrite the token file this change owns.

Blocks: Application Shell and dashboard-sidebar (main window and settings frame), Account Settings and Form Layout
(settings rows: label, description, control), multi step form (first run), Empty State (transcript and notes empty
states), widgets-component (level meter and status tiles). Used as layout references composed from the installed
primitives, not installed as code, so the screens depend only on `ui/src/components/ui`. Not available for radix-nova:
Bento Cards (base styles only), not needed.

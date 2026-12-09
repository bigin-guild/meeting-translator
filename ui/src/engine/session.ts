// The main window's view of a session, folded from engine events. Pure, so node --test can load it.

import type { SpeakerId } from '../mock/index.ts'
import type { Dir, EngineEvent } from './events.ts'

interface DirState {
  running: boolean
  /** When `started` arrived (ms). */
  startedAt: number | null
}

export interface SessionState {
  listen: DirState
  speak: DirState
  /** Whose words the arriving translation is (`dst_speaker`, else the last `speaker`). */
  speaker: string | null
  lastLine: { speaker: string | null; text: string } | null
}

export const initialSession: SessionState = {
  listen: { running: false, startedAt: null },
  speak: { running: false, startedAt: null },
  speaker: null,
  lastLine: null,
}

/** What the main window shows; the design route builds it from ui/src/mock, the app from the engine. */
export interface MainView {
  running: boolean
  /** The key was refused and the session stopped. */
  keyRejected: boolean
  noAudio: boolean
  speakOn: boolean
  /** hh:mm:ss since the session started. */
  elapsed: string
  lastLine: { speaker: SpeakerId; name: string; text: string } | null
  /** An error a command answered with, shown above the cards. */
  note?: string | null
  paused?: boolean
  /** The Listen card's silence hint; the Speak card's mic without signal. */
  noAudioText?: string | null
  speakNoAudio?: string | null
  /** An engine error other than the key: a lost connection, for one. */
  problem?: { title: string; text: string; detail: string } | null
  /** A note of the session (a warning, apps moved into the cable). */
  info?: { text: string; error: boolean } | null
}

export interface Option {
  value: string
  label: string
}

/** The Listen and Speak cards' choices, and the lists they pick from. */
export interface MainControls {
  listen: { enabled: boolean; source: string; from: string; to: string; captions: boolean; voice: boolean; meterLabel: string; pair: string }
  speak: { enabled: boolean; mic: string; mode: string; to: string; meterLabel: string; cable: { ready: boolean; label: string }; pair: string }
  sources: Option[]
  mics: Option[]
  fromLangs: Option[]
  toLangs: Option[]
  speakTargets: Option[]
  profile: string | null
  idleHint: string
}

const setDir = (s: SessionState, dir: Dir, d: DirState): SessionState => ({ ...s, [dir]: d })

export function reduce(s: SessionState, e: EngineEvent, now: number): SessionState {
  switch (e.kind) {
    case 'started':
      return setDir(s, e.dir, { running: true, startedAt: now })
    case 'stopped':
      return setDir(s, e.dir, { running: false, startedAt: null })
    case 'speaker':
    case 'dst_speaker':
      return e.dir === 'listen' ? { ...s, speaker: e.text } : s
    case 'dst':
    case 'same':
      return e.dir === 'listen' && e.text.trim() ? { ...s, lastLine: { speaker: s.speaker, text: e.text.trim() } } : s
    default:
      return s
  }
}

function formatElapsed(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000))
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${pad(Math.floor(total / 3600))}:${pad(Math.floor(total / 60) % 60)}:${pad(total % 60)}`
}

/** Speaker labels are "1", "2", …; colours repeat after six. */
function speakerOf(label: string | null): { speaker: SpeakerId; name: string } {
  const n = Number.parseInt(label ?? '', 10)
  if (!Number.isInteger(n) || n < 1) return { speaker: 1, name: 'Người nói' }
  return { speaker: (((n - 1) % 6) + 1) as SpeakerId, name: `Người nói ${n}` }
}

export function mainView(s: SessionState, now: number): MainView {
  const starts = [s.listen, s.speak].filter((d) => d.running).map((d) => d.startedAt ?? now)
  const running = starts.length > 0
  return {
    running,
    keyRejected: false,
    noAudio: false,
    speakOn: s.speak.running,
    elapsed: formatElapsed(running ? now - Math.min(...starts) : 0),
    lastLine: s.lastLine ? { ...speakerOf(s.lastLine.speaker), text: s.lastLine.text } : null,
  }
}

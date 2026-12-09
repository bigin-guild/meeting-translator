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
  /** Replaces the idle hint in the footer. */
  note?: string | null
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

/** A replay stopped before its log ended: nothing runs any more. */
export function replayEnded(s: SessionState): SessionState {
  return { ...s, listen: initialSession.listen, speak: initialSession.speak }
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

/** What the idle footer says instead of the start hint: why the engine cannot start, or the error that stopped it. */
export function engineNote(mode: 'real' | 'replay' | null, error: string | null): string | null {
  if (error) return error
  if (mode === 'real') return 'Chế độ real chưa có lệnh phiên. Chạy app với --engine replay để phát lại log.'
  return null
}

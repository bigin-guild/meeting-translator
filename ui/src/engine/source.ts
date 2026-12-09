// The engine as a data source for the screens: Tauri events in, the engine's commands out.

import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { decodeEnvelope } from './events.ts'
import { engineNote, initialSession, mainView, reduce, replayEnded, type MainView, type SessionState } from './session.ts'

export interface EngineStatus {
  mode: 'real' | 'replay'
  replaying: boolean
  speed: number
}

/** True inside the desktop app's window (not the design routes in a browser). */
export const inTauri = () => '__TAURI_INTERNALS__' in window

export function useEngineMain(): {
  view: MainView
  status: EngineStatus | null
  start: () => void
  stop: () => void
} {
  const [session, setSession] = useState<SessionState>(initialSession)
  const [status, setStatus] = useState<EngineStatus | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [now, setNow] = useState(() => Date.now())

  useEffect(() => {
    const offs = [
      listen<unknown>('mt-event', (e) => {
        try {
          const ev = decodeEnvelope(e.payload)
          setSession((s) => reduce(s, ev, Date.now()))
        } catch (err) {
          console.error(err)
        }
      }),
      listen<EngineStatus>('mt-engine', (e) => {
        setStatus(e.payload)
        if (!e.payload.replaying) setSession(replayEnded)
      }),
    ]
    invoke<EngineStatus>('engine_status').then(setStatus, (e) => setError(`Không đọc được trạng thái engine: ${String(e)}`))
    const tick = window.setInterval(() => setNow(Date.now()), 1000)
    return () => {
      window.clearInterval(tick)
      for (const off of offs) off.then((f) => f(), console.error)
    }
  }, [])

  const command = (name: 'replay_start' | 'replay_stop') => {
    // cleared before the call: the replay's first events can arrive before its answer
    if (name === 'replay_start') setSession(initialSession)
    setError(null)
    invoke<EngineStatus>(name).then((s) => {
      setStatus(s)
      if (!s.replaying) setSession(replayEnded)
    }, (e) => setError(String(e)))
  }
  return {
    view: { ...mainView(session, now), note: engineNote(status?.mode ?? null, error) },
    status,
    start: () => command('replay_start'),
    stop: () => command('replay_stop'),
  }
}

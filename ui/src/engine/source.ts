// The engine as a data source for the main window: Tauri events in, the session's commands out.

import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { decodeEnvelope } from './events.ts'
import type { OverlayView } from './overlay.ts'
import { changeOf, liveControls, liveView, newer, type DeviceList, type DirName, type LiveStatus, type MainConfig } from './live.ts'
import { initialSession, mainView, reduce, type MainControls, type MainView, type SessionState } from './session.ts'

/** True inside the desktop app's window (not the design routes in a browser). */
export const inTauri = () => '__TAURI_INTERNALS__' in window

export interface EngineMain {
  view: MainView
  controls: MainControls | null
  start: () => void
  stop: () => void
  pause: () => void
  dismiss: () => void
  change: (dir: DirName, key: string, value: string | boolean) => void
}

export function useEngineMain(): EngineMain {
  const [session, setSession] = useState<SessionState>(initialSession)
  const [status, setStatus] = useState<{ at: number; s: LiveStatus } | null>(null)
  const [config, setConfig] = useState<MainConfig | null>(null)
  const [devices, setDevices] = useState<DeviceList | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [now, setNow] = useState(() => Date.now())

  const took = (s: LiveStatus) => setStatus((prev) => (newer(prev?.s ?? null, s) ? { at: Date.now(), s } : prev))
  const failed = (e: unknown) => setError(String(e))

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
      listen<LiveStatus>('mt-live', (e) => took(e.payload)),
    ]
    invoke<LiveStatus>('session_status').then(took, (e) => setError(`Không đọc được trạng thái phiên: ${String(e)}`))
    invoke<MainConfig>('session_config').then(setConfig, failed)
    invoke<DeviceList>('session_devices').then(setDevices, failed)
    const tick = window.setInterval(() => setNow(Date.now()), 1000)
    return () => {
      window.clearInterval(tick)
      for (const off of offs) off.then((f) => f(), console.error)
    }
  }, [])

  const command = (name: string) => {
    // cleared before the call: the run's first events can arrive before its answer
    if (name === 'session_start') setSession(initialSession)
    setError(null)
    invoke<LiveStatus>(name).then(took, failed)
  }
  const change = (dir: DirName, key: string, value: string | boolean) => {
    setError(null)
    invoke<MainConfig>('session_set', { change: changeOf(dir, key, value) }).then((c) => {
      setConfig(c)
      // the lists depend on the choices (the cable Speak plays into is not a Listen source)
      invoke<DeviceList>('session_devices').then(setDevices, failed)
    }, failed)
  }

  const fromEvents = mainView(session, now)
  const live = status ? liveView(status.s, now - status.at) : null
  return {
    view: { ...fromEvents, ...(live ?? {}), lastLine: fromEvents.lastLine, note: error },
    controls: config ? liveControls(config, devices, status?.s ?? null) : null,
    start: () => command('session_start'),
    stop: () => command('session_stop'),
    pause: () => command('session_pause'),
    dismiss: () => command('session_dismiss'),
    change,
  }
}

/** A caption overlay window's view: the app's `mt-overlay` events for that direction. */
export function useOverlay(dir: DirName): OverlayView | null {
  const [view, setView] = useState<OverlayView | null>(null)
  useEffect(() => {
    const off = listen<OverlayView>('mt-overlay', (e) => {
      if (e.payload.dir === dir) setView(e.payload)
    })
    // an event that came first is newer than this answer
    invoke<OverlayView>('overlay_view', { dir }).then((v) => setView((prev) => prev ?? v), console.error)
    return () => {
      off.then((f) => f(), console.error)
    }
  }, [dir])
  return view
}

// The engine as a data source for the main window: Tauri events in, the session's commands out.

import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { emitTo, listen } from '@tauri-apps/api/event'
import { decodeEnvelope } from './events.ts'
import type { OverlayView } from './overlay.ts'
import { changeOf, liveControls, liveView, newer, type DeviceList, type DirName, type LiveStatus, type MainConfig } from './live.ts'
import { initialSession, mainView, reduce, type MainControls, type MainView, type SessionState } from './session.ts'
import type { HotkeyAnswer, SettingsView } from './settings.ts'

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

/** `bar`: the compact bar's window, which shows no errors: the main window takes its place and says why. */
export function useEngineMain(bar = false): EngineMain {
  const [session, setSession] = useState<SessionState>(initialSession)
  const [status, setStatus] = useState<{ at: number; s: LiveStatus } | null>(null)
  const [config, setConfig] = useState<MainConfig | null>(null)
  const [devices, setDevices] = useState<DeviceList | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [now, setNow] = useState(() => Date.now())

  const took = (s: LiveStatus) => setStatus((prev) => (newer(prev?.s ?? null, s) ? { at: Date.now(), s } : prev))
  const failed = (e: unknown) => {
    if (!bar) return setError(String(e))
    emitTo('main', 'mt-note', String(e)).catch(console.error)
    invoke('compact_leave').catch(console.error)
  }
  // the bar's window stays made while hidden: a read nobody asked for never brings the main window up
  const quiet = bar ? console.error : failed
  // the bar shows no device
  const readDevices = (onError: (e: unknown) => void) => {
    if (!bar) invoke<DeviceList>('session_devices').then(setDevices, onError)
  }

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
      // a start refused from the tray or the bar
      ...(bar ? [] : [listen<string>('mt-note', (e) => setError(e.payload))]),
      // the settings window changed a choice the cards show
      listen('mt-settings', () => {
        invoke<MainConfig>('session_config').then(setConfig, quiet)
        readDevices(quiet)
      }),
    ]
    invoke<LiveStatus>('session_status').then(took, (e) => failed(`Không đọc được trạng thái phiên: ${String(e)}`))
    invoke<MainConfig>('session_config').then(setConfig, failed)
    readDevices(failed)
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
    // refused on the bar, the app itself puts the main window in its place with why
    if (bar && (name === 'session_start' || name === 'session_pause')) {
      invoke<LiveStatus>('compact_run', { what: name.slice('session_'.length) }).then(took, console.error)
      return
    }
    invoke<LiveStatus>(name).then(took, failed)
  }
  const change = (dir: DirName, key: string, value: string | boolean) => {
    setError(null)
    invoke<MainConfig>('session_set', { change: changeOf(dir, key, value) }).then((c) => {
      setConfig(c)
      // the lists depend on the choices (the cable Speak plays into is not a Listen source)
      readDevices(failed)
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

export interface EngineSettings {
  view: SettingsView | null
  devices: DeviceList | null
  /** Translating now: profiles cannot be changed. */
  active: boolean
  note: { text: string; error: boolean } | null
  /** Resolves once the app answered, the view updated. */
  set: (key: string, value: unknown) => Promise<void>
  hotkey: (key: string, mods: number, vk: number) => Promise<HotkeyAnswer>
  useProfile: (name: string) => void
  /** The error, or `null` once saved. */
  saveProfile: (name: string, overwrite: boolean) => Promise<string | null>
  deleteProfile: (name: string) => void
  refreshDevices: () => void
  showError: (text: string) => void
  editCaptions: () => void
}

/** The settings window: the `settings_*` and `profile_*` commands; re-read when another window changed a setting. */
export function useEngineSettings(): EngineSettings {
  const [view, setView] = useState<SettingsView | null>(null)
  const [devices, setDevices] = useState<DeviceList | null>(null)
  const [active, setActive] = useState(false)
  const [note, setNote] = useState<{ text: string; error: boolean } | null>(null)

  const failed = (e: unknown) => {
    setNote({ text: String(e), error: true })
    return String(e)
  }
  const readDevices = () => invoke<DeviceList>('session_devices').then(setDevices, failed)

  useEffect(() => {
    const offs = [
      listen('mt-settings', () => {
        invoke<SettingsView>('settings_view').then(setView, console.error)
      }),
      listen<LiveStatus>('mt-live', (e) => setActive(e.payload.active)),
    ]
    invoke<SettingsView>('settings_view').then(setView, (e) => setNote({ text: `Không đọc được cài đặt: ${String(e)}`, error: true }))
    invoke<LiveStatus>('session_status').then((s) => setActive(s.active), console.error)
    readDevices()
    return () => {
      for (const off of offs) off.then((f) => f(), console.error)
    }
  }, [])

  // the error, or null
  const run = (name: string, args: Record<string, unknown>, done?: string) =>
    invoke<SettingsView>(name, args).then((v) => {
      setView(v)
      setNote(done ? { text: done, error: false } : null)
      return null
    }, failed)

  return {
    view,
    devices,
    active,
    note,
    set: (key, value) =>
      run('settings_set', { key, value }).then((error) => {
        // the lists depend on the choices (the cable Speak plays into is not a Listen source)
        if (!error && /^(listen|speak)\./.test(key)) readDevices()
      }),
    hotkey: (key, mods, vk) =>
      invoke<HotkeyAnswer>('settings_hotkey', { key, mods, vk }).then((a) => {
        setView(a.view)
        return a
      }),
    useProfile: (name) => void run('profile_use', { name }, name ? `Đang dùng hồ sơ “${name}”.` : 'Đã thôi dùng hồ sơ.'),
    saveProfile: (name, overwrite) =>
      invoke<SettingsView>('profile_save', { name, overwrite }).then((v) => {
        setView(v)
        setNote({ text: `Đã lưu hồ sơ “${name.trim()}”.`, error: false })
        return null
      }, (e) => String(e)),
    deleteProfile: (name) => void run('profile_delete', { name }, `Đã xoá hồ sơ “${name}”.`),
    refreshDevices: () => void readDevices(),
    showError: (text) => setNote({ text, error: true }),
    editCaptions: () => void invoke('overlay_edit', { on: true }).catch(failed),
  }
}

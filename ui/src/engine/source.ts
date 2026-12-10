// The engine as a data source for the main window: Tauri events in, the session's commands out.

import { useEffect, useMemo, useReducer, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { emitTo, listen } from '@tauri-apps/api/event'
import { decodeEnvelope, type ReplayToken } from './events.ts'
import {
  again as againOf, apply, asked, empty, readAsked, merge, onEvent, refused, sent, type Again, type LinesView, type Statuses, type Update,
} from './lines.ts'
import {
  SAVE_MS as NOTES_SAVE_MS, noReads, readAsked as noteAsked, readEvent, readRefused, readSent, type Reads, type SaveState,
} from './notes.ts'
import type { OverlayView } from './overlay.ts'
import { changeOf, liveControls, liveView, newer, type DeviceList, type DirName, type LiveStatus, type MainConfig } from './live.ts'
import { initialSession, mainView, reduce, type MainControls, type MainView, type SessionState } from './session.ts'
import type { HotkeyAnswer, SettingsView } from './settings.ts'
import type { CableStatus, KeyStatus, KeysView } from './keys.ts'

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

export interface EngineLines {
  view: LinesView
  statuses: Statuses
  agains: Record<number, Again>
  status: LiveStatus | null
  /** The Start hotkey as saved. */
  runHotkey: string
  /** Why Start was refused, or what could not be read. */
  note: string | null
  /** `session_status` failed: no status until the session changes. */
  statusFailed: boolean
  replay: (id: number) => void
  prefetch: (id: number) => void
  again: (id: number) => void
  start: () => void
  pin: (on: boolean) => void
}

/** The live transcript window: the app's rows, and each row read into the meeting or translated again. */
export function useEngineLines(): EngineLines {
  const [view, setView] = useState<LinesView>(empty)
  const [status, setStatus] = useState<LiveStatus | null>(null)
  const [runHotkey, setRunHotkey] = useState('')
  const [note, setNote] = useState<string | null>(null)
  const [statusFailed, setStatusFailed] = useState(false)
  // read and changed outside React's batching: a click must see the row's state at once
  const statuses = useRef<Statuses>({})
  const agains = useRef<Record<number, Again>>({})
  const lang = useRef('')
  lang.current = status?.replay_lang ?? ''
  const [, render] = useReducer((n: number) => n + 1, 0)
  // the rows' callbacks stay the same function, so a new line redraws only that line
  const actions = useMemo(() => {
    const setStatuses = (f: (s: Statuses) => Statuses) => {
      statuses.current = f(statuses.current)
      render()
    }
    const setAgain = (id: number, a: Again) => {
      agains.current = { ...agains.current, [id]: a }
      render()
    }
    return {
      setStatuses,
      replay: (id: number) => {
        const next = asked(statuses.current, id, lang.current)
        if (!next) return
        agains.current = readAsked(agains.current, id)
        setStatuses(() => next)
        invoke<{ token: ReplayToken; text: string }>('transcript_replay', { id }).then(
          (a) => setStatuses((s) => sent(s, a.token, a.text)),
          (e) => setStatuses((s) => refused(s, id, String(e))),
        )
      },
      prefetch: (id: number) => void invoke('transcript_prefetch', { id }).catch(console.error),
      again: (id: number) => {
        if (agains.current[id]?.state === 'busy') return
        setAgain(id, againOf.busy())
        invoke<string>('transcript_again', { id }).then(
          (text) => setAgain(id, againOf.done(text)),
          (e) => setAgain(id, againOf.error(String(e))),
        )
      },
      start: () => {
        setNote(null)
        invoke('session_start').catch((e) => setNote(String(e)))
      },
      pin: (on: boolean) => void invoke('transcript_pin', { on }).catch(console.error),
    }
  }, [])

  useEffect(() => {
    // updates that come while the whole list is read are applied on top of it
    let pending: Update[] | null = []
    const readConfig = () => invoke<MainConfig>('session_config').then((c) => setRunHotkey(c.run_hotkey ?? ''), console.error)
    const offs = [
      listen<Update>('mt-lines', (e) => {
        if (pending) pending.push(e.payload)
        else setView((v) => apply(v, e.payload))
      }),
      listen<unknown>('mt-event', (e) => {
        try {
          const ev = decodeEnvelope(e.payload)
          if (ev.kind === 'replayed') actions.setStatuses((s) => onEvent(s, ev))
        } catch (err) {
          console.error(err)
        }
      }),
      listen<LiveStatus>('mt-live', (e) => setStatus((prev) => (newer(prev, e.payload) ? e.payload : prev))),
      listen('mt-settings', () => void readConfig()),
    ]
    void Promise.all(offs).then(() => {
      const settle = (v: LinesView) => {
        const earlier = pending ?? []
        pending = null
        setView(merge(v, earlier))
      }
      invoke<LinesView>('transcript_view').then(settle, (e) => {
        // the lines that come from now on still show
        setNote(`Không đọc được bản ghi: ${String(e)}`)
        settle(empty)
      })
      invoke<LiveStatus>('session_status').then((s) => setStatus((prev) => (newer(prev, s) ? s : prev)), (e) => {
        // `mt-live` comes only on a change: without this the window would wait for good
        setStatusFailed(true)
        setNote(`Không đọc được trạng thái phiên: ${String(e)}`)
      })
      void readConfig()
    })
    return () => {
      for (const off of offs) off.then((f) => f(), console.error)
    }
  }, [actions])

  return {
    view,
    statuses: statuses.current,
    agains: agains.current,
    status,
    runHotkey,
    note,
    statusFailed,
    replay: actions.replay,
    prefetch: actions.prefetch,
    again: actions.again,
    start: actions.start,
    pin: actions.pin,
  }
}

/** The minutes the AI wrote and the lines they cover (`notes::Summary`). */
export interface NotesSummary {
  text: string
  from: number
  to: number
  speakers: number
}

export interface EngineNotes {
  /** `notes_view` answered: the text box shows the saved notes. */
  loaded: boolean
  text: string
  save: SaveState
  reads: Reads
  status: LiveStatus | null
  statusFailed: boolean
  summary: NotesSummary | null
  summarizing: boolean
  summaryError: string | null
  edit: (text: string) => void
  replay: (line: string) => void
  prefetch: (line: string) => void
  summarize: () => void
  pin: (on: boolean) => void
}

/** The notes window: the text saved by the app at each key, a line read into the meeting, the session summarized. */
export function useEngineNotes(): EngineNotes {
  const [loaded, setLoaded] = useState(false)
  const [text, setText] = useState('')
  const [save, setSave] = useState<SaveState>({ pending: false, saved: true, error: null })
  const [status, setStatus] = useState<LiveStatus | null>(null)
  const [statusFailed, setStatusFailed] = useState(false)
  const [summary, setSummary] = useState<NotesSummary | null>(null)
  const [summarizing, setSummarizing] = useState(false)
  const [summaryError, setSummaryError] = useState<string | null>(null)
  // read and changed outside React's batching: a click must see the reading's state at once
  const reads = useRef<Reads>(noReads)
  const lastEdit = useRef(0)
  const keys = useRef(0)
  const lang = useRef('')
  lang.current = status?.replay_lang ?? ''
  const [, render] = useReducer((n: number) => n + 1, 0)
  const actions = useMemo(() => {
    const setReads = (f: (r: Reads) => Reads) => {
      reads.current = f(reads.current)
      render()
    }
    return {
      setReads,
      edit: (t: string) => {
        setText(t)
        lastEdit.current = Date.now()
        setSave((s) => ({ ...s, pending: true }))
        invoke('notes_edit', { key: ++keys.current, text: t }).catch((e) => setSave({ pending: false, saved: false, error: String(e) }))
      },
      replay: (line: string) => {
        const next = noteAsked(reads.current, line, lang.current)
        if (!next) return
        const ask = next.cur!.ask
        setReads(() => next)
        invoke<{ token: ReplayToken; text: string }>('notes_replay', { line }).then(
          (a) => setReads((r) => readSent(r, ask, a.token, a.text)),
          (e) => setReads((r) => readRefused(r, ask, String(e))),
        )
      },
      prefetch: (line: string) => void invoke('notes_prefetch', { line }).catch(console.error),
      summarize: () => {
        setSummarizing(true)
        setSummaryError(null)
        invoke<NotesSummary>('notes_summarize').then(
          (s) => setSummary(s),
          (e) => setSummaryError(String(e)),
        ).finally(() => setSummarizing(false))
      },
      pin: (on: boolean) => void invoke('notes_pin', { on }).catch(console.error),
    }
  }, [])

  useEffect(() => {
    const offs = [
      listen<{ saved: boolean; error: string | null }>('mt-notes', (e) => {
        // a key typed while it was written: that text is still to be written
        const typing = Date.now() - lastEdit.current < NOTES_SAVE_MS
        setSave({ pending: typing, saved: e.payload.saved, error: e.payload.error })
      }),
      listen<unknown>('mt-event', (e) => {
        try {
          const ev = decodeEnvelope(e.payload)
          if (ev.kind === 'replayed') actions.setReads((r) => readEvent(r, ev))
        } catch (err) {
          console.error(err)
        }
      }),
      listen<LiveStatus>('mt-live', (e) => setStatus((prev) => (newer(prev, e.payload) ? e.payload : prev))),
    ]
    void Promise.all(offs).then(() => {
      invoke<{ text: string; saved: boolean; error: string | null; key: number }>('notes_view').then((v) => {
        // a window loaded again in the same run counts its keys on from the last one the app applied
        keys.current = Math.max(keys.current, v.key)
        setText(v.text)
        setSave({ pending: false, saved: v.saved, error: v.error })
        setLoaded(true)
      }, (e) => {
        setSave({ pending: false, saved: false, error: `Không đọc được ghi chú: ${String(e)}` })
        setLoaded(true)
      })
      invoke<LiveStatus>('session_status').then((s) => setStatus((prev) => (newer(prev, s) ? s : prev)), () => setStatusFailed(true))
    })
    return () => {
      for (const off of offs) off.then((f) => f(), console.error)
    }
  }, [actions])

  return {
    loaded, text, save, reads: reads.current, status, statusFailed, summary, summarizing, summaryError,
    edit: actions.edit, replay: actions.replay, prefetch: actions.prefetch, summarize: actions.summarize, pin: actions.pin,
  }
}

export interface EngineKeys {
  /** `null` until read. */
  view: KeysView | null
  /** Why the keys could not be read. */
  failed: string | null
  refresh: () => void
  /** The key checked by its service and saved when accepted; the error is the app's message. */
  check: (name: string, key: string) => Promise<KeyStatus>
}

/** The API keys as the app tells them: there or not, checked in this run or not; never a key. */
export function useEngineKeys(): EngineKeys {
  const [view, setView] = useState<KeysView | null>(null)
  const [failed, setFailed] = useState<string | null>(null)
  const refresh = () => void invoke<KeysView>('key_status').then((v) => {
    setView(v)
    setFailed(null)
  }, (e) => setFailed(String(e)))
  useEffect(refresh, [])
  return {
    view,
    failed,
    refresh,
    check: (name, key) => invoke<KeyStatus>('key_check', { name, key }).then((s) => {
      refresh()
      return s
    }),
  }
}

export interface EngineCable {
  /** `null` until checked. */
  status: CableStatus | null
  checking: boolean
  check: () => void
}

/** The first run's cable check: the app reads the device list. */
export function useEngineCable(): EngineCable {
  const [status, setStatus] = useState<CableStatus | null>(null)
  const [checking, setChecking] = useState(false)
  return {
    status,
    checking,
    check: () => {
      setChecking(true)
      invoke<CableStatus>('cable_status').then(setStatus, (e) => setStatus({ state: 'error', message: String(e) }))
        .finally(() => setChecking(false))
    },
  }
}

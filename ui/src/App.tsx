import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { ROUTES } from '@/routes'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import {
  inTauri, useEngineCable, useEngineKeys, useEngineLines, useEngineMain, useEngineNotes, useEngineSettings, useOverlay,
} from '@/engine/source'
import { SONIOX, aiService, keyOf } from '@/engine/keys'
import { liveRow, sessionView } from '@/engine/lines'
import { metaOf, parseSummary, saveFailed, saveLabel } from '@/engine/notes'
import { CompactBar } from '@/screens/CompactBar'
import { FirstRun, useKeyField } from '@/screens/FirstRun'
import { MainWindow } from '@/screens/Main'
import { NotesWindow } from '@/screens/Notes'
import { OverlayWindow } from '@/screens/Overlay'
import { AiKeyField, SettingsWindow, SonioxKeyGroup } from '@/screens/SettingsWindow'
import { TranscriptWindow } from '@/screens/LiveTranscript'

const params = new URLSearchParams(window.location.search)

/** The app's windows follow Windows' light or dark theme. */
function useWindowsTheme() {
  useLayoutEffect(() => {
    const scheme = window.matchMedia('(prefers-color-scheme: dark)')
    const apply = () => document.documentElement.classList.toggle('dark', scheme.matches)
    apply()
    scheme.addEventListener('change', apply)
    return () => scheme.removeEventListener('change', apply)
  }, [])
}

/** The desktop app's main window: the first run while there is no Soniox key, then the session. */
function EngineApp() {
  const keys = useEngineKeys()
  const [setUp, setSetUp] = useState(false)
  useWindowsTheme()
  if (!keys.view && !keys.failed) {
    return <div className="flex h-screen items-center justify-center bg-background p-6 text-body text-muted-foreground">Đang mở…</div>
  }
  if (keys.view?.first_run && !setUp) return <FirstRunApp keys={keys} onDone={() => setSetUp(true)} />
  return <MainApp />
}

/** The first run: the Soniox key checked and saved by the app, then the cable read from the device list. */
function FirstRunApp({ keys, onDone }: { keys: ReturnType<typeof useEngineKeys>; onDone: () => void }) {
  const cable = useEngineCable()
  const key = useKeyField((k) => keys.check(SONIOX.name, k))
  const saved = keyOf(keys.view, SONIOX.name)
  const keyDone = saved?.checked === 'valid'
  // a key saved in Settings › AI meanwhile counts too: read again when the window comes back
  useLayoutEffect(() => {
    window.addEventListener('focus', keys.refresh)
    return () => window.removeEventListener('focus', keys.refresh)
  }, [])
  useLayoutEffect(() => { if (keyDone) cable.check() }, [keyDone])
  return (
    <FirstRun field={key.field} saved={saved} cable={cable.status} cableChecking={cable.checking}
      onType={key.onType} onCheck={key.onCheck} onRecheck={cable.check} onLater={onDone} onStart={onDone} />
  )
}

/** The session's window, fed by the engine. */
function MainApp() {
  const e = useEngineMain()
  // the window's choices arrive with the first command's answer
  if (!e.controls) {
    return (
      <div className="flex h-screen items-center justify-center bg-background p-6 text-body text-muted-foreground">
        {e.view.note ?? 'Đang mở…'}
      </div>
    )
  }
  return (
    <MainWindow view={e.view} controls={e.controls} onStart={e.start} onStop={e.stop} onPause={e.pause}
      onDismiss={e.dismiss} onChange={e.change} onSettings={() => void invoke('settings_open').catch(console.error)}
      onCompact={() => void invoke('compact_enter').catch(console.error)}
      onTranscript={() => void invoke('transcript_open').catch(console.error)}
      onNotes={() => void invoke('notes_open').catch(console.error)} />
  )
}

/** The settings window: its section changes in place. */
function SettingsApp() {
  const engine = useEngineSettings()
  const keys = useEngineKeys()
  const [tab, setTab] = useState(params.get('tab') ?? 'devices')
  useWindowsTheme()
  // read again when the AI page opens or the window comes back: the first run may have saved a key since
  useLayoutEffect(() => { if (tab === 'ai') keys.refresh() }, [tab])
  useLayoutEffect(() => {
    window.addEventListener('focus', keys.refresh)
    return () => window.removeEventListener('focus', keys.refresh)
  }, [])
  const check = (name: string) => (key: string) => keys.check(name, key)
  return (
    <SettingsWindow engine={engine} tab={tab} onTab={setTab}
      keySlot={<SonioxKeyGroup status={keyOf(keys.view, SONIOX.name)} check={check(SONIOX.name)} />}
      aiKeySlot={(p) => {
        const name = aiService(p).name
        return <AiKeyField key={p.id} provider={p} status={keyOf(keys.view, name)} check={check(name)} />
      }} />
  )
}

const EDGE_FADE = {
  maskImage: 'linear-gradient(to right, transparent, black 24px, black calc(100% - 24px), transparent), '
    + 'linear-gradient(to bottom, transparent, black 24px, black calc(100% - 24px), transparent)',
  maskComposite: 'intersect',
}

/** The compact bar's window: always dark, see-through around the bar, sized to it by the app. */
function CompactApp() {
  const e = useEngineMain(true)
  const bar = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    document.documentElement.classList.add('dark')
    document.documentElement.style.background = 'transparent'
    document.body.style.background = 'transparent'
  }, [])
  // measured whenever its size changes (a state, a language, a late font), not only when React renders
  useLayoutEffect(() => {
    const el = bar.current
    if (!el) return
    const fit = () => void invoke('compact_fit', { width: el.offsetWidth, height: el.offsetHeight }).catch(console.error)
    const watch = new ResizeObserver(fit)
    watch.observe(el)
    void document.fonts.ready.then(fit)
    return () => watch.disconnect()
  }, [e.controls === null])
  if (!e.controls) return null
  const c = e.controls
  const call = (name: string) => () => void invoke(name).catch(console.error)
  return (
    // the shadow fades out over the window's see-through edge (`tray::SHADOW`) instead of stopping at it
    <div className="flex h-screen items-center justify-center p-6" style={EDGE_FADE}>
      <CompactBar ref={bar} running={e.view.running} paused={e.view.paused} elapsed={e.view.elapsed}
        listen={{ on: c.listen.enabled, pair: c.listen.pair }} speak={{ on: c.speak.enabled, pair: c.speak.pair }}
        startOff={e.view.keyRejected}
        onStart={e.start} onStop={e.stop} onPause={e.pause}
        onDirection={(dir, on) => e.change(dir, 'enabled', on)}
        onTool={(tool) => {
          if (tool === 'captions') call('captions_toggle')()
          if (tool === 'expand') call('compact_leave')()
          if (tool === 'transcript') call('transcript_open')()
        }}
        onDrag={() => void getCurrentWindow().startDragging().catch(console.error)} />
    </div>
  )
}

/** A caption overlay window: always dark, see-through around its box. */
function OverlayApp({ dir }: { dir: 'listen' | 'speak' }) {
  const view = useOverlay(dir)
  useLayoutEffect(() => {
    document.documentElement.classList.add('dark')
    document.documentElement.style.background = 'transparent'
    document.body.style.background = 'transparent'
  }, [])
  return view ? <OverlayWindow view={view} /> : null
}

/** The live transcript window, fed by the app's lines. */
function TranscriptApp() {
  const e = useEngineLines()
  useWindowsTheme()
  const live = useMemo(() => e.view.live.map(liveRow), [e.view.live])
  const s = sessionView(e.status, e.statusFailed)
  return (
    <TranscriptWindow rows={e.view.rows} live={live} statuses={e.statuses} agains={e.agains} running={!s.startable}
      listening={s.listening} replayOff={s.replayOff} replayLang={s.replayLang}
      startKeys={e.runHotkey ? e.runHotkey.split('+') : []} note={e.note}
      onStart={e.start} onReplay={e.replay} onPrefetch={e.prefetch} onAgain={e.again} onPin={e.pin} />
  )
}

/** The notes window: the user's notes, saved by the app at each key, and the session summarized by the AI. */
function NotesApp() {
  const e = useEngineNotes()
  useWindowsTheme()
  const summary = useMemo(() => (e.summary ? parseSummary(e.summary.text) : null), [e.summary])
  const s = sessionView(e.status, e.statusFailed)
  if (!e.loaded) {
    return <div className="flex h-screen items-center justify-center bg-background p-6 text-body text-muted-foreground">Đang mở…</div>
  }
  return (
    <NotesWindow text={e.text} saveLabel={saveLabel(e.save)} saveFailed={saveFailed(e.save)} saveError={e.save.error}
      meta={e.summary ? metaOf(e.summary.from, e.summary.to, e.summary.speakers) : null}
      summary={summary} summarizing={e.summarizing} summaryError={e.summaryError}
      read={e.reads.cur} readOff={s.replayOff} readLang={s.replayLang}
      onText={e.edit} onSummarize={e.summarize} onReplay={e.replay} onPrefetch={e.prefetch} onPin={e.pin} />
  )
}

export default function App() {
  if (inTauri() && params.get('window') === 'overlay') {
    return <OverlayApp dir={params.get('dir') === 'speak' ? 'speak' : 'listen'} />
  }
  if (inTauri() && params.get('window') === 'settings') return <SettingsApp />
  if (inTauri() && params.get('window') === 'compact') return <CompactApp />
  if (inTauri() && params.get('window') === 'transcript') return <TranscriptApp />
  if (inTauri() && params.get('window') === 'notes') return <NotesApp />
  const route = ROUTES.find((r) => r.id === params.get('screen'))
  if (!route && inTauri()) return <EngineApp />
  if (!route) {
    return (
      <main className="mx-auto max-w-xl p-8">
        <h1 className="mb-4 text-xl font-semibold">meeting-translator UI v2</h1>
        <ul className="space-y-1">
          {ROUTES.map((r) => (
            <li key={r.id}>
              <a className="text-primary underline-offset-4 hover:underline" href={`?screen=${r.id}`}>{r.title}</a>
            </li>
          ))}
        </ul>
      </main>
    )
  }
  if (route.id !== 'playground') {
    // On <html>, so portals (select menus, dialogs) follow the theme too; the playground themes itself.
    document.documentElement.classList.toggle('dark', route.dark || params.get('theme') === 'dark')
  }
  const Screen = route.component
  return <Screen state={params.get('state') ?? ''} />
}

import { useLayoutEffect, useState } from 'react'
import { ROUTES } from '@/routes'
import { invoke } from '@tauri-apps/api/core'
import { inTauri, useEngineMain, useEngineSettings, useOverlay } from '@/engine/source'
import { MainWindow } from '@/screens/Main'
import { OverlayWindow } from '@/screens/Overlay'
import { SettingsWindow } from '@/screens/SettingsWindow'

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

/** The desktop app's main window, fed by the engine. */
function EngineApp() {
  const e = useEngineMain()
  useWindowsTheme()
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
      onDismiss={e.dismiss} onChange={e.change} onSettings={() => void invoke('settings_open').catch(console.error)} />
  )
}

/** The settings window: its section changes in place. */
function SettingsApp() {
  const engine = useEngineSettings()
  const [tab, setTab] = useState(params.get('tab') ?? 'devices')
  useWindowsTheme()
  return <SettingsWindow engine={engine} tab={tab} onTab={setTab} />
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

export default function App() {
  if (inTauri() && params.get('window') === 'overlay') {
    return <OverlayApp dir={params.get('dir') === 'speak' ? 'speak' : 'listen'} />
  }
  if (inTauri() && params.get('window') === 'settings') return <SettingsApp />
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

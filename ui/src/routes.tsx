import type { ComponentType } from 'react'
import { TokenPlayground } from '@/playground/TokenPlayground'
import { CaptionsOverlayScreen } from '@/screens/CaptionsOverlay'
import { CompactBarScreen } from '@/screens/CompactBar'
import { FirstRunScreen } from '@/screens/FirstRun'
import { LiveTranscriptScreen } from '@/screens/LiveTranscript'
import { MainScreen } from '@/screens/Main'
import { NotesScreen } from '@/screens/Notes'
import { SettingsScreen } from '@/screens/Settings'

/** dark: the window is dark in both themes (it sits over meeting video). */
export type Route = { id: string; title: string; component: ComponentType<{ state: string }>; dark?: boolean }

export const ROUTES: Route[] = [
  { id: 'playground', title: 'Token Playground', component: TokenPlayground },
  { id: 'first-run', title: 'Thiết lập lần đầu', component: FirstRunScreen },
  { id: 'main', title: 'Cửa sổ chính', component: MainScreen },
  { id: 'settings', title: 'Cài đặt', component: SettingsScreen },
  { id: 'captions-overlay', title: 'Phụ đề nổi', component: CaptionsOverlayScreen, dark: true },
  { id: 'live-transcript', title: 'Bản ghi trực tiếp', component: LiveTranscriptScreen },
  { id: 'notes', title: 'Ghi chú', component: NotesScreen },
  { id: 'compact-bar', title: 'Thanh nhỏ', component: CompactBarScreen, dark: true },
]

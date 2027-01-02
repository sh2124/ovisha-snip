import '@fontsource-variable/inter'
import './styles.css'
import './system'
import { watchTheme } from './theme'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { createRoot } from 'react-dom/client'
import type { ReactNode } from 'react'

// Every window loads this page. Its label says which screen it is.
const [kind, n] = getCurrentWindow().label.split('-')
document.documentElement.dataset.view = kind
watchTheme()
if (import.meta.env.PROD) addEventListener('contextmenu', (e) => e.preventDefault())

// Only the code of that screen is loaded, because most of the windows are small and always there.
const screens: Record<string, () => Promise<ReactNode>> = {
  overlay: async () => { const { Overlay } = await import('./Overlay'); return <Overlay index={Number(n)} /> },
  main: async () => { const { Main } = await import('./Tabs'); return <Main /> },
  rec: async () => { const { Island } = await import('./Rec'); return <Island /> },
  script: async () => { const { Script } = await import('./Rec'); return <Script /> },
  float: async () => { const { FloatButton } = await import('./FloatButton'); return <FloatButton /> },
  cam: async () => { const { Cam } = await import('./Cam'); return <Cam /> },
  ink: async () => { const { Ink } = await import('./Ink'); return <Ink /> },
  keys: async () => { const { Keys } = await import('./Ink'); return <Keys /> },
  fly: async () => { const { Fly } = await import('./Fly'); return <Fly /> },
  pin: async () => { const { Pin } = await import('./Pin'); return <Pin /> },
  toast: async () => { const { Toast } = await import('./Toast'); return <Toast /> },
  panel: async () => { const { Panel } = await import('./Panel'); return <Panel /> },
}
const root = createRoot(document.getElementById('root')!)
;(screens[kind] ?? screens.panel)().then((view) => root.render(view))

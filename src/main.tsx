import '@fontsource-variable/inter'
import './styles.css'
import { watchTheme } from './theme'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { createRoot } from 'react-dom/client'
import { FloatButton } from './FloatButton'
import { Main } from './Tabs'
import { Overlay } from './Overlay'
import { Panel } from './Panel'
import { Cam } from './Cam'
import { Ink, Keys } from './Ink'
import { Fly } from './Fly'
import { Pin } from './Pin'
import { Island, Script } from './Rec'
import { Toast } from './Toast'

// Every window loads this page. Its label says which screen it is.
const [kind, n] = getCurrentWindow().label.split('-')
document.documentElement.dataset.view = kind
watchTheme()
if (import.meta.env.PROD) addEventListener('contextmenu', (e) => e.preventDefault())

const view = kind === 'overlay' ? <Overlay index={Number(n)} /> : kind === 'main' ? <Main /> : kind === 'rec' ? <Island /> : kind === 'script' ? <Script /> : kind === 'float' ? <FloatButton /> : kind === 'cam' ? <Cam /> : kind === 'ink' ? <Ink /> : kind === 'keys' ? <Keys /> : kind === 'fly' ? <Fly /> : kind === 'pin' ? <Pin /> : kind === 'toast' ? <Toast /> : <Panel />
createRoot(document.getElementById('root')!).render(view)

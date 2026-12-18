import '@fontsource-variable/inter'
import './styles.css'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { createRoot } from 'react-dom/client'
import { FloatButton } from './FloatButton'
import { Main } from './Tabs'
import { Overlay } from './Overlay'
import { Panel } from './Panel'
import { Frame, RecBar } from './Rec'
import { Toast } from './Toast'

// Every window loads this page. Its label says which screen it is.
const [kind, n] = getCurrentWindow().label.split('-')
document.documentElement.dataset.view = kind
if (import.meta.env.PROD) addEventListener('contextmenu', (e) => e.preventDefault())

const view = kind === 'overlay' ? <Overlay index={Number(n)} /> : kind === 'main' ? <Main /> : kind === 'rec' ? <RecBar /> : kind === 'frame' ? <Frame /> : kind === 'float' ? <FloatButton /> : kind === 'toast' ? <Toast /> : <Panel />
createRoot(document.getElementById('root')!).render(view)

import { call, type Settings } from './api'
import { listen } from '@tauri-apps/api/event'

const dark = matchMedia('(prefers-color-scheme: dark)')
let theme = 'system'
try { theme = localStorage.getItem('theme') ?? 'system' } catch { /* Windows decides then. */ }
const paint = () => { document.documentElement.dataset.theme = theme === 'system' ? (dark.matches ? 'dark' : 'light') : theme }

/** Colors follow the choice in Settings, or Windows. The last choice is kept here, so that a window never opens in the wrong color. */
export function watchTheme() {
  const read = () => call<{ settings: Settings }>('get_settings').then((r) => {
    theme = r.settings.theme
    try { localStorage.setItem('theme', theme) } catch { /* It is read again next time. */ }
    paint()
  }, () => {})
  paint(); read()
  dark.addEventListener('change', paint)
  listen('settings', read)
}

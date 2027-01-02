import { listen } from '@tauri-apps/api/event'
import { useSyncExternalStore } from 'react'
import { call } from './api'

/** Languages of the menus. English is the text in the code itself; the others are in `lang/*.json`, which the Rust side also reads. */
export type Lang = 'en' | 'hi' | 'mr'
const SHEETS: Record<string, () => Promise<{ default: Record<string, string> }>> = { hi: () => import('./lang/hi.json'), mr: () => import('./lang/mr.json') }

let lang: Lang = 'en'
let sheet: Record<string, string> = {}
/** Texts with values in them, such as `{0} items removed.`, the most exact ones first */
let forms: [RegExp, string][] = []
const waiting = new Set<() => void>()

const fill = (text: string, values: unknown[]) => text.replace(/\{(\d)\}/g, (_, n) => String(values[Number(n)] ?? ''))
export function setSheet(l: Lang, words: Record<string, string>) {
  lang = l; sheet = words
  const plain = (k: string) => k.replace(/\{\d\}/g, '').length
  forms = Object.keys(words).filter((k) => k.includes('{0}')).sort((a, b) => plain(b) - plain(a))
    .map((k) => [new RegExp(`^${k.replace(/[.*+?^$()|[\]\\]/g, '\\$&').replace(/\{\d\}/g, '(.+)')}$`, 's'), words[k]])
}

/** The text in the chosen language. `{0}`, `{1}` stand for the values. Messages that already contain their values,
 *  such as errors from the Rust side, are recognised too. What is not known stays as it is. */
export function tr(text: string, ...values: unknown[]): string {
  const known = sheet[text]
  if (known != null) return fill(known, values)
  if (values.length || lang === 'en') return fill(text, values)
  // Errors from Windows end with their number.
  const code = / \(0x[0-9a-f]+\)$/.exec(text)
  if (code) return tr(text.slice(0, code.index)) + code[0]
  for (const [form, to] of forms) {
    const m = form.exec(text)
    // The values keep the order of their numbers, because every English text counts up from {0}.
    if (m) return fill(to, m.slice(1))
  }
  return text
}
/** The name of a language, from the web view, which knows them all. `code` is one of ours, such as `mar` or `chi_sim`. */
export function languageName(code: string, english: string) {
  if (lang === 'en') return english
  const tag = { chi_sim: 'zh-Hans', chi_tra: 'zh-Hant', srp_latn: 'sr-Latn' }[code] ?? code
  try { return new Intl.DisplayNames([lang], { type: 'language', fallback: 'none' }).of(tag) ?? english } catch { return english }
}
/** For dates and numbers. The digits stay 0 to 9, as on the keyboard and in the shortcuts. */
export const locale = () => lang === 'en' ? undefined : `${lang}-IN-u-nu-latn`
/** Draws a component again when the language changes. Needed only where React would otherwise skip it. */
export const useLang = () => useSyncExternalStore((f) => { waiting.add(f); return () => waiting.delete(f) }, () => lang)

async function change(to: Lang) {
  if (to === lang) return
  const words = SHEETS[to] ? (await SHEETS[to]()).default : {}
  setSheet(to, words)
  document.documentElement.lang = to
  waiting.forEach((f) => f())
}
/** Follows the choice in Settings. The last one is kept here, so that a window never opens in the wrong language. */
export async function watchLang() {
  const read = () => call<{ lang: Lang }>('get_settings').then(async (r) => {
    await change(r.lang)
    try { localStorage.setItem('lang', r.lang) } catch { /* It is read again next time. */ }
  }, () => {})
  listen('settings', read)
  let last: string | null = null
  try { last = localStorage.getItem('lang') } catch { /* private mode */ }
  if (last) { await change(last as Lang); read() } else await read()
}

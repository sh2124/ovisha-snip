import { readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import assert from 'node:assert/strict'
// `api.ts` needs a window; the texts do not.
registerHooks({ resolve: (name, at, next) => name === './api' ? { url: 'data:text/javascript,export const call=()=>{}', shortCircuit: true } : next(name, at) })
const { tr, setSheet, languageName } = await import('../src/lang.ts')
assert.equal(tr('{0} selected', 3), '3 selected')
for (const l of ['hi', 'mr'] as const) {
  const words = JSON.parse(readFileSync(new URL(`../src/lang/${l}.json`, import.meta.url), 'utf8'))
  setSheet(l, words)
  const as = (k: string, ...v: unknown[]) => words[k].replace(/\{(\d)\}/g, (_: string, n: string) => String(v[+n]))
  assert.equal(tr('Copy'), words.Copy)
  // Messages that already have their values, and errors of Windows with their number
  assert.equal(tr('Version 0.9.1 is ready.'), as('Version {0} is ready.', '0.9.1'))
  assert.equal(tr('3 places hidden.'), as('{0} places hidden.', 3))
  assert.equal(tr('Windows could not write the video (0x80070005)'), words['Windows could not write the video'] + ' (0x80070005)')
  assert.equal(tr('Alt+Shift+A was used for “Snip”. That action has no shortcut now.').includes('Alt+Shift+A'), true)
  assert.equal(tr('notes-2027.mp4'), 'notes-2027.mp4')
  assert.notEqual(languageName('fra', 'French'), 'French')
}
console.log('languages ok')

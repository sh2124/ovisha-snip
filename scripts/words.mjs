// Finds every text the app can show and checks that the other languages have it.
// `node scripts/words.mjs` prints what is missing or no longer used, and fails then. It runs with `npm test`.
import { readdirSync, readFileSync as readFile } from 'node:fs'
import ts from 'typescript'

// Git may give Windows other line ends.
const readFileSync = (f) => readFile(f, 'utf8').replace(/\r\n/g, '\n')
const root = new URL('..', import.meta.url).pathname.replace(/^\/([A-Z]:)/, '$1')
/** Texts that look like a message and are not one, or that stay English: key names, product names, the email to the team. */
const NOT = new Set(JSON.parse(readFileSync(root + 'src/lang/stays.json')))
const found = new Map(), must = new Set()
const add = (t, where, sure) => { if (!NOT.has(t)) { if (!found.has(t)) found.set(t, where); if (sure) must.add(t) } }
const message = (t) => /^(\d+ [a-z]|[A-Z][a-z]+|A [a-z]|[A-Z]{3} [a-z]+ed\b)/.test(t) && !/^[A-Z][a-z]+[A-Z]\w*$/.test(t) && !/^(Alt|Ctrl)\+/.test(t)

for (const f of readdirSync(root + 'src').filter((f) => /\.tsx?$/.test(f) && !['lang.ts', 'languages.ts'].includes(f))) {
  const sf = ts.createSourceFile(f, readFileSync(root + 'src/' + f), ts.ScriptTarget.Latest, true, f.endsWith('x') ? ts.ScriptKind.TSX : ts.ScriptKind.TS)
  const form = (n) => n.head.text + n.templateSpans.map((s, i) => `{${i}}` + s.literal.text).join('')
  const walk = (n) => {
    if (ts.isVariableDeclaration(n) && n.name.getText() === 'TRANSLATE') return
    if (ts.isFunctionDeclaration(n) && ['email', 'windowsName'].includes(n.name?.text)) return
    if (ts.isImportDeclaration(n) || ts.isTypeNode(n) || ts.isJsxAttribute(n) && ['d', 'className'].includes(n.name.getText())) return
    if (ts.isCallExpression(n) && n.expression.getText() === 'tr' && ts.isStringLiteral(n.arguments[0])) { add(n.arguments[0].text, f, true); return n.arguments.slice(1).forEach(walk) }
    // Names of keys, and other comparisons
    if (ts.isBinaryExpression(n) && /^[!=]==$/.test(n.operatorToken.getText())) return
    if (ts.isStringLiteralLike(n) && message(n.text)) add(n.text, f)
    if (ts.isTemplateExpression(n) && message(n.head.text + 'x') && /[a-z]{2}/.test(n.head.text)) add(form(n), f)
    if (ts.isTemplateExpression(n) && !n.head.text && / [a-z]{3}/.test(n.templateSpans[0].literal.text)) add(form(n), f)
    if (ts.isJsxText(n) && /[A-Za-z]{2}/.test(n.text)) add('NOT TRANSLATED: ' + n.text.trim(), f, true)
    ts.forEachChild(n, walk)
  }
  walk(sf)
}
const rust = (d) => readdirSync(d, { withFileTypes: true }).flatMap((e) => e.isDirectory() ? rust(d + e.name + '/') : e.name.endsWith('.rs') ? [d + e.name] : [])
for (const f of rust(root + 'src-tauri/src/')) {
  const code = readFileSync(f).replace(/#\[cfg\(test\)\]\nmod [^]*?\n\}\n/g, '').replace(/'\\?"'/g, '')
  for (const [, log, t] of code.matchAll(/(println!\(|expect\()?"((?:[^"\\\n]|\\[^])*)"/g)) {
    if (log) continue
    if (!/^(?:[A-Z{]|\d+ [a-z])[^<>;=]* [^<>;=]*$|^(Quit|Save|Settings|Record|Open|Restart)$/.test(t) || /^(SELECT|INSERT|UPDATE|DELETE|CREATE|ALTER|PRAGMA)\b|^\{\w*\}[ .:]*\{|%[HYS]|HTTP/.test(t)) continue
    let i = 0
    add(t.replace(/\\"/g, '"').replace(/\{\d?[^{}]*\}/g, () => `{${i++}}`), f.split('/').pop())
  }
}
for (const [, t] of readFileSync(root + 'src-tauri/src/phone.html').matchAll(/'([A-Z][a-z]+ [^']+|Starting|Connecting)'|'(Connected\. [^']+)'|>([A-Z][a-z]+ [^<]+)<\/(?:p|button)>/g).map((m) => [0, m[1] ?? m[2] ?? m[3]])) add(t, 'phone.html', true)

if (process.argv[2] === 'list') { console.log([...found].map(([t, f]) => `${f}\t${t}`).join('\n')); process.exit() }
let bad = 0
for (const l of ['hi', 'mr']) {
  const have = JSON.parse(readFileSync(`${root}src/lang/${l}.json`))
  const slots = (t) => [...t.matchAll(/\{\d\}/g)].map(String).sort().join()
  for (const [t, f] of found) if (!(t in have)) { bad++; console.log(`${l}: missing in ${f}: ${t}`) }
  for (const k in have) {
    if (!found.has(k)) { bad++; console.log(`${l}: not used any more: ${k}`) }
    if (slots(k) !== slots(have[k])) { bad++; console.log(`${l}: other values in: ${k}`) }
  }
}
if (bad) process.exit(1)
console.log(`${found.size} texts in every language`)

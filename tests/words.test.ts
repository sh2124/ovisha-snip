import { tableOf, secrets, textOf, nearest, pieces, visible } from '../src/words.ts'
import assert from 'node:assert/strict'
const line = (y: number, ...c: [number, string][]) => c.flatMap(([x, t]) => { let p = x; return t.split(' ').map((s) => { const w = { text: s, x: p, y, w: s.length * 8, h: 14 }; p += s.length * 8 + 5; return w }) })
const t = [line(0, [0, 'Sales this week, all shops']), line(30, [0, 'Filter coffee'], [300, '146 sold'], [600, '₹17,520']), line(60, [0, 'Cold brew'], [300, '98 sold'], [610, '₹19,600']), line(90, [0, 'Tea'], [605, '₹900'])]
assert.deepEqual(tableOf(t), [['Sales this week, all shops', '', ''], ['Filter coffee', '146 sold', '₹17,520'], ['Cold brew', '98 sold', '₹19,600'], ['Tea', '', '₹900']])
const s = [line(0, [0, 'Mail info@ovishatech.com or call +91 80803 40813 today']), line(20, [0, 'Total ₹84,260 on 18/12/2026 order 412']), line(40, [0, 'Card 4111 1111 1111 1111'])]
assert.deepEqual(secrets(s).map((l) => l.map((w) => w.text).join(' ')), ['info@ovishatech.com', '+91 80803 40813', '4111 1111 1111 1111'])
assert.deepEqual(tableOf([...t, line(120, [0, 'A long remark that runs under two of the columns here'])]).at(-1)![0].slice(0, 13), 'A long remark')
assert.equal(pieces(t[1]).length, 3)
assert.equal(t.flat()[nearest(t.flat(), { x: 310, y: 64 })].text, '98')
assert.equal(textOf(visible(s, [{ tool: 'hide', pts: [{ x: 0, y: -2 }, { x: 900, y: 16 }] } as never], null)).includes('info@'), false)
console.log('words ok')

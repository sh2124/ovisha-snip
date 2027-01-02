import { tableOf, secrets, textOf, nearest, pieces, visible, bands, oneOfEach, covers } from '../src/words.ts'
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
// A tall picture is read in bands: they cover it once, overlap, and a line in two of them counts once.
const b = bands(9000, 2000, 120)
assert.equal(b.length, 5)
assert.deepEqual([b[0].own, b[4].until], [0, 9000])
for (let i = 1; i < b.length; i++) assert.ok(b[i].own === b[i - 1].until && b[i].from < b[i - 1].to)
assert.deepEqual(bands(500, 2000, 120), [{ from: 0, to: 500, own: 0, until: 500 }])
assert.deepEqual(oneOfEach([...s, line(21, [1, 'Total ₹84,260 on 18/12/2026 order 412'])]).length, 3)
const c = covers(secrets(s), 4, 1)
assert.deepEqual(c.map((x) => x.id), [4, 5, 6])
assert.equal(secrets(visible(s, c, null)).length, 0)
console.log('words ok')

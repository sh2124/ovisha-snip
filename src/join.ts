import { blob, load, pic, type Item } from './api'
import { locale, tr } from './lang'

const GAP = 16
export type Layout = 'row' | 'column' | 'grid'
export const LAYOUTS: [Layout, string][] = [['row', 'Side by side'], ['column', 'Top to bottom'], ['grid', 'In a grid']]
export const view = (i: Item) => load(pic(`item/${i.id}/view?${i.rev}`))

/** Where each picture goes when they are joined: rows and columns are as large as their largest picture. */
export function arrange(sizes: { w: number; h: number }[], how: Layout) {
  const per = how === 'row' ? sizes.length : how === 'column' ? 1 : Math.ceil(Math.sqrt(sizes.length))
  const rows = Array.from({ length: Math.ceil(sizes.length / per) }, (_, r) => sizes.slice(r * per, r * per + per))
  const cols = Array.from({ length: per }, (_, c) => Math.max(0, ...rows.map((r) => r[c]?.w ?? 0)))
  const heights = rows.map((r) => Math.max(...r.map((s) => s.h)))
  const sum = (a: number[]) => a.reduce((t, n) => t + n + GAP, 0)
  return {
    w: sum(cols) - GAP, h: sum(heights) - GAP,
    at: sizes.map((s, i) => {
      const c = i % per, r = Math.floor(i / per)
      return { x: Math.round(sum(cols.slice(0, c)) + (cols[c] - s.w) / 2), y: Math.round(sum(heights.slice(0, r)) + (heights[r] - s.h) / 2) }
    }),
  }
}

export async function join(items: Item[], how: Layout) {
  const pics = await Promise.all(items.map(view))
  const l = arrange(pics.map((p) => ({ w: p.naturalWidth, h: p.naturalHeight })), how)
  if (l.w > 16000 || l.h > 16000 || l.w * l.h > 120e6) throw 'Together these pictures are too large. Choose fewer.'
  const c = document.createElement('canvas')
  c.width = l.w; c.height = l.h
  const g = c.getContext('2d')!
  g.fillStyle = '#fff'; g.fillRect(0, 0, l.w, l.h)
  pics.forEach((p, i) => g.drawImage(p, l.at[i].x, l.at[i].y))
  return c
}
export const joinedBytes = async (items: Item[], how: Layout) => new Uint8Array(await (await blob(await join(items, how))).arrayBuffer())

/** Marks what differs in orange and greys the rest. Returns the share that differs. */
export function differences(a: Uint8ClampedArray, b: Uint8ClampedArray) {
  let n = 0
  for (let i = 0; i < b.length; i += 4) {
    if (Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]) > 48) { b[i] = 255; b[i + 1] = 106; b[i + 2] = 19; n++ }
    else b[i] = b[i + 1] = b[i + 2] = 190 + (b[i] * 0.3 + b[i + 1] * 0.59 + b[i + 2] * 0.11) * 0.25
    b[i + 3] = 255
  }
  return n / (b.length / 4)
}

/** `2026-12-19` in local time, for grouping by day. */
export const dayKey = (t: number) => { const d = new Date(t); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}` }
export function dayName(key: string, long?: boolean) {
  const [y, m, d] = key.split('-').map(Number), day = new Date(y, m - 1, d), now = new Date()
  const back = Math.round((new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime() - day.getTime()) / 864e5)
  if (back === 0) return tr('Today')
  if (back === 1) return tr('Yesterday')
  const o: Intl.DateTimeFormatOptions = { weekday: long ? 'long' : 'short', day: 'numeric', month: long ? 'long' : 'short' }
  if (y !== now.getFullYear()) o.year = 'numeric'
  return day.toLocaleDateString(locale(), o)
}

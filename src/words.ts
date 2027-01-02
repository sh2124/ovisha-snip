import type { Rect, Shape } from './draw'

/** Words that were read in a picture, line by line. Places are in pixels of the picture. */
export type Word = { text: string; x: number; y: number; w: number; h: number }
const inside = (w: Word, r: Rect) => { const x = w.x + w.w / 2, y = w.y + w.h / 2; return x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h }
export const around = (l: Word[]): Rect => {
  const x = Math.min(...l.map((w) => w.x)), y = Math.min(...l.map((w) => w.y))
  return { x, y, w: Math.max(...l.map((w) => w.x + w.w)) - x, h: Math.max(...l.map((w) => w.y + w.h)) - y }
}

/** Without words that are blurred or cropped away. What is hidden in the picture must not come out as text. */
export function visible(lines: Word[][], shapes: Shape[], crop: Rect | null): Word[][] {
  const hidden = shapes.filter((s) => s.tool === 'hide').map((s) => around(s.pts.map((p) => ({ text: '', ...p, w: 0, h: 0 }))))
  const touches = (w: Word, r: Rect) => Math.min(w.x + w.w, r.x + r.w) - Math.max(w.x, r.x) > w.w * 0.15 && Math.min(w.y + w.h, r.y + r.h) - Math.max(w.y, r.y) > w.h * 0.25
  return lines.map((l) => l.filter((w) => (!crop || inside(w, crop)) && !hidden.some((r) => touches(w, r)))).filter((l) => l.length)
}

/** Pieces of a line. A wide gap starts a new piece, such as a label next to a name. */
export function pieces(line: Word[], gap = 1.1): Word[][] {
  const out: Word[][] = []
  for (const w of line) {
    const p = out.at(-1)?.at(-1)
    if (p && w.x - (p.x + p.w) < Math.max(p.h, w.h) * gap) out.at(-1)!.push(w); else out.push([w])
  }
  return out
}

/** Chinese, Japanese and Thai are written without spaces. */
const TIGHT = /[\u0e00-\u0eff\u3000-\u30ff\u3400-\u9fff\uff00-\uffef]/
export const phrase = (l: Word[]) => l.reduce((t, w) => t + (t && !(TIGHT.test(t.at(-1)!) && TIGHT.test(w.text[0])) ? ' ' : '') + w.text, '')
export const textOf = (lines: Word[][]) => lines.map(phrase).join('\r\n')

/** Icons are often taken for letters. This leaves out what is most likely an icon. */
export function real(lines: (Word & { sure: number })[][]): Word[][] {
  const indic = /[\u0900-\u0dff]/, letters = (t: string) => t.match(/[\p{L}\p{N}\p{M}]/gu)?.length ?? 0
  return lines.map((l) => l.filter((w) => {
    const n = letters(w.text)
    if (!n) return w.sure > 80 && l.length > 1
    if (n <= 2 && w.sure < 60 && !/^\+?\d{2}/.test(w.text)) return false
    // One short Hindi or Marathi "word" on its own or between English words
    return !(n <= 4 && w.sure < 85 && indic.test(w.text) && !l.some((o) => o !== w && indic.test(o.text)))
  }).map(({ text, x, y, w, h }) => ({ text, x, y, w, h }))).filter((l) => l.length)
}

/** The word nearest to a point, as its place in reading order. */
export function nearest(flat: Word[], p: { x: number; y: number }): number {
  let best = 0, least = Infinity
  flat.forEach((w, i) => {
    // Up and down count more than left and right, so that a drag stays on its line.
    const dx = Math.max(w.x - p.x, 0, p.x - w.x - w.w), dy = Math.max(w.y - p.y, 0, p.y - w.y - w.h), d = Math.hypot(dx, dy * 4)
    if (d < least) { least = d; best = i }
  })
  return best
}

/** Rows and cells, guessed from where the words are. */
export function tableOf(lines: Word[][]): string[][] {
  const rows: Word[][] = []
  for (const w of lines.flat().sort((a, b) => a.y + a.h / 2 - b.y - b.h / 2)) {
    const r = rows.at(-1), m = w.y + w.h / 2
    if (r && Math.abs(m - r.reduce((t, x) => t + x.y + x.h / 2, 0) / r.length) < Math.max(w.h, r[0].h) * 0.6) r.push(w); else rows.push([w])
  }
  const cells = rows.map((r) => pieces(r.sort((a, b) => a.x - b.x), 0.9).map((c) => ({ ...around(c), text: phrase(c) })))
  // Columns are where cells lie above each other. A row with one cell is often a title across the table, so it has no say.
  const cols: [number, number][] = []
  for (const c of (cells.some((r) => r.length > 1) ? cells.filter((r) => r.length > 1) : cells).flat().sort((a, b) => a.x - b.x)) {
    const l = cols.at(-1)
    if (l && c.x < l[1]) l[1] = Math.max(l[1], c.x + c.w); else cols.push([c.x, c.x + c.w])
  }
  return cells.map((r) => {
    const out = cols.map(() => '')
    for (const c of r) {
      let at = 0, most = -Infinity
      // Words that run across several columns belong in the first of them.
      cols.forEach(([a, b], i) => { const o = Math.min(c.x + c.w, b) - Math.max(c.x, a); if (o > most && !(most > 0)) { most = o; at = i } })
      out[at] = out[at] ? `${out[at]} ${c.text}` : c.text
    }
    return out
  })
}

/** Bands to read a tall picture in, each `[from, to]` with its own part `[own, until]`. They overlap, so that a line on an edge is whole in one of them. */
export function bands(h: number, tall: number, over: number): { from: number; to: number; own: number; until: number }[] {
  const n = Math.max(1, Math.ceil(h / tall)), step = h / n
  return Array.from({ length: n }, (_, i) => {
    const own = Math.round(i * step), until = Math.round((i + 1) * step)
    return { from: Math.max(0, own - over), to: Math.min(h, until + over), own, until }
  })
}
/** Lines from overlapping bands, top to bottom, without the ones that two bands both have. */
export function oneOfEach(lines: Word[][]): Word[][] {
  const out: Word[][] = [], size = (r: Rect) => r.w * r.h
  for (const l of lines) {
    const r = around(l)
    const twin = out.slice(-60).some((o) => { const q = around(o), w = Math.min(r.x + r.w, q.x + q.w) - Math.max(r.x, q.x), h = Math.min(r.y + r.h, q.y + q.h) - Math.max(r.y, q.y); return w > 0 && h > 0 && w * h > 0.6 * Math.min(size(r), size(q)) })
    if (!twin) out.push(l)
  }
  return out
}

/** Emails, and numbers with eight digits or more: phones, cards, accounts. */
const PRIVATE = [/[\w.+-]+ ?@ ?[\w-]+(?:\.[\w-]+)+/g, /\+?[\d०-९][\d०-९ ()./-]{6,}[\d०-९]/g]
export function secrets(lines: Word[][]): Word[][] {
  const out: Word[][] = []
  for (const l of lines) {
    let text = ''
    const at = l.map((w) => { const a = text.length; text += w.text + ' '; return [a, a + w.text.length] })
    for (const re of PRIVATE) for (const m of text.matchAll(re)) {
      const day = /^[\d०-९]{1,4}[./-][\d०-९]{1,2}[./-][\d०-९]{1,4}$/.test(m[0].trim())
      if (!m[0].includes('@') && (day || m[0].replace(/[^\d०-९]/g, '').length < 8)) continue
      const hit = l.filter((_, i) => at[i][0] < m.index + m[0].length && at[i][1] > m.index)
      if (hit.length) out.push(hit)
    }
  }
  return out
}

/** Solid covers over words. Words next to each other share one. `first` is the first free number. */
export function covers(found: Word[][], first: number, u: number): Shape[] {
  return found.flatMap((x) => pieces(x, 3)).map((w, i) => {
    const r = around(w), p = r.h * 0.2
    return { id: first + i, tool: 'hide', solid: true, style: 'line', color: '#16181D', w: 5 * u, u, text: '', pts: [{ x: r.x - p, y: r.y - p }, { x: r.x + r.w + p, y: r.y + r.h + p }] }
  })
}
/** Lines and text keep a sensible size on both small and very large snips. */
export const unit = (w: number, h: number) => Math.max(0.8, Math.min(4, Math.max(w, h) / 890))

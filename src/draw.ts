/** Everything drawn on a snip. The same code draws the screen and the finished picture, so they always match. */
export type Pt = { x: number; y: number }
export type Tool = 'arrow' | 'box' | 'pen' | 'mark' | 'hide' | 'step' | 'note' | 'spot'
export type ArrowStyle = 'line' | 'curve' | 'block' | 'taper' | 'double' | 'dotted' | 'elbow' | 'dot'
/** Points and sizes are in pixels of the picture. `u` is the size of one screen unit when the shape was made. */
export type Shape = { id: number; tool: Tool; style: ArrowStyle; color: string; w: number; u: number; text: string; pts: Pt[]; /** Covered completely. Blurred digits can sometimes be guessed */ solid?: boolean }
export type Rect = { x: number; y: number; w: number; h: number }
export type Doc = { shapes: Shape[]; crop: Rect | null; back?: import('./backdrop').Back | null }
type Ctx = CanvasRenderingContext2D

export const FONT = '"Inter Variable", "Nirmala UI", "Segoe UI", sans-serif'
export const span = (q: Pt[]): Rect => {
  const xs = q.map((p) => p.x), ys = q.map((p) => p.y), x = Math.min(...xs), y = Math.min(...ys)
  return { x, y, w: Math.max(...xs) - x, h: Math.max(...ys) - y }
}

export function arrow(c: Ctx, style: ArrowStyle, a: Pt, b: Pt, w: number, color: string) {
  const dx = b.x - a.x, dy = b.y - a.y, L = Math.hypot(dx, dy) || 1, t = Math.atan2(dy, dx), H = Math.min(w * 4.6, L * 0.6)
  const P = (p: Pt, t: number, u: number, v: number): [number, number] => [p.x + u * Math.cos(t) - v * Math.sin(t), p.y + u * Math.sin(t) + v * Math.cos(t)]
  const poly = (pts: [number, number][]) => { c.beginPath(); pts.forEach((p) => c.lineTo(...p)); c.closePath(); c.fill() }
  const head = (p: Pt, t: number) => poly([P(p, t, 0, 0), P(p, t, -H, H * 0.5), P(p, t, -H * 0.78, 0), P(p, t, -H, -H * 0.5)])
  const back = (p: Pt, t: number) => P(p, t, -H * 0.7, 0)
  c.save()
  c.strokeStyle = c.fillStyle = color; c.lineWidth = w; c.lineCap = c.lineJoin = 'round'
  if (style === 'block' || style === 'taper') {
    const g = style === 'block' ? w * 1.5 : w * 0.2, k = w * 1.5, h = Math.min(k * 3, L * 0.6)
    poly([P(a, t, 0, g), P(b, t, -h, k), P(b, t, -h, k * 2.2), P(b, t, 0, 0), P(b, t, -h, -k * 2.2), P(b, t, -h, -k), P(a, t, 0, -g)])
  } else {
    c.beginPath()
    if (style === 'double') c.moveTo(...back(a, t + Math.PI)); else c.moveTo(a.x, a.y)
    let end = t
    if (style === 'curve') {
      const q = { x: (a.x + b.x) / 2 + dy * 0.28, y: (a.y + b.y) / 2 - dx * 0.28 }
      end = Math.atan2(b.y - q.y, b.x - q.x)
      c.quadraticCurveTo(q.x, q.y, ...back(b, end))
    } else if (style === 'elbow' && Math.abs(dy) > H) {
      end = dy > 0 ? Math.PI / 2 : -Math.PI / 2
      c.lineTo(b.x, a.y); c.lineTo(...back(b, end))
    } else c.lineTo(...back(b, t))
    if (style === 'dotted') c.setLineDash([0.1, w * 2.2])
    c.stroke()
    head(b, end)
    if (style === 'double') head(a, t + Math.PI)
    if (style === 'dot') { c.beginPath(); c.arc(a.x, a.y, w * 1.5, 0, 7); c.fill() }
  }
  c.restore()
}

/** Splits a note into lines, with its box size. */
export function noteBox(c: Ctx, s: Shape) {
  const u = s.u, size = 15 * u, max = 220 * u
  c.save()
  c.font = `600 ${size}px ${FONT}`
  const lines: string[] = []
  for (const para of (s.text || 'Type here').split('\n')) {
    let line = ''
    for (const word of para.split(/(?<=\s)/)) {
      if (c.measureText((line + word).trimEnd()).width <= max) { line += word; continue }
      if (line) lines.push(line.trimEnd())
      line = word
      while (c.measureText(line.trimEnd()).width > max) {
        const ch = [...line]
        let n = ch.length - 1
        while (n > 1 && c.measureText(ch.slice(0, n).join('')).width > max) n--
        lines.push(ch.slice(0, n).join(''))
        line = ch.slice(n).join('')
      }
    }
    lines.push(line.trimEnd())
  }
  const width = Math.max(...lines.map((l) => c.measureText(l).width))
  c.restore()
  return { lines, size, font: `600 ${size}px ${FONT}`, w: width + 28 * u, h: lines.length * 21 * u + 20 * u }
}

/** Replaces the area with large, averaged squares taken from the untouched picture. The details are gone, not covered. */
function hide(c: Ctx, base: CanvasImageSource, r: Rect, u: number, iw: number, ih: number) {
  const x0 = Math.max(0, Math.floor(r.x)), y0 = Math.max(0, Math.floor(r.y))
  const w = Math.min(iw, Math.ceil(r.x + r.w)) - x0, h = Math.min(ih, Math.ceil(r.y + r.h)) - y0
  if (w < 1 || h < 1) return
  const size = Math.max(14 * u, Math.min(w, h) / 3), nx = Math.max(1, Math.round(w / size)), ny = Math.max(1, Math.round(h / size))
  // Halving step by step really averages all pixels. One big jump would skip most of them.
  let src: CanvasImageSource = base, sx = x0, sy = y0, sw = w, sh = h
  for (;;) {
    const tw = Math.max(nx, Math.ceil(sw / 2)), th = Math.max(ny, Math.ceil(sh / 2))
    const t = document.createElement('canvas')
    t.width = tw; t.height = th
    const g = t.getContext('2d')!
    g.drawImage(src, sx, sy, sw, sh, 0, 0, tw, th)
    src = t; sx = sy = 0; sw = tw; sh = th
    if (tw === nx && th === ny) break
  }
  c.save()
  c.imageSmoothingEnabled = false
  c.drawImage(src, 0, 0, nx, ny, x0, y0, w, h)
  c.restore()
}

export function draw(c: Ctx, base: CanvasImageSource, iw: number, ih: number, shapes: Shape[], skip?: number | null) {
  c.drawImage(base, 0, 0, iw, ih)
  let n = 0
  for (const s of shapes) {
    if (s.id === skip) continue
    const a = s.pts[0], b = s.pts[s.pts.length - 1], r = span([a, b])
    c.save()
    c.strokeStyle = c.fillStyle = s.color; c.lineWidth = s.w; c.lineCap = c.lineJoin = 'round'
    if (s.tool === 'arrow') arrow(c, s.style, a, b, s.w, s.color)
    else if (s.tool === 'box') c.strokeRect(r.x, r.y, r.w, r.h)
    else if (s.tool === 'mark') { c.globalCompositeOperation = 'multiply'; c.fillStyle = '#FFE14D'; c.fillRect(r.x, r.y, r.w, r.h) }
    else if (s.tool === 'spot') { c.beginPath(); c.arc(a.x, a.y, 22 * s.u, 0, 7); c.globalAlpha = 0.16; c.fill(); c.globalAlpha = 1; c.lineWidth = 4 * s.u; c.stroke() } // the same ring as `spot` in `guide.rs`
    else if (s.tool === 'hide' && s.solid) { c.fillStyle = '#23262e'; c.beginPath(); c.roundRect(r.x, r.y, r.w, r.h, Math.min(r.h / 5, 6 * s.u)); c.fill() }
    else if (s.tool === 'hide') hide(c, base, r, s.u, iw, ih)
    else if (s.tool === 'pen') {
      c.beginPath(); c.moveTo(a.x, a.y)
      for (let i = 1; i < s.pts.length - 1; i++) { const p = s.pts[i], q = s.pts[i + 1]; c.quadraticCurveTo(p.x, p.y, (p.x + q.x) / 2, (p.y + q.y) / 2) }
      c.lineTo(b.x, b.y); c.stroke()
    } else if (s.tool === 'step') {
      c.beginPath(); c.arc(a.x, a.y, 19 * s.u, 0, 7); c.fill()
      c.fillStyle = '#fff'; c.font = `700 ${18 * s.u}px ${FONT}`; c.textAlign = 'center'; c.textBaseline = 'middle'
      c.fillText(String(++n), a.x, a.y + s.u)
    } else {
      const m = noteBox(c, s)
      c.beginPath(); c.roundRect(a.x, a.y, m.w, m.h, 11 * s.u); c.fill()
      c.fillStyle = '#fff'; c.font = m.font; c.textBaseline = 'middle'
      m.lines.forEach((l, i) => c.fillText(l, a.x + 14 * s.u, a.y + (10 + 21 * (i + 0.5)) * s.u))
    }
    c.restore()
  }
}

export function bounds(c: Ctx, s: Shape): Rect {
  const a = s.pts[0], g = 8 * s.u
  if (s.tool === 'step' || s.tool === 'spot') return { x: a.x - 23 * s.u, y: a.y - 23 * s.u, w: 46 * s.u, h: 46 * s.u }
  if (s.tool === 'note') { const m = noteBox(c, s); return { x: a.x - g / 2, y: a.y - g / 2, w: m.w + g, h: m.h + g } }
  const r = span(s.pts)
  return { x: r.x - g, y: r.y - g, w: r.w + 2 * g, h: r.h + 2 * g }
}

/** How far a point is from the shape. Zero when it is on it. */
export function distance(c: Ctx, s: Shape, p: Pt): number {
  const seg = (a: Pt, b: Pt) => {
    const dx = b.x - a.x, dy = b.y - a.y, t = Math.max(0, Math.min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / (dx * dx + dy * dy || 1)))
    return Math.hypot(a.x + t * dx - p.x, a.y + t * dy - p.y)
  }
  const line = (q: Pt[]) => Math.max(0, Math.min(...q.slice(1).map((b, i) => seg(q[i], b))) - s.w / 2)
  const a = s.pts[0], b = s.pts[s.pts.length - 1]
  if (s.tool === 'pen') return line(s.pts)
  if (s.tool === 'box') return line([a, { x: b.x, y: a.y }, b, { x: a.x, y: b.y }, a])
  if (s.tool === 'arrow') {
    if (s.style === 'elbow') return line([a, { x: b.x, y: a.y }, b])
    if (s.style !== 'curve') return line([a, b])
    const q = { x: (a.x + b.x) / 2 + (b.y - a.y) * 0.28, y: (a.y + b.y) / 2 - (b.x - a.x) * 0.28 }
    return line(Array.from({ length: 13 }, (_, i) => { const t = i / 12, o = 1 - t; return { x: o * o * a.x + 2 * o * t * q.x + t * t * b.x, y: o * o * a.y + 2 * o * t * q.y + t * t * b.y } }))
  }
  const r = bounds(c, s)
  return p.x >= r.x && p.x <= r.x + r.w && p.y >= r.y && p.y <= r.y + r.h ? 0 : Infinity
}

import type { Rect } from './draw'

/** What is around the picture. `pad` is a part of its longer side. */
export type Back = { fill: string; pad: number; round: boolean; shadow: boolean; shape: Shape }
export type Shape = 'auto' | '1:1' | '4:5' | '16:9' | '9:16'
export const SHAPES: [Shape, string][] = [['auto', 'Fit the picture'], ['1:1', 'Square'], ['4:5', 'Instagram post'], ['16:9', 'Wide'], ['9:16', 'Story']]
/** Name, then two colors that flow into each other. */
export const FILLS: [string, string, string][] = [['Navy', '#0b2a6b', '#071d49'], ['Sunrise', '#ffb36b', '#ff6a13'], ['Sky', '#8ecbff', '#3d7bf0'], ['Mint', '#a8ecd0', '#2fa67c'], ['Plum', '#c79bff', '#6a3fd0'], ['Rose', '#ffc1cf', '#e8547a'], ['Sand', '#f6ecdc', '#e2cfb0'], ['Gray', '#f1f2f5', '#d5d8e0'], ['White', '#ffffff', '#ffffff']]
export const PLAIN: Back = { fill: 'Navy', pad: 0.07, round: true, shadow: true, shape: 'auto' }

const colors = (b: Back) => FILLS.find((f) => f[0] === b.fill) ?? FILLS[0]
export const css = (fill: string) => { const f = FILLS.find((x) => x[0] === fill)!; return `linear-gradient(135deg, ${f[1]}, ${f[2]})` }

/** Where everything goes, in pixels of the picture. */
export function layout(b: Back, w: number, h: number): { w: number; h: number; x: number; y: number; r: number } {
  const p = Math.round(Math.max(w, h) * b.pad)
  let W = w + 2 * p, H = h + 2 * p
  if (b.shape !== 'auto') {
    const [a, c] = b.shape.split(':').map(Number), k = a / c
    if (W / H < k) W = Math.round(H * k); else H = Math.round(W / k)
  }
  return { w: W, h: H, x: Math.round((W - w) / 2), y: Math.round((H - h) / 2), r: b.round ? Math.min(Math.max(w, h) * 0.014 + 4, Math.min(w, h) / 4) : 0 }
}

/** `k` is the scale of the canvas. `part` is the part of the picture that is shown. */
export function behind(c: CanvasRenderingContext2D, b: Back, part: Rect, k: number) {
  const l = layout(b, part.w, part.h), f = colors(b)
  c.save()
  c.setTransform(k, 0, 0, k, 0, 0)
  // The same direction as `linear-gradient(135deg)`
  const half = (l.w + l.h) / 4, g = c.createLinearGradient(l.w / 2 - half, l.h / 2 - half, l.w / 2 + half, l.h / 2 + half)
  g.addColorStop(0, f[1]); g.addColorStop(1, f[2])
  c.fillStyle = g; c.fillRect(0, 0, l.w, l.h)
  if (b.shadow) {
    const s = Math.max(part.w, part.h) * 0.03
    c.shadowColor = 'rgb(10 14 26 / .38)'; c.shadowBlur = s * 1.6 * k; c.shadowOffsetY = s * 0.5 * k
    c.fillStyle = '#fff'; c.beginPath(); c.roundRect(l.x, l.y, part.w, part.h, l.r); c.fill()
  }
  c.restore()
}

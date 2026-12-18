import { blob, load, pic, type Guide } from './api'

export type FileKind = 'pdf' | 'docx' | 'pptx' | 'html'
export type Pics = Record<number, HTMLImageElement>
type Ctx = CanvasRenderingContext2D
const FONT = '"Inter Variable", "Nirmala UI", "Segoe UI", "Noto Sans Devanagari", sans-serif'
const INK = '#16181D', SOFT = '#5C616B', NAVY = '#071D49', LINE = '#DADCE2'
const NAME = (g: Guide) => g.title.trim() || 'Untitled guide'

export async function pictures(g: Guide, revs: Record<number, number>): Promise<Pics> {
  await document.fonts.load('600 15px "Inter Variable"')
  return Object.fromEntries(await Promise.all(g.steps.filter((s) => s.item).map(async (s) => [s.item!, await load(pic(`item/${s.item}/view?${revs[s.item!] ?? 0}`))])))
}
const canvas = (w: number, h: number) => { const c = document.createElement('canvas'); c.width = w; c.height = h; return c }
const bytes = async (b: Blob) => new Uint8Array(await b.arrayBuffer())
function copyOf(i: HTMLImageElement) { const c = canvas(i.naturalWidth, i.naturalHeight); c.getContext('2d')!.drawImage(i, 0, 0); return c }

/** Breaks text into lines that fit. The browser shapes the text, so Marathi and Hindi come out right. */
function wrap(c: Ctx, text: string, max: number): string[] {
  const out: string[] = []
  for (const para of text.trim().split('\n')) {
    let line = ''
    for (const word of para.split(/(?<=\s)/)) {
      if (c.measureText((line + word).trimEnd()).width <= max) { line += word; continue }
      if (line) out.push(line.trimEnd())
      line = word
      while (c.measureText(line.trimEnd()).width > max && [...line].length > 1) {
        const ch = [...line]
        let n = ch.length - 1
        while (n > 1 && c.measureText(ch.slice(0, n).join('')).width > max) n--
        out.push(ch.slice(0, n).join('')); line = ch.slice(n).join('')
      }
    }
    out.push(line.trimEnd())
  }
  return out
}
function badge(c: Ctx, n: number, x: number, y: number, r: number) {
  c.fillStyle = NAVY; c.beginPath(); c.arc(x, y, r, 0, 7); c.fill()
  c.fillStyle = '#fff'; c.font = `700 ${r}px ${FONT}`; c.textAlign = 'center'; c.textBaseline = 'middle'
  c.fillText(String(n), x, y + r * 0.05)
  c.textAlign = 'left'; c.textBaseline = 'alphabetic'
}
function fit(i: HTMLImageElement, w: number, h: number, grow = 1) {
  const k = Math.min(w / i.naturalWidth, h / i.naturalHeight, grow)
  return { w: i.naturalWidth * k, h: i.naturalHeight * k }
}
function frame(c: Ctx, i: HTMLImageElement, x: number, y: number, w: number, h: number) {
  c.imageSmoothingQuality = 'high'
  c.drawImage(i, x, y, w, h)
  c.strokeStyle = LINE; c.lineWidth = 2; c.strokeRect(x, y, w, h)
}

/** One slide on a 1600 × 900 canvas. Slide 0 is the title. */
export function drawSlide(c: Ctx, g: Guide, at: number, pics: Pics) {
  c.fillStyle = '#fff'; c.fillRect(0, 0, 1600, 900)
  const text = (t: string, font: string, color: string, x: number, y: number, max: number, step: number, lines: number) => {
    c.font = font; c.fillStyle = color
    const l = wrap(c, t, max).slice(0, lines)
    l.forEach((s, i) => c.fillText(s, x, y + i * step))
    return t.trim() ? y + l.length * step : y
  }
  if (!at) {
    c.fillStyle = NAVY; c.fillRect(0, 0, 1600, 900)
    const y = text(NAME(g), `700 84px ${FONT}`, '#fff', 120, 400, 1360, 100, 3)
    text(g.intro, `400 36px ${FONT}`, '#C9D2E5', 120, y + 10, 1200, 52, 5)
    return
  }
  const s = g.steps[at - 1], img = s?.item ? pics[s.item] : null
  if (!s) return
  badge(c, at, 108, 92, 32)
  const y = text(s.title || `Step ${at}`, `700 44px ${FONT}`, INK, 166, 108, 1340, 54, 2)
  if (!img) { text(s.text, `400 36px ${FONT}`, SOFT, 166, y + 30, 1270, 52, 13); return }
  const side = s.text.trim() ? 430 : 0
  if (side) text(s.text, `400 28px ${FONT}`, SOFT, 80, y + 60, side - 40, 42, 15)
  const room = { x: 80 + side, y: y + 20, w: 1440 - side, h: 830 - y }, f = fit(img, room.w, room.h, 2)
  frame(c, img, room.x + (room.w - f.w) / 2, room.y + (room.h - f.h) / 2, f.w, f.h)
}

/** A4 pages at 200 dots an inch. */
export function pages(g: Guide, pics: Pics): HTMLCanvasElement[] {
  const W = 1654, H = 2339, M = 150, out: HTMLCanvasElement[] = []
  let c!: Ctx, y = 0
  const page = () => { const p = canvas(W, H); c = p.getContext('2d')!; c.fillStyle = '#fff'; c.fillRect(0, 0, W, H); out.push(p); y = M }
  const text = (t: string, font: string, color: string, x: number, step: number) => {
    if (!t.trim()) return
    c.font = font
    for (const l of wrap(c, t, W - M - x)) {
      if (y + step > H - M) page()
      c.font = font; c.fillStyle = color
      c.fillText(l, x, y + step * 0.75); y += step
    }
  }
  page()
  text(NAME(g), `700 64px ${FONT}`, INK, M, 82)
  if (g.intro.trim()) { y += 12; text(g.intro, `400 32px ${FONT}`, SOFT, M, 48) }
  y += 50
  const X = M + 80
  g.steps.forEach((s, i) => {
    const img = s.item ? pics[s.item] : null, f = img && fit(img, W - M - X, 1150, 1.6)
    c.font = `600 38px ${FONT}`
    let need = wrap(c, s.title || `Step ${i + 1}`, W - M - X).length * 54
    c.font = `400 32px ${FONT}`
    if (s.text.trim()) need += wrap(c, s.text, W - M - X).length * 48 + 8
    // A step and its picture stay together when they can.
    if (y + Math.min(need + (f ? f.h + 24 : 0), H - 2 * M) > H - M) page()
    badge(c, i + 1, M + 26, y + 27, 26)
    text(s.title || `Step ${i + 1}`, `600 38px ${FONT}`, INK, X, 54)
    if (s.text.trim()) { y += 8; text(s.text, `400 32px ${FONT}`, SOFT, X, 48) }
    if (img && f) {
      y += 24
      if (y + f.h > H - M) page()
      frame(c, img, X, y, f.w, f.h); y += f.h
    }
    y += 64
  })
  out.forEach((p, i) => {
    const c = p.getContext('2d')!
    c.font = `400 24px ${FONT}`; c.fillStyle = SOFT; c.textAlign = 'right'
    c.fillText(`${i + 1} / ${out.length}`, W - M, H - 80)
  })
  return out
}

async function pdf(g: Guide, pics: Pics): Promise<Uint8Array> {
  const enc = new TextEncoder(), parts: Uint8Array[] = [], at: number[] = []
  let size = 0
  const put = (v: string | Uint8Array) => { const b = typeof v === 'string' ? enc.encode(v) : v; parts.push(b); size += b.length }
  const obj = (n: number, ...v: (string | Uint8Array)[]) => { at[n] = size; put(`${n} 0 obj\n`); v.forEach(put); put('\nendobj\n') }
  const all = pages(g, pics), hex = 'FEFF' + [...Array(NAME(g).length).keys()].map((i) => NAME(g).charCodeAt(i).toString(16).padStart(4, '0')).join('')
  put('%PDF-1.4\n')
  obj(1, '<</Type/Catalog/Pages 2 0 R>>')
  obj(2, `<</Type/Pages/Count ${all.length}/Kids[${all.map((_, i) => `${4 + i * 3} 0 R`).join(' ')}]>>`)
  obj(3, `<</Title<${hex}>/Producer(Ovisha Snip)>>`)
  for (const [i, p] of all.entries()) {
    const n = 4 + i * 3, jpg = await bytes(await blob(p, 'image/jpeg', 0.92)), draw = 'q 595 0 0 842 0 0 cm /I Do Q'
    obj(n, `<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</XObject<</I ${n + 1} 0 R>>>>/Contents ${n + 2} 0 R>>`)
    obj(n + 1, `<</Type/XObject/Subtype/Image/Width ${p.width}/Height ${p.height}/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode/Length ${jpg.length}>>stream\n`, jpg, '\nendstream')
    obj(n + 2, `<</Length ${draw.length}>>stream\n${draw}\nendstream`)
  }
  const x = size
  put(`xref\n0 ${at.length}\n0000000000 65535 f \n${at.slice(1).map((o) => `${String(o).padStart(10, '0')} 00000 n \n`).join('')}trailer\n<</Size ${at.length}/Root 1 0 R/Info 3 0 R>>\nstartxref\n${x}\n%%EOF`)
  return bytes(new Blob(parts as BlobPart[]))
}

async function docx(g: Guide, pics: Pics): Promise<Uint8Array> {
  const { Document, ImageRun, Packer, Paragraph, TextRun, HeadingLevel } = await import('docx')
  const font = { ascii: 'Segoe UI', hAnsi: 'Segoe UI', cs: 'Nirmala UI', eastAsia: 'Segoe UI' }
  const runs = (t: string, o: object) => t.split('\n').map((x, i) => new TextRun({ text: x, break: i ? 1 : 0, font, ...o }))
  const body = [new Paragraph({ heading: HeadingLevel.TITLE, spacing: { after: 160 }, children: runs(NAME(g), { size: 52, sizeComplexScript: 52, bold: true, boldComplexScript: true, color: '16181D' }) })]
  if (g.intro.trim()) body.push(new Paragraph({ spacing: { after: 320 }, children: runs(g.intro.trim(), { size: 24, sizeComplexScript: 24, color: '5C616B' }) }))
  for (const [i, s] of g.steps.entries()) {
    const img = s.item ? pics[s.item] : null
    body.push(new Paragraph({ heading: HeadingLevel.HEADING_2, keepNext: !!(img || s.text.trim()), spacing: { before: 320, after: 80 }, children: runs(`${i + 1}. ${s.title.trim() || `Step ${i + 1}`}`, { size: 28, sizeComplexScript: 28, bold: true, boldComplexScript: true, color: '071D49' }) }))
    if (s.text.trim()) body.push(new Paragraph({ keepNext: !!img, spacing: { after: 120 }, children: runs(s.text.trim(), { size: 22, sizeComplexScript: 22, color: '16181D' }) }))
    if (img) { const f = fit(img, 600, 620); body.push(new Paragraph({ spacing: { after: 160 }, children: [new ImageRun({ type: 'png', data: await bytes(await blob(copyOf(img))), transformation: { width: Math.round(f.w), height: Math.round(f.h) }, altText: { name: `Step ${i + 1}`, title: `Step ${i + 1}`, description: s.title || `Step ${i + 1}` } })] })) }
  }
  return bytes(await Packer.toBlob(new Document({ title: NAME(g), creator: 'Ovisha Snip', sections: [{ properties: { page: { size: { width: 11906, height: 16838 }, margin: { top: 1200, bottom: 1200, left: 1300, right: 1300 } } }, children: body }] })))
}

async function pptx(g: Guide, pics: Pics): Promise<Uint8Array> {
  const P = (await import('pptxgenjs')).default, d = new P()
  d.layout = 'LAYOUT_WIDE'; d.title = NAME(g) // 13.33 × 7.5 inches
  const fontFace = /[\u0900-\u0DFF]/.test(JSON.stringify(g)) ? 'Nirmala UI' : 'Segoe UI'
  const first = d.addSlide()
  first.background = { color: '071D49' }
  first.addText(NAME(g), { x: 1, y: 1.6, w: 11.3, h: 2.2, fontFace, fontSize: 44, bold: true, color: 'FFFFFF', valign: 'bottom', fit: 'shrink' })
  if (g.intro.trim()) first.addText(g.intro.trim(), { x: 1, y: 4, w: 10.5, h: 2.2, fontFace, fontSize: 20, color: 'C9D2E5', valign: 'top', fit: 'shrink' })
  g.steps.forEach((s, i) => {
    const p = d.addSlide(), img = s.item ? pics[s.item] : null, text = s.text.trim()
    p.addText(String(i + 1), { shape: d.ShapeType.ellipse, x: 0.6, y: 0.48, w: 0.56, h: 0.56, margin: 0, fontFace, fontSize: 17, bold: true, color: 'FFFFFF', fill: { color: '071D49' }, align: 'center', valign: 'middle' })
    p.addText(s.title.trim() || `Step ${i + 1}`, { x: 1.35, y: 0.35, w: 11.3, h: 0.82, margin: 0, fontFace, fontSize: 26, bold: true, color: '16181D', valign: 'middle', fit: 'shrink' })
    const side = img && text ? 3.6 : 0
    if (text) p.addText(text, { x: img ? 0.6 : 1.35, y: 1.45, w: img ? 3.3 : 10.8, h: 5.5, margin: 0, fontFace, fontSize: img ? 16 : 20, color: '5C616B', valign: 'top', fit: 'shrink' })
    if (img) {
      const w = 12.1 - side, h = 5.6, f = fit(img, w * 96, h * 96, 2), iw = f.w / 96, ih = f.h / 96
      p.addImage({ data: copyOf(img).toDataURL('image/png'), x: 0.6 + side + (w - iw) / 2, y: 1.4 + (h - ih) / 2, w: iw, h: ih, altText: s.title || `Step ${i + 1}` })
    }
  })
  return new Uint8Array(await d.write({ outputType: 'arraybuffer' }) as ArrayBuffer)
}

const esc = (t: string) => t.trim().replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]!).replace(/\n/g, '<br>')
/** `part` leaves out the page around it, for pasting. Word and email only follow styles on the elements themselves. */
export function makeHtml(g: Guide, pics: Pics, part?: boolean): string {
  const body = `<h1 style="font-size:28px;margin:0 0 8px">${esc(NAME(g))}</h1>${g.intro.trim() ? `<p style="color:#5c616b;margin:0 0 24px">${esc(g.intro)}</p>` : ''}` + g.steps.map((s, i) => {
    const img = s.item ? pics[s.item] : null, w = img && Math.round(fit(img, 640, 720).w)
    return `<h2 style="font-size:18px;margin:28px 0 6px">${i + 1}. ${esc(s.title) || `Step ${i + 1}`}</h2>${s.text.trim() ? `<p style="margin:0 0 12px">${esc(s.text)}</p>` : ''}${img ? `<p style="margin:0"><img src="${copyOf(img).toDataURL('image/png')}" width="${w}" alt="${esc(s.title)}" style="max-width:100%;height:auto;border:1px solid #dadce2"></p>` : ''}`
  }).join('')
  return part ? body : `<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>${esc(NAME(g))}</title></head><body style="font:16px/1.6 'Segoe UI','Nirmala UI',system-ui,sans-serif;color:#16181d;max-width:720px;margin:0 auto;padding:48px 24px">${body}</body></html>`
}
export const plain = (g: Guide) => [NAME(g), g.intro.trim(), ...g.steps.map((s, i) => `${i + 1}. ${[s.title.trim(), s.text.trim()].filter(Boolean).join('\n')}`)].filter(Boolean).join('\n\n')

export const makeFile = async (k: FileKind, g: Guide, p: Pics) => k === 'pdf' ? pdf(g, p) : k === 'docx' ? docx(g, p) : k === 'pptx' ? pptx(g, p) : new TextEncoder().encode(makeHtml(g, p))

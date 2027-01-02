import type { Worker } from 'tesseract.js'
import worker from 'tesseract.js/dist/worker.min.js?url'
import core from 'tesseract.js-core/tesseract-core-simd-lstm.wasm.js?url'
import eng from '@tesseract.js-data/eng/4.0.0_best_int/eng.traineddata.gz?url'
import hin from '@tesseract.js-data/hin/4.0.0_best_int/hin.traineddata.gz?url'
import mar from '@tesseract.js-data/mar/4.0.0_best_int/mar.traineddata.gz?url'
import { blob, call, load, pic, type Settings } from './api'
import { draw, type Doc } from './draw'
import { around, bands, covers, oneOfEach, real, secrets, textOf, unit, type Word } from './words'

// Reads text in pictures with Tesseract. Everything happens inside the app, also without internet.
const BUILT_IN: Record<string, string> = { eng, hin, mar }
let ready: { key: string; worker: Promise<Worker> } | null = null
let rest = 0
/** Pictures that are being read right now */
let busy = 0

function close() {
  ready?.worker.then((w) => w.terminate(), () => {})
  ready = null
}

async function open(codes: string[]) {
  const { createWorker, OEM, PSM } = await import('tesseract.js')
  const urls: string[] = []
  const url = (parts: BlobPart[], type = '') => { const u = URL.createObjectURL(new Blob(parts, { type })); urls.push(u); return u }
  const files = Object.fromEntries(await Promise.all(codes.map(async (code) => [code, url([BUILT_IN[code] ? await (await fetch(BUILT_IN[code])).arrayBuffer() : await call<ArrayBuffer>('language', { code })])])))
  // One file with everything in it, because a worker cannot load files of the app in every browser.
  const here = `{ const files = ${JSON.stringify(files)}, get = self.fetch; self.fetch = (u) => get(files[String(u).match(/(\\w+)\\.traineddata/)?.[1]] ?? u) }\n`
  const [a, b] = await Promise.all([core, worker].map(async (u) => (await fetch(u)).text()))
  const all = url([here, a, '\n;', b], 'text/javascript')
  const w = await new Promise<Worker>((ok, no) => {
    setTimeout(() => no('it took too long'), 30000)
    createWorker(codes, OEM.LSTM_ONLY, { workerPath: all, workerBlobURL: false, langPath: 'https://language.invalid', cacheMethod: 'none', errorHandler: no }).then(ok, no)
  }).finally(() => urls.forEach((u) => URL.revokeObjectURL(u)))
  await w.setParameters({ tessedit_pageseg_mode: PSM.SPARSE_TEXT })
  return w
}

async function lines(img: HTMLImageElement | ImageBitmap): Promise<Word[][]> {
  const { settings } = await call<{ settings: Settings }>('get_settings'), key = settings.languages.join('+')
  if (ready?.key !== key) { close(); ready = { key, worker: open(settings.languages) } }
  let w: Worker
  try { w = await ready!.worker } catch (e) { ready = null; throw typeof e === 'string' && e.startsWith('A language') ? e : `The text reader could not start: ${e}` }
  const iw = img.width, ih = img.height
  // A long scrolling capture is read in parts. Made small enough to read at once, its letters would be too small.
  const tall = Math.max(800, Math.min(3000, 2.6e6 / iw)), out: Word[][] = []
  for (const b of ih > tall * 1.5 ? bands(ih, tall, 90) : [{ from: 0, to: ih, own: -Infinity, until: Infinity }]) {
    const h = b.to - b.from
    // Small letters are read better when they are larger.
    const up = Math.min(2, Math.sqrt(9e6 / (iw * h)), 5000 / Math.max(iw, h))
    const c = document.createElement('canvas'), g = c.getContext('2d')!
    c.width = Math.round(iw * up); c.height = Math.round(h * up)
    g.imageSmoothingQuality = 'high'
    g.drawImage(img, 0, b.from, iw, h, 0, 0, c.width, c.height)
    const { data } = await w.recognize(c, {}, { blocks: true, text: false })
    const found = real((data.blocks ?? []).flatMap((b) => b.paragraphs).flatMap((p) => p.lines).map((l) => l.words.map((x) => ({ text: x.text, sure: x.confidence, x: x.bbox.x0 / up, y: b.from + x.bbox.y0 / up, w: (x.bbox.x1 - x.bbox.x0) / up, h: (x.bbox.y1 - x.bbox.y0) / up }))))
    // A little more than its own part, because both parts may place the same line a bit differently.
    out.push(...found.filter((l) => { const r = around(l), m = r.y + r.h / 2; return m >= b.own - 6 && m < b.until + 6 }))
  }
  return oneOfEach(out)
}

/** Lines of words, with their places in the picture. `keep` is how long the reader stays ready for the next one. */
export async function read(img: HTMLImageElement | ImageBitmap, keep = 120000) {
  clearTimeout(rest); busy++
  // The reader needs a lot of memory, so it goes away when nobody uses it.
  try { return await lines(img) } finally { clearTimeout(rest); if (!--busy) rest = window.setTimeout(close, keep) }
}

/** "Copy text" from the screen: the Rust side has the picture and wants the text. */
export async function readJob() {
  try {
    const img = await createImageBitmap(new Blob([await call<ArrayBuffer>('text_job')], { type: 'image/png' }))
    await call('text_done', { text: textOf(await read(img)), error: '' })
  } catch (e) { await call('text_done', { text: '', error: String(e) }).catch(() => {}) }
}

/** The Rust side waits with copying a new snip until phone numbers and emails in it are covered. */
export async function coverJob(no: number) {
  const tell = (places: number, body = new Uint8Array(), error = '') => call('cover_done', body, { headers: { 'x-no': String(no), 'x-places': String(places), 'x-error': error } })
  try {
    const img = await createImageBitmap(new Blob([await call<ArrayBuffer>('cover_job', { no })], { type: 'image/png' }))
    const shapes = covers(secrets(await read(img)), 1, unit(img.width, img.height))
    if (!shapes.length) return await tell(0)
    const c = document.createElement('canvas'), doc: Doc = { shapes, crop: null }
    c.width = img.width; c.height = img.height
    draw(c.getContext('2d')!, img, img.width, img.height, shapes)
    await tell(shapes.length, await packed(doc, await blob(c)))
  } catch (e) { console.error('cover', e); await tell(0, undefined, 'the text could not be read').catch(() => {}) }
}

/** Shapes and the finished picture in one body, as `save_markup` and `cover_done` want them. */
export async function packed(doc: Doc, png: Blob) {
  const json = new TextEncoder().encode(JSON.stringify(doc)), body = new Uint8Array(4 + json.length + png.size)
  new DataView(body.buffer).setUint32(0, json.length, true)
  body.set(json, 4); body.set(new Uint8Array(await png.arrayBuffer()), 4 + json.length)
  return body
}

let looking = false
/** Looks for text in pictures that nobody looked at yet, one at a time, so that search finds it. */
export async function readNew() {
  if (looking) return
  looking = true
  try {
    for (let id; (id = await call<number | null>('next_unread')) != null;) {
      let text = ''
      // With what was covered or blurred in mark up, because that should not be found.
      try { text = textOf(await read(await load(pic(`item/${id}/view`)), 10000)) } catch (e) { if (String(e).includes('reader') || String(e).startsWith('A language')) return; console.error('read', e) }
      await call('set_found', { id, text })
      // Nobody waits for this, so the processor gets a rest between two pictures.
      await new Promise((ok) => setTimeout(ok, 1500))
    }
  } catch (e) { console.error('read', e) } finally { looking = false }
}

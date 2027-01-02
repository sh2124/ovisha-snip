import { useCallback, useEffect, useLayoutEffect, useRef, useState, type PointerEvent } from 'react'
import { blob, call, pic } from './api'
import { arrow, bounds, distance, draw, FONT, noteBox, span, type ArrowStyle, type Doc, type Pt, type Shape, type Tool } from './draw'
import { languageName, tr } from './lang'
import { Icon, type IconName } from './Icon'
import type { TabProps } from './Tabs'
import { Menu } from './Menu'
import { packed, read } from './read'
import { behind, css, FILLS, layout, PLAIN, SHAPES, type Back } from './backdrop'
import { around, covers, nearest, pieces, secrets, tableOf, textOf, unit, visible, type Word } from './words'

type Pick = Tool | 'select' | 'crop' | 'read' | 'back'
const TOOLS: [Pick, string, IconName][] = [['select', 'Select', 'cursor'], ['crop', 'Crop', 'crop'], ['arrow', 'Arrow', 'arrow'], ['box', 'Box', 'box'], ['pen', 'Pen', 'pen'], ['mark', 'Highlight', 'mark'], ['note', 'Note', 'note'], ['step', 'Number', 'step'], ['hide', 'Blur', 'hide'], ['read', 'Text in the picture', 'read'], ['back', 'Background', 'back2']]
const KEYS: Record<string, Pick> = { v: 'select', c: 'crop', a: 'arrow', b: 'box', p: 'pen', h: 'mark', n: 'note', m: 'step', x: 'hide', t: 'read', g: 'back' }
const keyOf = (t: Pick) => Object.keys(KEYS).find((k) => KEYS[k] === t)!.toUpperCase()
const STYLES: [ArrowStyle, string][] = [['line', 'Simple'], ['curve', 'Curved'], ['block', 'Block'], ['taper', 'Tapered'], ['double', 'Two-way'], ['dotted', 'Dotted'], ['elbow', 'Corner'], ['dot', 'Pointer']]
const COLORS: [string, string][] = [['Red', '#D4320C'], ['Blue', '#1F5FA8'], ['Navy', '#071D49'], ['Green', '#1B7A4B'], ['Black', '#16181D']]
const EMPTY: Doc = { shapes: [], crop: null }
/** Languages offered for Translate, which opens Google Translate in the browser. */
const TRANSLATE: [string, string][] = [['en', 'English'], ['mr', 'Marathi'], ['hi', 'Hindi'], ['gu', 'Gujarati'], ['kn', 'Kannada'], ['ta', 'Tamil'], ['te', 'Telugu'], ['ml', 'Malayalam'], ['bn', 'Bengali'], ['pa', 'Punjabi'], ['ur', 'Urdu'], ['ar', 'Arabic'], ['es', 'Spanish'], ['fr', 'French'], ['de', 'German'], ['zh-CN', 'Chinese'], ['ja', 'Japanese'], ['ru', 'Russian']]

function StylePreview({ style }: { style: ArrowStyle }) {
  const ref = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    const c = ref.current!.getContext('2d')!
    c.setTransform(3, 0, 0, 3, 0, 0); c.clearRect(0, 0, 80, 40)
    const e = style === 'elbow'
    arrow(c, style, { x: 12, y: e ? 7 : 28 }, { x: 68, y: e ? 36 : 12 }, 3, getComputedStyle(ref.current!).color)
  }, [style])
  return <canvas ref={ref} width={240} height={120} />
}

export function Editor({ id, active, leaving }: TabProps) {
  const [img, setImg] = useState<HTMLImageElement | null>(null)
  const [doc, setDoc] = useState<Doc>(EMPTY)
  const [past, setPast] = useState<Doc[]>([])
  const [next, setNext] = useState<Doc[]>([])
  const [tool, setTool] = useState<Pick>('arrow')
  const [look, setLook] = useState({ style: 'curve' as ArrowStyle, color: '#D4320C', w: 5 })
  const [sel, setSel] = useState<number | null>(null)
  const [live, setLive] = useState<Shape | null>(null)
  const [cropping, setCropping] = useState<Pt[] | null>(null)
  const [status, setStatus] = useState('')
  /** The note that is being typed, right on the picture */
  const [typed, setTyped] = useState<number | null>(null)
  /** Words in the picture. `null` until they are asked for */
  const [found, setFound] = useState<Word[][] | null>(null)
  const [chosen, setChosen] = useState<[number, number] | null>(null)
  const choosing = useRef(false)
  const asked = useRef(false)
  const [hiding, setHiding] = useState(false)
  const [room, setRoom] = useState({ w: 800, h: 500 })
  const grab = useRef<{ i: number; from: Pt; pts: Pt[]; before: Doc; moved: boolean } | null>(null)
  const dirty = useRef(false)
  const typing = useRef(false)
  const wasSel = useRef(false)
  const stage = useRef<HTMLDivElement>(null)
  const canvas = useRef<HTMLCanvasElement>(null)
  const noteRef = useRef<HTMLTextAreaElement>(null)

  useEffect(() => {
    const i = new Image()
    i.crossOrigin = 'anonymous'
    i.onload = async () => {
      try {
        const saved = await call<string | null>('load_markup', { id })
        if (saved) setDoc(JSON.parse(saved))
        await document.fonts.load('600 15px "Inter Variable"')
      } catch (e) { setStatus(String(e)) }
      setImg(i)
    }
    i.onerror = () => setStatus('This picture is no longer in your history.')
    i.src = pic(`item/${id}/orig`)
  }, [id])

  useEffect(() => {
    if (tool !== 'read' || !img || asked.current) return
    asked.current = true
    setStatus('Reading the text')
    read(img).then((l) => { setFound(l); setStatus(l.length ? '' : 'No text found') }, (e) => { asked.current = false; setStatus(String(e)) })
  }, [tool, img])
  /** From the Blur tool: everything private at once, without choosing words first */
  const hideAll = async () => {
    if (!img) return
    setStatus('Looking for private details'); setHiding(true)
    try {
      const l = found ?? await read(img)
      setFound(l); asked.current = true
      hideNow.current(l)
    } catch (e) { setStatus(String(e)) }
    setHiding(false)
  }

  useLayoutEffect(() => {
    const el = stage.current!
    const o = new ResizeObserver(() => { if (el.clientWidth) setRoom({ w: el.clientWidth - 40, h: el.clientHeight - 74 }) })
    o.observe(el)
    return () => o.disconnect()
  }, [])

  const iw = img?.naturalWidth ?? 1, ih = img?.naturalHeight ?? 1
  const full = { x: 0, y: 0, w: iw, h: ih }
  const seen = tool === 'crop' ? full : doc.crop ?? full
  const back_ = tool === 'crop' || !doc.back ? null : doc.back
  const lay = back_ && layout(back_, seen.w, seen.h)
  const outer = lay ?? { w: seen.w, h: seen.h, x: 0, y: 0, r: 0 }
  const k = Math.max(0.05, Math.min(room.w / outer.w, room.h / outer.h, seen.w < 400 ? 2 : 1))
  const u = unit(seen.w, seen.h)
  const shape = doc.shapes.find((s) => s.id === sel) ?? null
  const reading = tool === 'read' && !!found
  const lines = reading ? visible(found, doc.shapes, doc.crop) : []
  const flat = lines.flat()
  const range = chosen && [Math.min(...chosen), Math.max(...chosen)]
  let count = 0
  /** Only the chosen words, still line by line */
  const picked = range ? lines.map((l) => l.filter(() => { const i = count++; return i >= range[0] && i <= range[1] })).filter((l) => l.length) : []

  useEffect(() => {
    const c = canvas.current
    if (!c || !img) return
    const d = devicePixelRatio, g = c.getContext('2d')!
    c.width = Math.round(outer.w * k * d); c.height = Math.round(outer.h * k * d)
    if (back_) behind(g, back_, seen, k * d)
    const place = () => g.setTransform(k * d, 0, 0, k * d, (outer.x - seen.x) * k * d, (outer.y - seen.y) * k * d)
    place()
    if (back_) { g.beginPath(); g.roundRect(seen.x, seen.y, seen.w, seen.h, outer.r); g.clip() }
    g.imageSmoothingQuality = 'high'
    draw(g, img, iw, ih, live ? [...doc.shapes, live] : doc.shapes, typed)
    const keep = cropping ? span(cropping) : tool === 'crop' ? doc.crop : null
    if (keep) {
      g.beginPath(); g.rect(0, 0, iw, ih); g.rect(keep.x, keep.y, keep.w, keep.h)
      g.fillStyle = 'rgb(236 237 240 / .85)'; g.fill('evenodd')
      g.strokeStyle = '#071D49'; g.lineWidth = 2 / k; g.strokeRect(keep.x, keep.y, keep.w, keep.h)
    }
    if (reading) {
      // Everything goes darker, except the words.
      const t = document.createElement('canvas'), h = t.getContext('2d')!
      t.width = c.width; t.height = c.height
      h.fillStyle = 'rgb(22 24 29 / .5)'; h.fillRect(0, 0, t.width, t.height)
      h.setTransform(k * d, 0, 0, k * d, (outer.x - seen.x) * k * d, (outer.y - seen.y) * k * d)
      h.globalCompositeOperation = 'destination-out'; h.fillStyle = '#000'
      const patch = (l: Word[], grow: number) => { const r = around(l), p = Math.max(2 / k, r.h * grow); h.beginPath(); h.roundRect(r.x - p, r.y - p, r.w + 2 * p, r.h + 2 * p, p * 1.2); h.fill() }
      for (const l of lines) for (const p of pieces(l)) patch(p, 0.28)
      h.globalCompositeOperation = 'source-over'; h.fillStyle = 'rgb(56 125 255 / .38)'
      for (const l of picked) for (const p of pieces(l, 3)) patch(p, 0.12)
      g.setTransform(1, 0, 0, 1, 0, 0); g.drawImage(t, 0, 0); place()
    }
    if (shape && shape.id !== typed) {
      const r = bounds(g, shape)
      g.setLineDash([5 / k, 4 / k]); g.strokeStyle = '#5C616B'; g.lineWidth = 1.5 / k; g.strokeRect(r.x, r.y, r.w, r.h); g.setLineDash([])
      for (const p of ends(shape)) { g.beginPath(); g.arc(p.x, p.y, 7 / k, 0, 7); g.fillStyle = '#fff'; g.fill(); g.strokeStyle = '#071D49'; g.lineWidth = 2 / k; g.stroke() }
    }
  })

  const touch = () => { dirty.current = true; setStatus('') }
  const commit = (d: Doc, before = doc) => { setPast((p) => [...p.slice(-60), before]); setNext([]); setDoc(d); touch(); typing.current = false }
  const back = useCallback(() => { const d = past.at(-1); if (d) { setNext([doc, ...next]); setPast(past.slice(0, -1)); setDoc(d); setSel(null); touch() } }, [past, next, doc])
  const forward = useCallback(() => { const d = next[0]; if (d) { setPast([...past, doc]); setNext(next.slice(1)); setDoc(d); setSel(null); touch() } }, [past, next, doc])
  const patch = (v: Partial<Shape>) => doc.shapes.map((s) => s.id === sel ? { ...s, ...v } : s)
  const change = (v: Partial<Pick3>) => {
    setLook({ ...look, ...v })
    if (shape) commit({ ...doc, shapes: patch(v.w ? { ...v, w: v.w * shape.u } : v) })
  }
  const remove = useCallback(() => { if (sel != null) { commit({ ...doc, shapes: doc.shapes.filter((s) => s.id !== sel) }); setSel(null) } }, [doc, sel])

  const save = useCallback(async (then: 'copy' | 'file' | 'keep') => {
    if (!img) return
    const r = doc.crop ?? { x: 0, y: 0, w: iw, h: ih }
    const c = document.createElement('canvas')
    const l = doc.back ? layout(doc.back, Math.round(r.w), Math.round(r.h)) : { w: Math.round(r.w), h: Math.round(r.h), x: 0, y: 0, r: 0 }
    c.width = Math.max(1, l.w); c.height = Math.max(1, l.h)
    const g = c.getContext('2d')!
    if (doc.back) { behind(g, doc.back, { x: 0, y: 0, w: Math.round(r.w), h: Math.round(r.h) }, 1); g.beginPath(); g.roundRect(l.x, l.y, r.w, r.h, l.r); g.clip() }
    g.translate(l.x - Math.round(r.x), l.y - Math.round(r.y))
    draw(g, img, iw, ih, doc.shapes)
    const png = await blob(c)
    const body = await packed(doc, png)
    dirty.current = false
    try {
      const done = await call<boolean>('save_markup', body, { headers: { 'x-id': String(id), 'x-then': then } })
      setStatus(then === 'copy' ? 'Copied' : then === 'file' && done ? 'Saved' : '')
    } catch (e) { dirty.current = true; throw e }
  }, [img, doc, iw, ih, id])
  const tell = useCallback((then: 'copy' | 'file') => { save(then).catch((e) => setStatus(String(e))) }, [save])

  // Closing or leaving the tab keeps the mark-up with the snip.
  const saveRef = useRef(save)
  saveRef.current = save
  useEffect(() => { leaving(async () => { if (dirty.current) await saveRef.current('keep') }) }, [])
  useEffect(() => { if (!active && dirty.current) saveRef.current('keep').catch((e) => setStatus(String(e))) }, [active])

  const copyWords = () => {
    const l = picked.length ? picked : lines
    if (l.length) call('copy_text', { text: textOf(l) }).then(() => setStatus(picked.length ? 'Selection copied' : 'All text copied'), (e) => setStatus(String(e)))
  }
  const copyTable = () => {
    const rows = tableOf(picked.length ? picked : lines), esc = (t: string) => t.replace(/[&<>]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' })[c]!)
    call('copy_guide', { html: `<table>${rows.map((r) => `<tr>${r.map((c) => `<td>${esc(c)}</td>`).join('')}</tr>`).join('')}</table>`, text: rows.map((r) => r.join('\t')).join('\r\n') }).then(() => setStatus('Table copied. Paste it in Excel or Word'), (e) => setStatus(String(e)))
  }
  const translate = (to: string) => {
    call<boolean>('translate', { text: textOf(picked.length ? picked : lines), to }).then((all) => setStatus(all ? 'Opened in your browser' : 'The text is long. Its first part is in your browser'), (e) => setStatus(String(e)))
  }
  const hideWords = (l: Word[][], none: string) => {
    const parts = covers(l, Math.max(0, ...doc.shapes.map((x) => x.id)) + 1, u)
    if (!parts.length) return setStatus(none)
    commit({ ...doc, shapes: [...doc.shapes, ...parts] })
    setChosen(null)
    setStatus(parts.length === 1 ? '1 place hidden' : `${parts.length} places hidden`)
  }

  // Reading takes a moment, and the mark-up may change meanwhile. This always sees the newest.
  const hideNow = useRef<(l: Word[][]) => void>(() => {})
  hideNow.current = (l) => hideWords(secrets(visible(l, doc.shapes, doc.crop)), 'No emails or long numbers found')

  useEffect(() => {
    if (!active) return
    const f = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement).tagName === 'TEXTAREA') { if (e.key === 'Escape') (e.target as HTMLElement).blur(); return }
      const key = e.key.toLowerCase()
      if (e.ctrlKey && key === 'z') (e.shiftKey ? forward : back)()
      else if (e.ctrlKey && key === 'y') forward()
      else if (tool === 'read' && e.ctrlKey && key === 'c') copyWords()
      else if (tool === 'read' && e.ctrlKey && key === 'a') setChosen([0, flat.length - 1])
      else if (tool === 'read' && chosen && key === 'escape') setChosen(null)
      else if (e.ctrlKey && key === 'c') tell('copy')
      else if (e.ctrlKey && key === 's') tell('file')
      else if (key === 'delete' || key === 'backspace') remove()
      else if (key === 'escape') setSel(null)
      else if (!e.ctrlKey && !e.altKey && KEYS[key]) choose(KEYS[key])
      else return
      e.preventDefault()
    }
    addEventListener('keydown', f)
    return () => removeEventListener('keydown', f)
  })

  const choose = (t: Pick) => {
    setTool(t); setSel(null); setChosen(null)
    // It is there at once, so that there is something to adjust.
    if (t === 'back' && !doc.back) commit({ ...doc, back: PLAIN })
  }
  const dress = (v: Partial<Back>) => commit({ ...doc, back: { ...(doc.back ?? PLAIN), ...v } })

  const at = (e: PointerEvent): Pt => {
    const b = canvas.current!.getBoundingClientRect()
    return { x: seen.x - outer.x + (e.clientX - b.left) / k, y: seen.y - outer.y + (e.clientY - b.top) / k }
  }
  const hit = (p: Pt) => {
    const g = canvas.current!.getContext('2d')!
    return doc.shapes.toReversed().find((s) => distance(g, s, p) <= 8 / k)
  }
  const down = (e: PointerEvent) => {
    if (e.button || !img) return
    e.currentTarget.setPointerCapture(e.pointerId)
    const p = at(e)
    const h = shape ? ends(shape).findIndex((q) => Math.hypot(q.x - p.x, q.y - p.y) < 13 / k) : -1
    if (shape && h >= 0) { grab.current = { i: h, from: p, pts: shape.pts, before: doc, moved: false }; return }
    if (tool === 'read') {
      if (!flat.length) return
      const i = nearest(flat, p)
      choosing.current = true
      return setChosen([i, i])
    }
    if (tool === 'back') return
    if (tool === 'crop') return setCropping([p, p])
    if (tool === 'select') {
      const t = hit(p)
      // A second click on a note types in it.
      wasSel.current = t != null && t.id === sel
      setSel(t?.id ?? null)
      if (t) grab.current = { i: -1, from: p, pts: t.pts, before: doc, moved: false }
      return
    }
    const s: Shape = { id: Math.max(0, ...doc.shapes.map((x) => x.id)) + 1, tool, ...look, w: look.w * u, u, text: '', pts: [p] }
    if (tool === 'note' || tool === 'step') {
      commit({ ...doc, shapes: [...doc.shapes, s] })
      if (tool === 'note') { e.preventDefault(); setSel(s.id); setTool('select'); setTyped(s.id); setTimeout(() => noteRef.current?.focus(), 30) }
      return
    }
    setSel(null); setLive({ ...s, pts: [p, p] })
  }
  const move = (e: PointerEvent) => {
    const p = at(e), g = grab.current
    if (choosing.current) setChosen((c) => c && [c[0], nearest(flat, p)])
    else if (cropping) setCropping([cropping[0], p])
    else if (live) setLive({ ...live, pts: live.tool === 'pen' ? [...live.pts, p] : [live.pts[0], p] })
    else if (g) {
      g.moved = true
      setDoc({ ...doc, shapes: patch({ pts: g.pts.map((q, i) => g.i === i ? p : g.i < 0 ? { x: q.x + p.x - g.from.x, y: q.y + p.y - g.from.y } : q) }) })
    }
  }
  const up = () => {
    const g = grab.current
    grab.current = null
    choosing.current = false
    if (g?.moved) commit(doc, g.before)
    else if (g && shape?.tool === 'note' && wasSel.current) { setTyped(shape.id); setTimeout(() => noteRef.current?.focus(), 30) }
    if (cropping) {
      const r = span(cropping), x = Math.max(0, Math.round(r.x)), y = Math.max(0, Math.round(r.y))
      const w = Math.min(iw, Math.round(r.x + r.w)) - x, h = Math.min(ih, Math.round(r.y + r.h)) - y
      setCropping(null)
      if (w > 4 && h > 4) { commit({ ...doc, crop: { x, y, w, h } }); setTool('select') }
    }
    if (live) {
      const r = span(live.pts)
      setLive(null)
      if (live.tool === 'pen' ? live.pts.length > 2 : Math.hypot(r.w, r.h) > 6 / k) { commit({ ...doc, shapes: [...doc.shapes, live] }); setSel(live.id) }
    }
  }

  const kind: Pick = shape?.tool ?? tool
  const style = shape?.style ?? look.style, color = shape?.color ?? look.color, width = shape ? shape.w / shape.u : look.w
  const label = (t: Pick) => TOOLS.find((x) => x[0] === t)?.[1] ?? 'Click mark'

  const note = doc.shapes.find((s) => s.id === typed)
  const size = note && canvas.current ? noteBox(canvas.current.getContext('2d')!, note) : null
  const doneTyping = () => {
    typing.current = false
    setTyped(null)
    if (note && !note.text.trim()) { setDoc({ ...doc, shapes: doc.shapes.filter((s) => s.id !== note.id) }); setSel(null) }
  }
  const colors = !['select', 'crop', 'read', 'back', 'mark', 'hide'].includes(kind), thick = ['arrow', 'box', 'pen'].includes(kind)

  return (
    <div className="editor">
      <header>
        <div className="tools" role="group" aria-label={tr('Tools')}>
          {TOOLS.map(([t, name, icon]) => <button key={t} className="icon" aria-label={tr(name)} title={`${tr(name)} (${keyOf(t)})`} aria-pressed={tool === t} onClick={() => choose(t)}><Icon name={icon} /></button>)}
        </div>
        <span className="status" role="status">{tr(status)}</span>
        <button className="icon" aria-label={tr('Undo')} title={tr('Undo (Ctrl + Z)')} disabled={!past.length} onClick={back}><Icon name="undo" /></button>
        <button className="icon" aria-label={tr('Redo')} title={tr('Redo (Ctrl + Y)')} disabled={!next.length} onClick={forward}><Icon name="redo" /></button>
        <button className="icon" aria-label={tr('Pin to the screen')} title={tr('Pin to the screen')} disabled={!img} onClick={() => save('keep').then(() => call('pin_to_screen', { id })).catch((e) => setStatus(String(e)))}><Icon name="front" /></button>
        <button className="pill" title={tr('Save as a file (Ctrl + S)')} disabled={!img} onClick={() => tell('file')}>{tr('Save')}</button>
        <button className="pill primary" title={tr('Copy (Ctrl + C)')} disabled={!img} onClick={() => tell('copy')}>{tr('Copy')}</button>
      </header>
      <div className="stage" ref={stage}>
        {img && (
          <div className="paper" style={{ width: outer.w * k, height: outer.h * k }}>
            <canvas ref={canvas} style={{ cursor: tool === 'select' || tool === 'back' ? 'default' : tool === 'read' ? 'text' : 'crosshair' }} onPointerDown={down} onPointerMove={move} onPointerUp={up} />
            {note && size && (
              <textarea ref={noteRef} aria-label={tr('Note text')} placeholder={tr('Type here')} value={note.text} spellCheck={false} onBlur={doneTyping}
                style={{ left: (note.pts[0].x - seen.x + outer.x) * k, top: (note.pts[0].y - seen.y + outer.y) * k, width: size.w * k + 4, height: size.h * k, padding: `${10 * note.u * k}px ${12 * note.u * k}px`, background: note.color, borderRadius: 11 * note.u * k, font: `600 ${size.size * k}px/${21 * note.u * k}px ${FONT}` }}
                onChange={(e) => {
                  const d = { ...doc, shapes: doc.shapes.map((s) => s.id === note.id ? { ...s, text: e.target.value } : s) }
                  if (typing.current) { setDoc(d); touch() } else { commit(d); typing.current = true }
                }} />
            )}
          </div>
        )}
        {reading && flat.length > 0 && (
          <div className="options text">
            <button className="pill" title={tr('Copy (Ctrl + C)')} onClick={copyWords}><Icon name="copy" size={15} />{picked.length ? tr('Copy selection') : tr('Copy all text')}</button>
            <button className="pill" title={tr('Keeps rows and columns, for Excel or Word')} onClick={copyTable}><Icon name="table" size={15} />{tr('Copy as table')}</button>
            <Menu up label={tr('Translate in your browser')} className="pill" button={<><Icon name="globe" size={15} />{tr('Translate')}</>}>
              <p>{tr('Opens Google Translate in your browser with this text.')}</p>
              <div className="langs">{TRANSLATE.map(([code, name]) => <button key={code} onClick={() => translate(code)}>{languageName(code, name)}</button>)}</div>
            </Menu>
            <button className="pill" title={picked.length ? tr('Cover the selected words') : tr('Cover emails, phone numbers and card numbers')} onClick={() => picked.length ? hideWords(picked, '') : hideWords(secrets(lines), 'No emails or long numbers found')}><Icon name="hide" size={15} />{picked.length ? tr('Hide selection') : tr('Hide private details')}</button>
          </div>
        )}
        {tool === 'hide' && !shape && img && (
          <div className="options text">
            <button className="pill" disabled={hiding} title={tr('Cover emails, phone numbers and card numbers')} onClick={hideAll}><Icon name="shield" size={15} />{tr('Hide emails and phone numbers')}</button>
          </div>
        )}
        {tool === 'back' && doc.back && (
          <div className="options back">
            <div className="fills">{FILLS.map(([name]) => <button key={name} aria-label={tr(name)} title={tr(name)} aria-pressed={doc.back!.fill === name} onClick={() => dress({ fill: name })}><i style={{ background: css(name) }} /></button>)}</div>
            <input type="range" aria-label={tr('Space around')} title={tr('Space around')} min="0.02" max="0.2" step="0.01" value={doc.back.pad} onChange={(e) => dress({ pad: Number(e.target.value) })} />
            <button className="pill tog" aria-pressed={doc.back.round} onClick={() => dress({ round: !doc.back!.round })}>{tr('Round')}</button>
            <button className="pill tog" aria-pressed={doc.back.shadow} onClick={() => dress({ shadow: !doc.back!.shadow })}>{tr('Shadow')}</button>
            <Menu up label={tr('Shape')} className="pill" button={<>{tr(SHAPES.find((x) => x[0] === doc.back!.shape)![1])}<Icon name="down" size={12} /></>}>
              {SHAPES.map(([id, name]) => <button key={id} onClick={() => dress({ shape: id })}>{tr(name)}</button>)}
            </Menu>
            <button className="icon" aria-label={tr('Remove background')} title={tr('Remove background')} onClick={() => { commit({ ...doc, back: null }); setTool('select') }}><Icon name="trash" size={16} /></button>
          </div>
        )}
        {(colors || thick || shape || (tool === 'crop' && doc.crop)) && (
          <div className="options" onPointerDown={(e) => { if (typed != null) e.preventDefault() }}>
            {kind === 'arrow' && (
              <Menu up keep label={tr('Arrow style')} className="kind" button={<><StylePreview style={style} /><Icon name="down" size={12} /></>}>
                {(shut) => <div className="styles">{STYLES.map(([s, name]) => <button key={s} aria-pressed={style === s} onClick={() => { change({ style: s }); shut() }}><StylePreview style={s} />{tr(name)}</button>)}</div>}
              </Menu>
            )}
            {colors && <div className="colors">{COLORS.map(([name, hex]) => <button key={hex} aria-label={tr(name)} title={tr(name)} aria-pressed={color === hex} onClick={() => change({ color: hex })}><i style={{ background: hex }} /></button>)}</div>}
            {thick && <input type="range" aria-label={tr('Thickness')} title={tr('Thickness')} min="2" max="14" step="1" value={Math.round(width)} onChange={(e) => change({ w: Number(e.target.value) })} />}
            {tool === 'crop' && doc.crop && <button className="pill" onClick={() => commit({ ...doc, crop: null })}>{tr('Remove crop')}</button>}
            {shape && <button className="icon" aria-label={tr('Delete {0}', tr(label(shape.tool)).toLowerCase())} title={tr('Delete (Del)')} onClick={remove}><Icon name="trash" size={16} /></button>}
          </div>
        )}
      </div>
    </div>
  )
}

type Pick3 = { style: ArrowStyle; color: string; w: number }
/** Points that can be dragged to change the shape. */
function ends(s: Shape): Pt[] {
  return ['arrow', 'box', 'mark', 'hide'].includes(s.tool) ? s.pts : []
}

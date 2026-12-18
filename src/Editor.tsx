import { useCallback, useEffect, useLayoutEffect, useRef, useState, type PointerEvent } from 'react'
import { blob, call, pic } from './api'
import { arrow, bounds, distance, draw, FONT, noteBox, span, type ArrowStyle, type Doc, type Pt, type Shape, type Tool } from './draw'
import { Icon, type IconName } from './Icon'
import type { TabProps } from './Tabs'
import { Menu } from './Menu'

type Pick = Tool | 'select' | 'crop'
const TOOLS: [Pick, string, IconName][] = [['select', 'Select', 'cursor'], ['crop', 'Crop', 'crop'], ['arrow', 'Arrow', 'arrow'], ['box', 'Box', 'box'], ['pen', 'Pen', 'pen'], ['mark', 'Highlight', 'mark'], ['note', 'Note', 'note'], ['step', 'Number', 'step'], ['hide', 'Blur', 'hide']]
const KEYS: Record<string, Pick> = { v: 'select', c: 'crop', a: 'arrow', b: 'box', p: 'pen', h: 'mark', n: 'note', m: 'step', x: 'hide' }
const keyOf = (t: Pick) => Object.keys(KEYS).find((k) => KEYS[k] === t)!.toUpperCase()
const STYLES: [ArrowStyle, string][] = [['line', 'Simple'], ['curve', 'Curved'], ['block', 'Block'], ['taper', 'Tapered'], ['double', 'Two-way'], ['dotted', 'Dotted'], ['elbow', 'Corner'], ['dot', 'Pointer']]
const COLORS: [string, string][] = [['Red', '#D4320C'], ['Blue', '#1F5FA8'], ['Navy', '#071D49'], ['Green', '#1B7A4B'], ['Black', '#16181D']]
const EMPTY: Doc = { shapes: [], crop: null }

function StylePreview({ style }: { style: ArrowStyle }) {
  const ref = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    const c = ref.current!.getContext('2d')!
    c.setTransform(3, 0, 0, 3, 0, 0); c.clearRect(0, 0, 80, 40)
    const e = style === 'elbow'
    arrow(c, style, { x: 12, y: e ? 7 : 28 }, { x: 68, y: e ? 36 : 12 }, 3, '#16181D')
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

  useLayoutEffect(() => {
    const el = stage.current!
    const o = new ResizeObserver(() => { if (el.clientWidth) setRoom({ w: el.clientWidth - 40, h: el.clientHeight - 74 }) })
    o.observe(el)
    return () => o.disconnect()
  }, [])

  const iw = img?.naturalWidth ?? 1, ih = img?.naturalHeight ?? 1
  const full = { x: 0, y: 0, w: iw, h: ih }
  const seen = tool === 'crop' ? full : doc.crop ?? full
  const k = Math.max(0.05, Math.min(room.w / seen.w, room.h / seen.h, seen.w < 400 ? 2 : 1))
  // Lines and text keep a sensible size on both small and very large snips.
  const u = Math.max(0.8, Math.min(4, Math.max(seen.w, seen.h) / 890))
  const shape = doc.shapes.find((s) => s.id === sel) ?? null

  useEffect(() => {
    const c = canvas.current
    if (!c || !img) return
    const d = devicePixelRatio, g = c.getContext('2d')!
    c.width = Math.round(seen.w * k * d); c.height = Math.round(seen.h * k * d)
    g.setTransform(k * d, 0, 0, k * d, -seen.x * k * d, -seen.y * k * d)
    g.imageSmoothingQuality = 'high'
    draw(g, img, iw, ih, live ? [...doc.shapes, live] : doc.shapes, typed)
    const keep = cropping ? span(cropping) : tool === 'crop' ? doc.crop : null
    if (keep) {
      g.beginPath(); g.rect(0, 0, iw, ih); g.rect(keep.x, keep.y, keep.w, keep.h)
      g.fillStyle = 'rgb(236 237 240 / .85)'; g.fill('evenodd')
      g.strokeStyle = '#071D49'; g.lineWidth = 2 / k; g.strokeRect(keep.x, keep.y, keep.w, keep.h)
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
    c.width = Math.max(1, Math.round(r.w)); c.height = Math.max(1, Math.round(r.h))
    const g = c.getContext('2d')!
    g.translate(-Math.round(r.x), -Math.round(r.y))
    draw(g, img, iw, ih, doc.shapes)
    const png = await blob(c)
    const json = new TextEncoder().encode(JSON.stringify(doc))
    const body = new Uint8Array(4 + json.length + png.size)
    new DataView(body.buffer).setUint32(0, json.length, true)
    body.set(json, 4); body.set(new Uint8Array(await png.arrayBuffer()), 4 + json.length)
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

  useEffect(() => {
    if (!active) return
    const f = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement).tagName === 'TEXTAREA') { if (e.key === 'Escape') (e.target as HTMLElement).blur(); return }
      const key = e.key.toLowerCase()
      if (e.ctrlKey && key === 'z') (e.shiftKey ? forward : back)()
      else if (e.ctrlKey && key === 'y') forward()
      else if (e.ctrlKey && key === 'c') tell('copy')
      else if (e.ctrlKey && key === 's') tell('file')
      else if (key === 'delete' || key === 'backspace') remove()
      else if (key === 'escape') setSel(null)
      else if (!e.ctrlKey && !e.altKey && KEYS[key]) { setTool(KEYS[key]); setSel(null) }
      else return
      e.preventDefault()
    }
    addEventListener('keydown', f)
    return () => removeEventListener('keydown', f)
  }, [active, back, forward, remove, tell])

  const at = (e: PointerEvent): Pt => {
    const b = canvas.current!.getBoundingClientRect()
    return { x: seen.x + (e.clientX - b.left) / k, y: seen.y + (e.clientY - b.top) / k }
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
    if (cropping) setCropping([cropping[0], p])
    else if (live) setLive({ ...live, pts: live.tool === 'pen' ? [...live.pts, p] : [live.pts[0], p] })
    else if (g) {
      g.moved = true
      setDoc({ ...doc, shapes: patch({ pts: g.pts.map((q, i) => g.i === i ? p : g.i < 0 ? { x: q.x + p.x - g.from.x, y: q.y + p.y - g.from.y } : q) }) })
    }
  }
  const up = () => {
    const g = grab.current
    grab.current = null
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
  const label = (t: Pick) => TOOLS.find((x) => x[0] === t)![1]

  const note = doc.shapes.find((s) => s.id === typed)
  const size = note && canvas.current ? noteBox(canvas.current.getContext('2d')!, note) : null
  const doneTyping = () => {
    typing.current = false
    setTyped(null)
    if (note && !note.text.trim()) { setDoc({ ...doc, shapes: doc.shapes.filter((s) => s.id !== note.id) }); setSel(null) }
  }
  const colors = !['select', 'crop', 'mark', 'hide'].includes(kind), thick = ['arrow', 'box', 'pen'].includes(kind)

  return (
    <div className="editor">
      <header>
        <div className="tools" role="group" aria-label="Tools">
          {TOOLS.map(([t, name, icon]) => <button key={t} className="icon" aria-label={name} title={`${name} (${keyOf(t)})`} aria-pressed={tool === t} onClick={() => { setTool(t); setSel(null) }}><Icon name={icon} /></button>)}
        </div>
        <span className="status" role="status">{status}</span>
        <button className="icon" aria-label="Undo" title="Undo (Ctrl + Z)" disabled={!past.length} onClick={back}><Icon name="undo" /></button>
        <button className="icon" aria-label="Redo" title="Redo (Ctrl + Y)" disabled={!next.length} onClick={forward}><Icon name="redo" /></button>
        <button className="pill" title="Save as a file (Ctrl + S)" disabled={!img} onClick={() => tell('file')}>Save</button>
        <button className="pill primary" title="Copy (Ctrl + C)" disabled={!img} onClick={() => tell('copy')}>Copy</button>
      </header>
      <div className="stage" ref={stage}>
        {img && (
          <div className="paper" style={{ width: seen.w * k, height: seen.h * k }}>
            <canvas ref={canvas} style={{ cursor: tool === 'select' ? 'default' : 'crosshair' }} onPointerDown={down} onPointerMove={move} onPointerUp={up} />
            {note && size && (
              <textarea ref={noteRef} aria-label="Note text" placeholder="Type here" value={note.text} spellCheck={false} onBlur={doneTyping}
                style={{ left: (note.pts[0].x - seen.x) * k, top: (note.pts[0].y - seen.y) * k, width: size.w * k + 4, height: size.h * k, padding: `${10 * note.u * k}px ${12 * note.u * k}px`, background: note.color, borderRadius: 11 * note.u * k, font: `600 ${size.size * k}px/${21 * note.u * k}px ${FONT}` }}
                onChange={(e) => {
                  const d = { ...doc, shapes: doc.shapes.map((s) => s.id === note.id ? { ...s, text: e.target.value } : s) }
                  if (typing.current) { setDoc(d); touch() } else { commit(d); typing.current = true }
                }} />
            )}
          </div>
        )}
        {(colors || thick || shape || (tool === 'crop' && doc.crop)) && (
          <div className="options" onPointerDown={(e) => { if (typed != null) e.preventDefault() }}>
            {kind === 'arrow' && (
              <Menu up keep label="Arrow style" className="kind" button={<><StylePreview style={style} /><Icon name="down" size={12} /></>}>
                {(shut) => <div className="styles">{STYLES.map(([s, name]) => <button key={s} aria-pressed={style === s} onClick={() => { change({ style: s }); shut() }}><StylePreview style={s} />{name}</button>)}</div>}
              </Menu>
            )}
            {colors && <div className="colors">{COLORS.map(([name, hex]) => <button key={hex} aria-label={name} title={name} aria-pressed={color === hex} onClick={() => change({ color: hex })}><i style={{ background: hex }} /></button>)}</div>}
            {thick && <input type="range" aria-label="Thickness" title="Thickness" min="2" max="14" step="1" value={Math.round(width)} onChange={(e) => change({ w: Number(e.target.value) })} />}
            {tool === 'crop' && doc.crop && <button className="pill" onClick={() => commit({ ...doc, crop: null })}>Remove crop</button>}
            {shape && <button className="icon" aria-label={`Delete ${label(shape.tool).toLowerCase()}`} title="Delete (Del)" onClick={remove}><Icon name="trash" size={16} /></button>}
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

import { emit } from '@tauri-apps/api/event'
import { useCallback, useEffect, useRef, useState, type PointerEvent } from 'react'
import { call, load as picture, pic, run, useEvent, type Settings, type WinRect } from './api'
import { tr } from './lang'
import { Icon, type IconName } from './Icon'

type Mode = 'area' | 'window' | 'free' | 'scroll' | 'text' | 'color' | 'measure'
type State = { token: number; mode: Mode; video: boolean; active: boolean; windows: WinRect[]; screens: number }
type Pt = [number, number]

const MODES: [Mode | 'full', string, IconName][] = [['area', 'Area', 'area'], ['window', 'Window', 'window'], ['full', 'Full screen', 'full'], ['free', 'Freeform', 'free'], ['scroll', 'Scrolling capture', 'scroll'], ['text', 'Copy text', 'text'], ['color', 'Pick color', 'color'], ['measure', 'Measure', 'ruler']]
const REC = ['area', 'window', 'full']
const HINT: Record<Mode, string> = {
  area: 'Drag over the part you want', window: 'Click the window you want', free: 'Draw around anything, in any shape',
  scroll: 'Drag over the part that scrolls, such as a web page or a chat',
  text: 'Drag over words to copy them as text', color: 'Click anywhere to copy its color',
  measure: 'Point at a gap or a button to see its size, or drag. Click to copy',
}
const WAITS = [0, 3, 5, 10]
type Flag = 'recMic' | 'recSystem' | 'recCam' | 'recKeys' | 'recZoom' | 'recScript'
const FLAGS: [Flag, IconName, string][] = [['recMic', 'mic', 'Microphone'], ['recSystem', 'sound', 'Computer sound'], ['recCam', 'cam', 'Camera'], ['recScript', 'script', 'Teleprompter'], ['recKeys', 'keys', 'Show the shortcuts you press'], ['recZoom', 'cursor', 'Zoom in where you click']]

/** What a recording takes, chosen before it starts. Saved like the other settings. */
function RecSettings() {
  const [s, setS] = useState<Settings | null>(null)
  useEffect(() => { call<{ settings: Settings }>('get_settings').then((r) => setS(r.settings), () => {}) }, [])
  if (!s) return null
  const save = (p: Partial<Settings>) => { const n = { ...s, ...p }; setS(n); run('set_settings', { settings: n }) }
  const wait = s.recWait ?? 3
  return <>
    {FLAGS.map(([key, icon, name]) => <button key={key} className={s[key] ? 'icon' : 'icon out'} aria-pressed={!!s[key]} aria-label={tr(name)} title={s[key] ? tr('{0}: on', tr(name)) : tr('{0}: off', tr(name))} onClick={() => save({ [key]: !s[key] })}><Icon name={icon} /></button>)}
    <button className={wait ? 'icon' : 'icon out'} aria-label={wait ? tr('Countdown of {0} seconds', wait) : tr('No countdown')} title={wait ? tr('Countdown of {0} seconds', wait) : tr('No countdown')} onClick={() => save({ recWait: WAITS[(WAITS.indexOf(wait) + 1) % WAITS.length] })}>{wait ? <b>{tr('{0} s', wait)}</b> : <Icon name="timer" />}</button>
  </>
}

const box = (p: Pt[]) => {
  const xs = p.map((a) => a[0]), ys = p.map((a) => a[1]), x = Math.min(...xs), y = Math.min(...ys)
  return { x, y, w: Math.max(...xs) - x, h: Math.max(...ys) - y }
}

/** The run of pixels around `at` in one row or column that have about the same color: the gap or button under the mouse. */
function run1(px: Uint8ClampedArray, at: number): [number, number] {
  const n = px.length / 4, same = (i: number) => Math.abs(px[i * 4] - px[at * 4]) < 20 && Math.abs(px[i * 4 + 1] - px[at * 4 + 1]) < 20 && Math.abs(px[i * 4 + 2] - px[at * 4 + 2]) < 20
  let a = at, b = at + 1
  while (a > 0 && same(a - 1)) a--
  while (b < n && same(b)) b++
  return [a, b]
}
const sizeText = (r: { w: number; h: number }) => `${Math.round(r.w)} × ${Math.round(r.h)}`

/** Covers one monitor with its frozen picture. All points are in pixels of that picture. */
export function Overlay({ index }: { index: number }) {
  const [st, setSt] = useState<State | null>(null)
  const [mode, setMode] = useState<Mode>('area')
  const [video, setVideo] = useState(false)
  const [drag, setDrag] = useState<Pt[] | null>(null)
  const [at, setAt] = useState<Pt | null>(null)
  const [delays, setDelays] = useState(false)
  const [size, setSize] = useState<Pt>([1, 1])
  const [view, setView] = useState<Pt>([innerWidth, innerHeight])
  const pixels = useRef<CanvasRenderingContext2D | null>(null)
  const shot = useRef<HTMLCanvasElement>(null)
  const loupe = useRef<HTMLCanvasElement>(null)

  const load = useCallback(async () => {
    const s = await call<State | null>('overlay_state', { index })
    setDrag(null); setAt(null); setDelays(false)
    if (s) { setMode(s.mode); setVideo(s.video) }
    setSt(s)
  }, [index])
  useEffect(() => { load() }, [load])
  useEvent('capture', load)
  const toMode = (m: Mode) => { setMode(m); setDrag(null); setAt(null) }
  const [lit, setLit] = useState(-1)
  // The bar is on one screen. The other screens hear about changes through events.
  useEvent('mode', (m) => toMode(m as Mode))
  useEvent('lit', (n) => setLit(n as number))
  useEffect(() => {
    const f = () => setView([innerWidth, innerHeight])
    addEventListener('resize', f)
    return () => removeEventListener('resize', f)
  }, [])

  const close = useCallback((cmd: string, args?: Record<string, unknown>) => { run(cmd, args); setSt(null); pixels.current = null }, [])

  const token = st?.token
  useEffect(() => {
    if (token == null) return
    let old = false
    picture(pic(`shot/${index}?${token}`)).then((img) => {
      const c = shot.current
      if (old || !c) return
      c.width = img.naturalWidth; c.height = img.naturalHeight
      const ctx = c.getContext('2d', { willReadFrequently: true })!
      ctx.drawImage(img, 0, 0)
      pixels.current = ctx
      setSize([c.width, c.height])
      // Anything painted while the window is still hidden can be lost, so it is painted again once it is visible.
      const again = () => { if (!old) ctx.drawImage(img, 0, 0) }
      call('overlay_ready', { index, token }).then(() => { again(); requestAnimationFrame(again); for (const ms of [60, 200, 500]) setTimeout(again, ms) }, () => {})
    }, () => { if (!old) close('cancel_capture') })
    return () => { old = true }
  }, [token, index, close])

  const k: Pt = [size[0] / view[0], size[1] / view[1]]
  const point = (e: PointerEvent): Pt => [Math.max(0, Math.min(size[0], e.clientX * k[0])), Math.max(0, Math.min(size[1], e.clientY * k[1]))]
  const under = (p: Pt) => st?.windows.find((w) => p[0] >= w.x && p[0] < w.x + w.w && p[1] >= w.y && p[1] < w.y + w.h)
  const hex = (p: Pt) => {
    const d = pixels.current?.getImageData(Math.min(size[0] - 1, Math.floor(p[0])), Math.min(size[1] - 1, Math.floor(p[1])), 1, 1).data
    return d ? '#' + [d[0], d[1], d[2]].map((v) => v.toString(16).padStart(2, '0')).join('').toUpperCase() : ''
  }
  const finish = (r: { x: number; y: number; w: number; h: number; id?: number }, points?: Pt[]) =>
    video || mode === 'scroll' ? close('choose_recording', { scroll: !video, index, rect: [Math.round(r.x), Math.round(r.y), Math.round(r.w), Math.round(r.h)], window: video ? r.id ?? null : null }) : close('finish_region', { index, rect: [Math.round(r.x), Math.round(r.y), Math.round(r.w), Math.round(r.h)], points: points ?? null, readText: mode === 'text' })

  const choose = (id: Mode | 'full') => { if (id === 'full') finish({ x: 0, y: 0, w: size[0], h: size[1] }); else { toMode(id); emit('mode', id) } }
  /** A whole screen for a recording. */
  const screen = (n: number) => close('choose_recording', { index: n, rect: [0, 0, 1 << 20, 1 << 20], window: null })
  // Number keys and Esc come from the Rust side, so they work even when another program has the keyboard.
  useEvent('key', (n) => {
    if (!st) return
    if (!video) { const m = MODES[Number(n) - 1]; if (m) choose(m[0]); return }
    const m = REC[Number(n) - 1]
    if (m === 'full') screen(index); else if (m) choose(m as Mode)
  })

  useEffect(() => {
    const c = loupe.current?.getContext('2d'), src = pixels.current
    if (!c || !src || !at) return
    c.imageSmoothingEnabled = false
    c.fillStyle = '#16181D'; c.fillRect(0, 0, 110, 110)
    c.drawImage(src.canvas, Math.floor(at[0]) - 5, Math.floor(at[1]) - 5, 11, 11, 0, 0, 110, 110)
    c.strokeStyle = '#16181D'; c.lineWidth = 3; c.strokeRect(50, 50, 10, 10)
    c.strokeStyle = '#FFFFFF'; c.lineWidth = 1.5; c.strokeRect(50, 50, 10, 10)
  }, [at])

  /** The size of the plain area under the mouse, in both directions. */
  const reach = (p: Pt) => {
    const g = pixels.current
    if (!g) return null
    const x = Math.min(size[0] - 1, Math.floor(p[0])), y = Math.min(size[1] - 1, Math.floor(p[1]))
    const [x0, x1] = run1(g.getImageData(0, y, size[0], 1).data, x), [y0, y1] = run1(g.getImageData(x, 0, 1, size[1]).data, y)
    return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
  }
  if (!st) return null
  const gap = mode === 'measure' && !drag && at ? reach(at) : null
  const r = mode === 'window' ? at && under(at) : drag && mode !== 'free' ? box(drag) : null
  const css = r && { left: r.x / k[0], top: r.y / k[1], width: r.w / k[0], height: r.h / k[1] }

  return (
    <div
      className="overlay"
      onContextMenu={() => close('cancel_capture')}
      onPointerDown={(e) => {
        if (e.button) return
        const p = point(e)
        if (mode === 'window') { const w = under(p); if (w) finish(w) } else if (mode === 'color') close('finish_color', { hex: hex(p) })
        else { e.currentTarget.setPointerCapture(e.pointerId); setDrag([p, p]) }
      }}
      onPointerMove={(e) => {
        const p = point(e)
        if (mode === 'window' || mode === 'color' || (mode === 'measure' && !drag)) setAt(p)
        else if (drag) setDrag(mode === 'free' ? [...drag, p] : [drag[0], p])
      }}
      onPointerLeave={() => setAt(null)}
      onPointerUp={(e) => {
        if (!drag) return
        const pts: Pt[] = mode === 'free' ? drag : [drag[0], point(e)], b = box(pts)
        if (mode === 'measure') {
          const m = b.w < 4 && b.h < 4 ? reach(point(e)) : b
          setDrag(null)
          if (m) close('finish_measure', { text: sizeText(m) })
          return
        }
        if (b.w < 4 || b.h < 4) setDrag(null); else finish(b, mode === 'free' ? pts : undefined)
      }}
    >
      {/* A canvas and not an image: an image may be decoded only after the window is already visible. */}
      <canvas ref={shot} />
      {css ? <div className="cut" style={css} /> : mode !== 'color' && mode !== 'measure' && <div className="dim" />}
      {css && <div className="measure" style={{ left: css.left, top: css.top > 40 ? css.top - 34 : css.top + 8 }}>{Math.round(r!.w)} × {Math.round(r!.h)}</div>}
      {gap && at && <>
        <div className="reach" style={{ left: gap.x / k[0], top: at[1] / k[1], width: gap.w / k[0], height: 1 }} />
        <div className="reach tall" style={{ left: at[0] / k[0], top: gap.y / k[1], width: 1, height: gap.h / k[1] }} />
        <div className="measure" style={{ left: Math.min(at[0] / k[0] + 14, view[0] - 110), top: Math.min(at[1] / k[1] + 14, view[1] - 34) }}>{sizeText(gap)}</div>
      </>}
      {mode === 'free' && drag && <svg viewBox={`0 0 ${size[0]} ${size[1]}`} preserveAspectRatio="none"><polygon points={drag.join(' ')} fill="rgb(255 255 255 / .25)" stroke="#fff" strokeWidth={2.5 * k[0]} /></svg>}
      {mode === 'color' && at && (
        <div className="picker" style={{ left: Math.min(at[0] / k[0] + 20, view[0] - 140), top: Math.min(at[1] / k[1] + 20, view[1] - 170) }}>
          <canvas ref={loupe} width={110} height={110} />
          <span><i style={{ background: hex(at) }} />{hex(at)}</span>
        </div>
      )}
      {video && st.screens > 1 && !st.active && !drag && mode !== 'window' && <button className={lit === index ? 'whole lit' : 'whole'} onPointerDown={(e) => e.stopPropagation()} onClick={() => screen(index)}><Icon name="full" size={22} />{tr('Record screen {0}', index + 1)}</button>}
      {lit === index && <div className="lit" />}
      {st.active && !drag && video && (
        <div className="bar" onPointerDown={(e) => e.stopPropagation()} onPointerMove={(e) => e.stopPropagation()} onPointerEnter={() => setAt(null)}>
          <div>
            <button className="icon" aria-label={tr('Area')} title={tr('Record an area (1)')} aria-pressed={mode === 'area'} onClick={() => choose('area')}><Icon name="area" /></button>
            <button className="icon" aria-label={tr('Window')} title={tr('Record one window (2)')} aria-pressed={mode === 'window'} onClick={() => choose('window')}><Icon name="window" /></button>
            {st.screens < 2 ? <button className="icon" aria-label={tr('Full screen')} title={tr('Record the whole screen (3)')} onClick={() => screen(index)}><Icon name="full" /></button>
              : Array.from({ length: st.screens }, (_, n) => <button key={n} className="pill" title={tr('Record all of screen {0}', n + 1)} onPointerEnter={() => emit('lit', n)} onPointerLeave={() => emit('lit', -1)} onClick={() => { emit('lit', -1); screen(n) }}>{tr('Screen {0}', n + 1)}</button>)}
            <hr />
            <RecSettings />
            <hr />
            <button className="icon" aria-label={tr('Cancel')} title={tr('Cancel (Esc)')} onClick={() => close('cancel_capture')}><Icon name="x" size={16} /></button>
          </div>
          <p>{mode === 'window' ? tr('Click the window to record') : st.screens > 1 ? tr('Drag over the part to record, or choose a screen') : tr('Drag over the part to record, or choose the full screen')}</p>
        </div>
      )}
      {st.active && !drag && !video && (
        <div className="bar" onPointerDown={(e) => e.stopPropagation()} onPointerMove={(e) => e.stopPropagation()} onPointerEnter={() => setAt(null)}>
          <div>
            {MODES.map(([id, label, icon], i) => (
              <button key={id} className="icon" aria-label={tr(label)} title={`${tr(label)} (${i + 1})`} aria-pressed={mode === id} onClick={() => choose(id)}><Icon name={icon} /></button>
            ))}
            <hr />
            {(delays ? [3, 5, 10].map((n) => <button key={n} className="icon" aria-label={tr('Wait {0} seconds', n)} title={tr('Wait {0} seconds', n)} onClick={() => close('start_capture', { mode, delay: n })}>{tr('{0} s', n)}</button>)
              : <button className="icon" aria-label={tr('Delay')} title={tr('Wait a few seconds first')} onClick={() => setDelays(true)}><Icon name="timer" /></button>)}
            <button className="icon" aria-label={tr('Cancel')} title={tr('Cancel (Esc)')} onClick={() => close('cancel_capture')}><Icon name="x" size={16} /></button>
          </div>
          <p>{tr(HINT[mode])}</p>
        </div>
      )}
    </div>
  )
}

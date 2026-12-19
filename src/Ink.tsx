import { useCallback, useEffect, useLayoutEffect, useRef, useState, type PointerEvent } from 'react'
import { call, run, useEvent } from './api'
import { arrow } from './draw'

type Line = { tool: 'pen' | 'arrow'; color: string; pts: [number, number][] }

/** A clear sheet over the recorded area to draw on. What is drawn is in the video. */
export function Ink() {
  const canvas = useRef<HTMLCanvasElement>(null)
  const lines = useRef<Line[]>([])
  const [how, setHow] = useState<{ tool: 'pen' | 'arrow' | ''; color: string }>({ tool: '', color: '' })
  const paint = useCallback(() => {
    const c = canvas.current
    if (!c) return
    const d = devicePixelRatio, w = Math.round(innerWidth * d), h = Math.round(innerHeight * d)
    if (c.width !== w || c.height !== h) { c.width = w; c.height = h }
    const g = c.getContext('2d')!
    g.setTransform(1, 0, 0, 1, 0, 0); g.clearRect(0, 0, w, h); g.setTransform(d, 0, 0, d, 0, 0)
    g.lineCap = g.lineJoin = 'round'
    for (const l of lines.current) {
      g.strokeStyle = g.fillStyle = l.color; g.lineWidth = 4.5
      const p = l.pts, a = p[0], b = p[p.length - 1]
      if (l.tool === 'arrow') { if (p.length > 1) arrow(g, 'curve', { x: a[0], y: a[1] }, { x: b[0], y: b[1] }, 5, l.color); continue }
      g.beginPath(); g.moveTo(a[0], a[1])
      for (let i = 1; i < p.length - 1; i++) g.quadraticCurveTo(p[i][0], p[i][1], (p[i][0] + p[i + 1][0]) / 2, (p[i][1] + p[i + 1][1]) / 2)
      g.lineTo(b[0], b[1] + 0.01); g.stroke()
    }
  }, [])
  const load = useCallback(async () => {
    const r = await call<{ draw: 'pen' | 'arrow' | ''; ink: string } | null>('rec_state')
    const tool = r?.draw ?? ''
    // What is drawn stays when drawing ends, so it can be talked about. It goes with Clear or with the recording.
    if (!r) lines.current = []
    setHow((h) => h.tool === tool && h.color === (r?.ink ?? '') ? h : { tool, color: r?.ink ?? '' })
    paint()
  }, [paint])
  useEffect(() => { load(); addEventListener('resize', paint); return () => removeEventListener('resize', paint) }, [load, paint])
  useEvent('rec', load)
  useEvent('wipe', () => { lines.current = []; paint() })

  const at = (e: PointerEvent): [number, number] => [e.clientX, e.clientY]
  const now = useRef<Line | null>(null)
  return (
    <canvas ref={canvas} className={how.tool ? 'ink' : 'ink off'} onContextMenu={(e) => { e.preventDefault(); run('rec_do', { what: 'nodraw' }) }}
      onPointerDown={(e) => { if (e.button || !how.tool) return; e.currentTarget.setPointerCapture(e.pointerId); now.current = { tool: how.tool, color: how.color, pts: [at(e)] }; lines.current.push(now.current); paint() }}
      onPointerMove={(e) => { const l = now.current; if (!l) return; if (l.tool === 'arrow') l.pts = [l.pts[0], at(e)]; else l.pts.push(at(e)); paint() }}
      onPointerUp={() => { now.current = null }} onPointerCancel={() => { now.current = null }} />
  )
}

/** The shortcut that was just pressed */
export function Keys() {
  const [text, setText] = useState<[string, number]>(['', 0])
  const box = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => { if (box.current) run('keys_size', { w: box.current.offsetWidth, h: box.current.offsetHeight }) }, [text])
  useEvent('keys', (t) => setText((x) => [t as string, x[1] + 1]))
  return <div className="pressed">{text[0] && <div key={text[1]} ref={box}>{text[0].split(' + ').map((k, i) => <kbd key={i}>{k}</kbd>)}</div>}</div>
}

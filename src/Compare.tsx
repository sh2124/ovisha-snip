import { useEffect, useRef, useState } from 'react'
import { call, type Item } from './api'
import { tr } from './lang'
import { Icon } from './Icon'
import { differences, joinedBytes, view } from './join'

type How = 'slide' | 'both' | 'diff'
const HOW: [How, string][] = [['slide', 'Slider'], ['both', 'Side by side'], ['diff', 'Differences']]

/** Two pictures over each other with a slider, next to each other, or with what differs in orange. */
export function Compare({ pair, close }: { pair: [Item, Item]; close: () => void }) {
  const [how, setHow] = useState<How>('slide')
  const [[a, b], setPair] = useState(pair)
  const [pics, setPics] = useState<HTMLImageElement[] | null>(null)
  const [edge, setEdge] = useState(50)
  const [status, setStatus] = useState('')
  const film = useRef<HTMLDivElement>(null)
  const canvas = useRef<HTMLCanvasElement>(null)

  useEffect(() => {
    let gone = false
    Promise.all([view(a), view(b)]).then((p) => { if (!gone) setPics(p) }, (e) => setStatus(String(e)))
    return () => { gone = true }
  }, [a, b])
  useEffect(() => {
    const f = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); close() } }
    addEventListener('keydown', f, true)
    return () => removeEventListener('keydown', f, true)
  }, [close])
  useEffect(() => {
    const c = canvas.current
    if (how !== 'diff' || !pics || !c) { setStatus(''); return }
    const w = Math.max(...pics.map((p) => p.naturalWidth)), h = Math.max(...pics.map((p) => p.naturalHeight))
    c.width = w; c.height = h
    const g = c.getContext('2d', { willReadFrequently: true })!
    const read = (p: HTMLImageElement) => { g.clearRect(0, 0, w, h); g.drawImage(p, 0, 0); return g.getImageData(0, 0, w, h) }
    const first = read(pics[0]), second = read(pics[1])
    const share = differences(first.data, second.data)
    g.putImageData(second, 0, 0)
    setStatus(share === 0 ? 'The pictures are the same' : share < 0.001 ? 'Less than 0.1% is different' : `${(share * 100).toFixed(1)}% is different`)
  }, [how, pics])

  const slide = (e: React.PointerEvent) => {
    const r = film.current!.getBoundingClientRect()
    setEdge(Math.max(0, Math.min(100, (e.clientX - r.left) / r.width * 100)))
  }
  const maxW = pics ? Math.max(...pics.map((p) => p.naturalWidth)) : 1
  const shape = pics ? maxW / Math.max(...pics.map((p) => p.naturalHeight)) : 1
  const width = (i: number) => pics ? { width: `${pics[i].naturalWidth / maxW * 100}%` } : undefined

  return (
    <div className="compare" role="dialog" aria-label={tr('Compare two pictures')}>
      <header>
        <div className="seg">{HOW.map(([id, name]) => <button key={id} aria-pressed={how === id} onClick={() => setHow(id)}>{tr(name)}</button>)}</div>
        <span className="status" role="status">{tr(status)}</span>
        <button className="pill" onClick={() => setPair([b, a])}><Icon name="repeat" size={15} />{tr('Swap')}</button>
        <button className="pill" title={tr('Joins both in one new picture')} onClick={async () => {
          try { await call('add_frame', await joinedBytes([a, b], 'row')); setStatus('Copied, and saved in your library') } catch (e) { setStatus(String(e)) }
        }}><Icon name="join" size={15} />{tr('Save side by side')}</button>
        <button className="icon" aria-label={tr('Close')} title={tr('Close (Esc)')} onClick={close}><Icon name="x" size={16} /></button>
      </header>
      {pics && (how === 'both'
        ? <div className="two"><img src={pics[0].src} alt={tr('First picture')} crossOrigin="anonymous" /><img src={pics[1].src} alt={tr('Second picture')} crossOrigin="anonymous" /></div>
        : <div className="screen">
          <div className="film" ref={film} style={{ aspectRatio: shape, '--shape': shape, maxWidth: maxW } as React.CSSProperties}
            onPointerDown={(e) => { if (how === 'slide' && !e.button) { e.currentTarget.setPointerCapture(e.pointerId); slide(e) } }}
            onPointerMove={(e) => { if (how === 'slide' && e.buttons) slide(e) }}>
            {how === 'diff' ? <canvas ref={canvas} /> : <>
              <div className="under2"><img src={pics[1].src} alt={tr('Second picture')} style={width(1)} crossOrigin="anonymous" draggable={false} /></div>
              <div className="under2" style={{ clipPath: `inset(0 ${100 - edge}% 0 0)` }}><img src={pics[0].src} alt={tr('First picture')} style={width(0)} crossOrigin="anonymous" draggable={false} /></div>
              <div className="handle" style={{ left: `${edge}%` }} role="slider" tabIndex={0} aria-label={tr('Edge between the pictures')} aria-valuenow={Math.round(edge)}
                onKeyDown={(e) => { if (e.key === 'ArrowLeft') setEdge(Math.max(0, edge - 2)); else if (e.key === 'ArrowRight') setEdge(Math.min(100, edge + 2)) }}><i /></div>
            </>}
          </div>
        </div>)}
    </div>
  )
}

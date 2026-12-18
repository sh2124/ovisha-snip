import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { call, load as picture, pic, run, useEvent } from './api'

type S = { token: number; from: [number, number, number, number]; to: [number, number] }

/** A fresh capture lifts off the screen, then shrinks along a curve into the floating button. */
export function Fly() {
  const [s, setS] = useState<S | null>(null)
  const across = useRef<HTMLDivElement>(null), down = useRef<HTMLDivElement>(null), card = useRef<HTMLDivElement>(null), light = useRef<HTMLElement>(null)
  const face = useRef<HTMLCanvasElement>(null), img = useRef<HTMLImageElement | null>(null)
  const last = useRef(0)

  const load = useCallback(async () => {
    const n = await call<S | null>('fly_state')
    if (!n || n.token === last.current) return
    last.current = n.token
    const src = pic(`fly/${n.token}`)
    try { img.current = await picture(src) } catch { return run('fly_landed', { token: n.token }) }
    setS(n)
  }, [])
  useEffect(() => { load() }, [load])
  useEvent('fly', load)

  useLayoutEffect(() => {
    if (!s) return
    const { token, from: [x, y, w, h], to } = s
    // Drawn and not linked: the window shows at once, and nothing may still be loading then.
    const c = face.current!, i = img.current!, g = c.getContext('2d')!
    const paint = () => {
      const k = i.naturalWidth / w
      c.width = i.naturalWidth; c.height = Math.max(1, Math.min(i.naturalHeight, Math.round(h * k)))
      g.drawImage(i, 0, 0)
    }
    paint()
    const done = () => { setS(null); run('fly_landed', { token }) }
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) return done()
    let off = false
    call('fly_ready', { token }).then(() => requestAnimationFrame(() => {
      if (off || !card.current) return
      paint()
      const dx = to[0] - x - w / 2, dy = to[1] - y - h / 2, small = 22 / Math.max(w, h)
      const time = { duration: 600, fill: 'both' as const }
      // Left and right starts early, up and down follows: together that is a curve.
      across.current!.animate([{ transform: 'translateX(0)' }, { transform: 'translateX(0)', offset: 0.2, easing: 'cubic-bezier(.45,.05,.55,1)' }, { transform: `translateX(${dx}px)` }], time)
      down.current!.animate([{ transform: 'translateY(0)' }, { transform: 'translateY(-6px)', offset: 0.2, easing: 'cubic-bezier(.6,-.15,.75,.6)' }, { transform: `translateY(${dy}px)` }], time)
      light.current!.animate([{ opacity: 0.6 }, { opacity: 0 }], { duration: 200, fill: 'both', easing: 'ease-out' })
      const a = card.current.animate([
        { transform: 'scale(1)', opacity: 1 },
        { transform: `scale(${1 - Math.min(0.06, 24 / Math.max(w, h))})`, opacity: 1, offset: 0.2, easing: 'cubic-bezier(.5,0,.35,1)' },
        { transform: `scale(${Math.max(small * 3, 0.06)})`, opacity: 1, offset: 0.82 },
        { transform: `scale(${small})`, opacity: 0.3 },
      ], time)
      a.onfinish = done
    }), done)
    addEventListener('pointerdown', done)
    return () => { off = true; removeEventListener('pointerdown', done) }
  }, [s])

  if (!s) return null
  const [x, y, w, h] = s.from
  return (
    <div ref={across} className="fly" style={{ left: x, top: y, width: w, height: h }}>
      <div ref={down}><div ref={card} className="flying"><canvas ref={face} /><i ref={light} /></div></div>
    </div>
  )
}

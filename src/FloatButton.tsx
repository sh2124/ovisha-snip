import { useCallback, useEffect, useRef, useState, type PointerEvent } from 'react'
import { FLOAT_ACTIONS, keyText } from './actions'
import { call, run, useEvent, type Settings } from './api'
import { tr } from './lang'
import { Icon } from './Icon'

type Side = 'left' | 'right' | 'up' | 'down'
const BUTTON = 36, CLOSED = 56, CLOSE = 26

/** Click for a new snip, point at it for more, drag it anywhere. */
export function FloatButton() {
  const [set, setSet] = useState<Settings | null>(null)
  const [side, setSide] = useState<Side>('left')
  const [open, setOpen] = useState(false)
  const [moving, setMoving] = useState(false)
  /** Counts what arrived, so that the same animation can start again */
  const [caught, setCaught] = useState(0)
  const [tick, setTick] = useState(false)
  const press = useRef<{ x: number; y: number; drag: boolean } | null>(null)
  const sending = useRef(false)
  const timer = useRef(0)
  /** True from the moment it starts to open. Growing can briefly report that the mouse left. */
  const opening = useRef(false)

  const shut = useCallback(async () => {
    clearTimeout(timer.current)
    opening.current = false
    setOpen(false)
    setSide(await call<Side>('open_float', { length: 0 }))
  }, [])
  const load = useCallback(async () => { setSet((await call<{ settings: Settings }>('get_settings')).settings); shut() }, [shut])
  useEffect(() => { load() }, [load])
  useEvent('settings', load)
  useEvent('float', shut)
  useEvent('caught', () => { setCaught((n) => n + 1); setTick(true) })
  useEffect(() => { if (!caught) return; const t = setTimeout(() => setTick(false), 1300); return () => clearTimeout(t) }, [caught])
  if (!set) return null

  const buttons = FLOAT_ACTIONS.filter((a) => set.floatButtons.includes(a.id))
  const tip = (label: string, id: string) => tr(label) + (set.keys[id] ? ` (${keyText(set.keys[id])})` : '')
  const wait = (f: () => void, ms: number) => { clearTimeout(timer.current); timer.current = window.setTimeout(f, ms) }
  const enter = () => {
    if (opening.current || press.current) return clearTimeout(timer.current)
    // A short wait, so that it stays small when the mouse only passes over it.
    wait(async () => {
      opening.current = true
      const side = await call<Side>('open_float', { length: CLOSED + buttons.length * BUTTON + CLOSE })
      if (!opening.current) return
      setSide(side); setOpen(true)
    }, 140)
  }
  const go = (what: string) => { shut(); run('do_action', { what }) }

  const down = (e: PointerEvent) => {
    if (e.button) return
    clearTimeout(timer.current)
    e.currentTarget.setPointerCapture(e.pointerId)
    press.current = { x: e.screenX, y: e.screenY, drag: false }
    run('drag_float', { phase: 'start' })
  }
  const move = async (e: PointerEvent) => {
    const p = press.current
    if (!p || sending.current) return
    sending.current = true
    try {
      if (!p.drag && Math.hypot(e.screenX - p.x, e.screenY - p.y) > 4) {
        p.drag = true
        setMoving(true)
        await shut()
      }
      if (p.drag) await call('drag_float', { phase: 'move' })
    } finally { sending.current = false }
  }
  const up = async () => {
    const p = press.current
    press.current = null
    setMoving(false)
    if (!p) return
    if (p.drag) setSide(await call<Side>('drag_float', { phase: 'end' }))
    else go('area')
  }

  return (
    <div className={`float ${side} ${open ? 'open' : ''} ${moving ? 'moving' : ''} ${set.floatFade ? 'fade' : ''} ${tick ? 'caught' : ''}`}
      onPointerEnter={enter} onPointerLeave={() => { if (!press.current) { if (opening.current) wait(shut, 450); else clearTimeout(timer.current) } }} onContextMenu={(e) => { e.preventDefault(); shut(); run('open_settings', { tab: 'float' }) }}>
      {tick && <span key={caught} className="ring" />}
      <div className="pillbox">
        <button className="main" aria-label={tr('New snip')} title={open ? tip('New snip. Drag to move', 'area') : undefined} onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up} onLostPointerCapture={up}
          onKeyDown={(e) => { if (e.key === 'Enter') go('area') }}>{tick ? <Icon key={caught} name="check" /> : <><Icon name="area" /><i /></>}</button>
        {open && buttons.map((a) => <button key={a.id} aria-label={tr(a.label)} title={tip(a.label, a.id)} onClick={() => go(a.id)}><Icon name={a.icon} /></button>)}
        {open && <button className="off" aria-label={tr('Turn off the floating button')} title={tr('Turn off')} onClick={() => go('float')}><Icon name="x" /></button>}
      </div>
    </div>
  )
}

import { useEffect, useRef, useState } from 'react'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { call, pic } from './api'
import { tr } from './lang'
import { Icon } from './Icon'

const src = pic(`pin/${getCurrentWindow().label.split('-')[1]}`)

/** A snip that stays in front of everything. Drag to move, turn the wheel to change its size. */
export function Pin() {
  const [note, setNote] = useState('')
  // Moving starts with the mouse and not with the click, so that a double-click still works.
  const from = useRef<[number, number] | null>(null)
  const go = (what: string, by?: number) => call('pin_do', { what, by }).catch((e) => setNote(String(e)))
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === 'Escape' || e.key === 'Delete') go('close')
      else if (e.ctrlKey && e.key.toLowerCase() === 'c') go('copy').then(() => setNote('Copied'))
      else if (e.key === '+' || e.key === '=') go('zoom', 1.1)
      else if (e.key === '-') go('zoom', 1 / 1.1)
      else return
      e.preventDefault()
    }
    // One step at a time: the wheel can turn faster than a window can change.
    let busy = false
    const wheel = (e: WheelEvent) => { e.preventDefault(); if (busy || !e.deltaY) return; busy = true; go('zoom', e.deltaY < 0 ? 1.1 : 1 / 1.1).finally(() => { busy = false }) }
    addEventListener('keydown', key); addEventListener('wheel', wheel, { passive: false })
    return () => { removeEventListener('keydown', key); removeEventListener('wheel', wheel) }
  }, [])
  useEffect(() => { if (!note) return; const t = setTimeout(() => setNote(''), 2500); return () => clearTimeout(t) }, [note])
  return (
    <div className="pinned" onPointerDown={(e) => { from.current = e.button ? null : [e.screenX, e.screenY] }} onPointerUp={() => { from.current = null }}
      onPointerMove={(e) => { const f = from.current; if (f && Math.hypot(e.screenX - f[0], e.screenY - f[1]) > 3) { from.current = null; go('drag') } }} onDoubleClick={() => go('close')}>
      <img src={src} alt={tr('Pinned snip')} draggable={false} />
      {note && <p role="status">{tr(note)}</p>}
      <div onPointerDown={(e) => e.stopPropagation()} onPointerMove={(e) => e.stopPropagation()} onDoubleClick={(e) => e.stopPropagation()}>
        <button className="icon" aria-label={tr('Copy')} title={tr('Copy (Ctrl + C)')} onClick={() => go('copy').then(() => setNote('Copied'))}><Icon name="copy" size={15} /></button>
        <button className="icon" aria-label={tr('Mark up')} title={tr('Mark up')} onClick={() => go('edit')}><Icon name="pencil" size={15} /></button>
        <button className="icon" aria-label={tr('Close')} title={tr('Close (Esc or double-click)')} onClick={() => go('close')}><Icon name="x" size={15} /></button>
      </div>
    </div>
  )
}

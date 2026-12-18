import { useEffect, useRef, useState, type ReactNode } from 'react'

/** A button that opens a small sheet next to it. It closes on a click anywhere else, and on Esc. */
export function Menu({ button, children, className = '', label, up, disabled, keep }: { button: ReactNode; children: ReactNode | ((shut: () => void) => ReactNode); className?: string; label: string; up?: boolean; disabled?: boolean; keep?: boolean }) {
  const [open, setOpen] = useState(false)
  const ref = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!open) return
    const out = (e: Event) => { if (!ref.current?.contains(e.target as Node)) setOpen(false) }
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') { setOpen(false); e.stopPropagation() } }
    addEventListener('pointerdown', out, true); addEventListener('keydown', key, true)
    return () => { removeEventListener('pointerdown', out, true); removeEventListener('keydown', key, true) }
  }, [open])
  return (
    <div className="menu" ref={ref}>
      <button className={className} aria-label={label} title={label} aria-expanded={open} disabled={disabled} onClick={() => setOpen(!open)}>{button}</button>
      {open && <div className={up ? 'sheet up' : 'sheet'} onClick={() => { if (!keep) setOpen(false) }}>{typeof children === 'function' ? children(() => setOpen(false)) : children}</div>}
    </div>
  )
}

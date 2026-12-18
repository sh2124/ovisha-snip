export function Switch({ on, flip, label }: { on: boolean; flip: () => void; label: string }) {
  return <button className="switch" role="switch" aria-checked={on} aria-label={label} onClick={flip}><span /></button>
}

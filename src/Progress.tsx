import { useCallback, useMemo, useRef, useState } from 'react'
import { tr } from './lang'

/** How much of a slow job is done, and a guess of the time left from how fast it went so far. */
export function useProgress() {
  const [label, setLabel] = useState('')
  const [done, setDone] = useState(0)
  const began = useRef(0)
  const start = useCallback((what: string) => { began.current = performance.now(); setLabel(what); setDone(0) }, [])
  const at = useCallback((share: number) => setDone(Math.max(0, Math.min(1, share))), [])
  const stop = useCallback(() => { setLabel(''); setDone(0) }, [])
  return useMemo(() => ({ on: !!label, label, done, began, start, at, stop }), [label, done, start, at, stop])
}
export type ProgressState = ReturnType<typeof useProgress>

export function timeLeft(spent: number, share: number) {
  // Too early to say: the first moments are mostly starting up.
  if (share < 0.03 || spent < 700) return tr('Working out the time left')
  const s = Math.max(1, Math.round(spent * (1 - share) / share / 1000))
  return s < 60 ? tr('About {0} s left', s) : tr('About {0} min left', Math.round(s / 60))
}

export function Progress({ state }: { state: ProgressState }) {
  const pct = Math.round(state.done * 100)
  return (
    <span className="progress" role="progressbar" aria-label={tr(state.label)} aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
      <b>{tr(state.label)}</b>
      <span className="track"><i style={{ width: `${pct}%` }} /></span>
      <small>{pct}% · {timeLeft(performance.now() - state.began.current, state.done)}</small>
    </span>
  )
}

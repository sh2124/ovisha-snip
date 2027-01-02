import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { call, clock, run, useEvent } from './api'
import { locale, tr } from './lang'
import { Icon } from './Icon'

type Stage = 'ready' | 'count' | 'on' | 'steps' | 'scroll' | 'saving'
type State = { stage: Stage; ms: number; paused: boolean; frames: number; note: string; mic: boolean; system: boolean; cam: boolean; script: boolean; draw: '' | 'pen' | 'arrow'; ink: string; wait: number } | null

export function useRec() {
  const [st, setSt] = useState<State>(null)
  const load = useCallback(async () => setSt(await call<State>('rec_state')), [])
  useEffect(() => { load() }, [load])
  useEvent('rec', load)
  return [st, load] as const
}

const INKS = [['Orange', '#FF6A13'], ['Red', '#E0245E'], ['Blue', '#2F7BFF'], ['Green', '#12B76A'], ['White', '#FFFFFF']]

/** The control island at the top of the screen, like a notch. Windows leaves it out of the video and out of snips. */
export function Island() {
  const [st, load] = useRec()
  const [seen, setSeen] = useState(0)
  const box = useRef<HTMLDivElement>(null)
  const on = st?.stage === 'on'
  // A new look starts again with its opening animation.
  const look = st ? st.stage + (st.draw ? '-draw' : '') : ''
  useEffect(() => {
    if (!on) return setSeen(0)
    const t = setInterval(load, 250)
    return () => clearInterval(t)
  }, [on, load])
  useEffect(() => {
    if (!st?.frames || st.frames === seen) return
    const t = setTimeout(() => setSeen(st.frames), 1500)
    return () => clearTimeout(t)
  }, [st?.frames, seen])
  // The window is exactly as large as the island, so that nothing around it catches clicks.
  useLayoutEffect(() => {
    const b = box.current
    if (!b) return
    let last = ''
    const tell = () => {
      const w = Math.ceil(b.offsetWidth), h = Math.ceil(b.offsetHeight), key = `${w}x${h}`
      if (key !== last) { last = key; run('island_size', { w, h }) }
    }
    tell()
    const o = new ResizeObserver(tell)
    o.observe(b)
    return () => o.disconnect()
  }, [look])
  if (!st) return null
  const go = (what: string) => run('rec_do', { what })
  const tog = (what: 'cam' | 'script', icon: 'cam' | 'script', name: string) => <button className={st[what] ? 'icon' : 'icon out'} aria-pressed={st[what]} aria-label={name} title={st[what] ? tr('{0}: on', name) : tr('{0}: off', name)} onClick={() => go(what)}><Icon name={icon} /></button>
  return (
    <div className="island" ref={box} key={look}>
      {st.stage === 'count' ? <>
        <strong key={st.wait}>{st.wait}</strong>
        <span>{tr('Recording starts')}</span>
        <button className="pill" onClick={() => go('start')}>{tr('Start now')}</button>
        <button className="icon" aria-label={tr('Cancel')} title={tr('Cancel')} onClick={() => go('cancel')}><Icon name="x" size={15} /></button>
      </> : st.stage === 'steps' ? <>
        <i className={st.paused ? 'dot idle' : 'dot'} />{st.frames > 0 && <b className="count">{st.frames === 1 ? tr('1 step') : tr('{0} steps', st.frames)}</b>}
        <span>{st.paused ? tr('Paused') : st.frames ? '' : tr('Do your task now')}</span>
        <button className="icon" aria-label={st.paused ? tr('Continue') : tr('Pause')} title={st.paused ? tr('Continue') : tr('Pause. Clicks are not captured then')} onClick={() => go('pause')}><Icon name={st.paused ? 'play' : 'pause'} /></button>
        <button className="icon" aria-label={tr('Cancel')} title={tr('Cancel without a guide')} onClick={() => go('cancel')}><Icon name="x" size={15} /></button>
        <button className="end done" aria-label={tr('Done')} title={tr('Open the finished guide')} onClick={() => go('stop')}><Icon name="check" size={14} />{tr('Done')}</button>
      </> : st.stage === 'scroll' ? <>
        <i className="dot" /><span>{st.frames ? tr('{0} pixels long', st.frames.toLocaleString(locale())) : tr('Scrolling. Leave the mouse still')}</span>
        <button className="icon" aria-label={tr('Cancel')} title={tr('Cancel')} onClick={() => go('cancel')}><Icon name="x" size={15} /></button>
        <button className="end done" aria-label={tr('Done')} title={tr('That is enough (Esc)')} onClick={() => go('stop')}><Icon name="check" size={14} />{tr('Done')}</button>
      </> : st.stage === 'on' && st.draw ? <>
        <button className="icon" aria-label={tr('Pen')} title={tr('Pen')} aria-pressed={st.draw === 'pen'} onClick={() => go('pen')}><Icon name="pen" /></button>
        <button className="icon" aria-label={tr('Arrow')} title={tr('Arrow')} aria-pressed={st.draw === 'arrow'} onClick={() => go('arrow')}><Icon name="arrow" /></button>
        <div className="colors">{INKS.map(([name, hex]) => <button key={hex} aria-label={tr(name)} title={tr(name)} aria-pressed={st.ink === hex} onClick={() => go(hex)}><i style={{ background: hex }} /></button>)}</div>
        <button className="icon" aria-label={tr('Clear the drawing')} title={tr('Clear the drawing')} onClick={() => go('wipe')}><Icon name="wipe" /></button>
        <button className="end done" title={tr('Stop drawing. Clicks reach your programs again (Esc or right-click)')} onClick={() => go('nodraw')}><Icon name="check" size={14} />{tr('Done')}</button>
      </> : st.stage === 'saving' ? <><i className="dot idle" /><span>{tr('Saving')}</span></> : <>
        <i className={st.paused ? 'dot idle' : 'dot'} /><b>{clock(st.ms)}</b>
        {(st.frames > seen || st.note || st.paused) && <span className="note">{st.frames > seen ? tr('Saved') : st.paused ? tr('Paused') : tr(st.note)}</span>}
        <button className="icon" aria-label={st.paused ? tr('Continue') : tr('Pause')} title={st.paused ? tr('Continue') : tr('Pause')} onClick={() => go('pause')}><Icon name={st.paused ? 'play' : 'pause'} /></button>
        <button className="icon" aria-label={tr('Snip')} title={tr('Take a snip. The recording goes on')} onClick={() => go('snip')}><Icon name="area" /></button>
        <button className="icon" aria-label={tr('Draw on the screen')} title={tr('Draw on the screen')} onClick={() => go('pen')}><Icon name="pencil" /></button>
        {tog('cam', 'cam', tr('Camera'))}
        {tog('script', 'script', tr('Teleprompter'))}
        <button className="end" aria-label={tr('Stop')} title={tr('Stop and save')} onClick={() => go('stop')}><Icon name="stop" size={14} fill />{tr('Stop')}</button>
      </>}
    </div>
  )
}

const SCRIPT = { text: '', size: 24, speed: 15 }

/** Text to read aloud while recording. It scrolls by itself and is never in the video. */
export function Script() {
  const [s, setS] = useState(SCRIPT)
  const [stage, setStage] = useState('')
  const [rolling, setRolling] = useState(false)
  const read = useRef<HTMLDivElement>(null)
  const was = useRef('')
  const text = useRef('')
  text.current = s.text
  useEffect(() => { call<string | null>('get_kept', { what: 'script' }).then((v) => { if (v) try { setS({ ...SCRIPT, ...JSON.parse(v) }) } catch { /* an old or broken copy */ } }) }, [])
  const save = (p: Partial<typeof SCRIPT>) => { const n = { ...s, ...p }; setS(n); run('set_kept', { what: 'script', value: JSON.stringify(n) }) }
  const load = useCallback(async () => {
    const r = await call<State>('rec_state'), now = r?.stage ?? ''
    if (now !== was.current) { if (read.current) read.current.scrollTop = 0; was.current = now; setRolling(now === 'on' && !!text.current) }
    else if (now === 'on' && r?.paused) setRolling(false)
    setStage(now)
  }, [])
  useEffect(() => { load() }, [load])
  useEvent('rec', load)
  const live = stage === 'on' || stage === 'count'
  useEffect(() => {
    if (!rolling || !live) return
    let f = 0, t = performance.now(), top = read.current?.scrollTop ?? 0
    const step = (now: number) => {
      const d = read.current
      if (d) {
        // Scrolling by hand moves the place to read from.
        if (Math.abs(d.scrollTop - top) > 3) top = d.scrollTop
        top += (now - t) / 1000 * s.speed * s.size / 24; t = now; d.scrollTop = top
      }
      f = requestAnimationFrame(step)
    }
    f = requestAnimationFrame(step)
    return () => cancelAnimationFrame(f)
  }, [rolling, live, s.speed, s.size])
  return (
    <div className="script">
      <header onPointerDown={(e) => { if (!e.button && !(e.target as HTMLElement).closest('button')) run('cam_do', { what: 'drag' }) }}>
        <Icon name="grip" size={15} /><b>{tr('Teleprompter')}</b><small>{tr('Not in the video')}</small><i />
        {stage === 'on' && s.text && <button className="icon" aria-label={rolling ? tr('Pause') : tr('Scroll')} title={rolling ? tr('Pause the text') : tr('Scroll the text')} onClick={() => setRolling(!rolling)}><Icon name={rolling ? 'pause' : 'play'} size={15} fill={!rolling} /></button>}
        <button className="icon" aria-label={tr('Slower')} title={tr('Slower')} disabled={s.speed <= 5} onClick={() => save({ speed: s.speed - 5 })}>−</button>
        <span title={tr('Speed')}>{Math.round(s.speed / 5)}</span>
        <button className="icon" aria-label={tr('Faster')} title={tr('Faster')} disabled={s.speed >= 100} onClick={() => save({ speed: s.speed + 5 })}>+</button>
        <button className="icon small" aria-label={tr('Smaller text')} title={tr('Smaller text')} disabled={s.size <= 14} onClick={() => save({ size: s.size - 2 })}>A</button>
        <button className="icon large" aria-label={tr('Larger text')} title={tr('Larger text')} disabled={s.size >= 60} onClick={() => save({ size: s.size + 2 })}>A</button>
        <button className="icon" aria-label={tr('Close')} title={tr('Close')} onClick={() => run('rec_do', { what: 'script' })}><Icon name="x" size={14} /></button>
      </header>
      {rolling && live ? <div className="read" ref={read} style={{ fontSize: s.size }}>{s.text || tr('There is no text yet.')}</div>
        : <textarea aria-label={tr('Your text')} placeholder={tr('Type or paste what you want to say. It scrolls by itself when the recording starts.')} value={s.text} style={{ fontSize: s.size }} onChange={(e) => save({ text: e.target.value })} />}
    </div>
  )
}

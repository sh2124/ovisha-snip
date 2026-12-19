import { useCallback, useEffect, useState } from 'react'
import { call, clock, run, useEvent } from './api'
import { Icon } from './Icon'

type State = { stage: 'ready' | 'on' | 'steps' | 'scroll' | 'saving'; ms: number; paused: boolean; frames: number; note: string; mic: boolean; system: boolean; cam: boolean; draw: '' | 'pen' | 'arrow'; ink: string } | null

function useRec() {
  const [st, setSt] = useState<State>(null)
  const load = useCallback(async () => setSt(await call<State>('rec_state')), [])
  useEffect(() => { load() }, [load])
  useEvent('rec', load)
  return [st, load] as const
}

const INKS = [['Orange', '#FF6A13'], ['Red', '#E0245E'], ['Blue', '#2F7BFF'], ['Green', '#12B76A'], ['White', '#FFFFFF']]

/** The small bar with Start, then the timer and Stop. */
export function RecBar() {
  const [st, load] = useRec()
  const [seen, setSeen] = useState(0)
  const on = st?.stage === 'on'
  useEffect(() => {
    if (!on) return setSeen(0)
    const t = setInterval(load, 200)
    return () => clearInterval(t)
  }, [on, load])
  useEffect(() => {
    if (!st?.frames || st.frames === seen) return
    const t = setTimeout(() => setSeen(st.frames), 1500)
    return () => clearTimeout(t)
  }, [st?.frames, seen])
  if (!st) return null
  const go = (what: string) => run('rec_do', { what })
  const tog = (what: 'mic' | 'system' | 'cam', icon: 'mic' | 'sound' | 'cam', name: string) => <button className={st[what] ? 'icon' : 'icon out'} aria-pressed={st[what]} aria-label={name} title={`${name}: ${st[what] ? 'on' : 'off'}`} onClick={() => go(what)}><Icon name={icon} /></button>
  return (
    <div className="rec">
      {st.stage === 'ready' ? <>
        {tog('mic', 'mic', 'Microphone')}{tog('system', 'sound', 'Computer sound')}{tog('cam', 'cam', 'Camera')}
        <button className="go" onClick={() => go('start')}><i />Start recording</button>
        <button className="icon" aria-label="Cancel" title="Cancel" onClick={() => go('cancel')}><Icon name="x" size={15} /></button>
      </> : st.stage === 'steps' ? <>
        <i className={st.paused ? 'dot idle' : 'dot'} />{st.frames > 0 && <b className="count">{st.frames === 1 ? '1 step' : `${st.frames} steps`}</b>}
        <span>{st.paused ? 'Paused' : st.frames ? '' : 'Do your task now'}</span>
        <button className="icon" aria-label={st.paused ? 'Continue' : 'Pause'} title={st.paused ? 'Continue' : 'Pause. Clicks are not captured then'} onClick={() => go('pause')}><Icon name={st.paused ? 'play' : 'pause'} /></button>
        <button className="icon" aria-label="Cancel" title="Cancel without a guide" onClick={() => go('cancel')}><Icon name="x" size={15} /></button>
        <button className="end done" aria-label="Done" title="Open the finished guide" onClick={() => go('stop')}><Icon name="check" size={14} />Done</button>
      </> : st.stage === 'scroll' ? <>
        <i className="dot" /><span>{st.frames ? `${st.frames.toLocaleString()} pixels long` : 'Scrolling. Leave the mouse still'}</span>
        <button className="icon" aria-label="Cancel" title="Cancel" onClick={() => go('cancel')}><Icon name="x" size={15} /></button>
        <button className="end done" aria-label="Done" title="That is enough (Esc)" onClick={() => go('stop')}><Icon name="check" size={14} />Done</button>
      </> : st.stage === 'on' && st.draw ? <>
        <button className="icon" aria-label="Pen" title="Pen" aria-pressed={st.draw === 'pen'} onClick={() => go('pen')}><Icon name="pen" /></button>
        <button className="icon" aria-label="Arrow" title="Arrow" aria-pressed={st.draw === 'arrow'} onClick={() => go('arrow')}><Icon name="arrow" /></button>
        <div className="colors">{INKS.map(([name, hex]) => <button key={hex} aria-label={name} title={name} aria-pressed={st.ink === hex} onClick={() => go(hex)}><i style={{ background: hex }} /></button>)}</div>
        <button className="icon" aria-label="Clear the drawing" title="Clear the drawing" onClick={() => go('wipe')}><Icon name="wipe" /></button>
        <span />
        <button className="end done" title="Stop drawing (Esc)" onClick={() => go('nodraw')}><Icon name="check" size={14} />Done</button>
      </> : st.stage === 'saving' ? <p>Saving</p> : <>
        <i className={st.paused ? 'dot idle' : 'dot'} /><b>{clock(st.ms)}</b>
        <span>{st.frames > seen ? 'Saved' : st.note || (st.paused ? 'Paused' : '')}</span>
        <button className="icon" aria-label="Draw on the screen" title="Draw on the screen" onClick={() => go('pen')}><Icon name="pencil" /></button>
        <button className="icon" aria-label="Save a picture of this moment" title="Save a picture of this moment" onClick={() => go('frame')}><Icon name="photo" /></button>
        <button className="icon" aria-label={st.paused ? 'Continue' : 'Pause'} title={st.paused ? 'Continue' : 'Pause'} onClick={() => go('pause')}><Icon name={st.paused ? 'play' : 'pause'} /></button>
        <button className="end" aria-label="Stop" title="Stop and save" onClick={() => go('stop')}><Icon name="stop" size={14} fill />Stop</button>
      </>}
    </div>
  )
}

/** The line around what is being recorded. It is never in the video. */
export function Frame() {
  const [st] = useRec()
  return <div className={`around ${st?.stage === 'on' && !st.paused ? 'live' : ''}`} />
}

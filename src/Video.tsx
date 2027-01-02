import { useCallback, useEffect, useRef, useState, type PointerEvent } from 'react'
import { blob, call, clock, pic, run, thumb, useEvent, type Item } from './api'
import { tr } from './lang'
import { Icon } from './Icon'
import { Menu } from './Menu'
import { Progress, useProgress } from './Progress'
import type { TabProps } from './Tabs'

/** One piece of a video in the edit: seconds `from` to `to` of recording `id`, played at `speed`, with blurred rectangles (shares of the picture). */
export type Part = { key: number; id: number; from: number; to: number; speed: number; blur: [number, number, number, number][] }
const FRAME = 1 / 30
const SPEEDS = [0.5, 1, 1.5, 2, 4]
/** The shortest part, in seconds */
const SHORTEST = 0.2
const length = (p: Part) => (p.to - p.from) / p.speed
const total = (ps: Part[]) => ps.reduce((t, p) => t + length(p), 0)

/** Which part plays at `t` seconds of the edit, and where in its recording. */
export function partAt(ps: Part[], t: number) {
  let start = 0
  for (let i = 0; i < ps.length; i++) {
    const l = length(ps[i])
    if (t < start + l || i === ps.length - 1) return { i, start, at: Math.min(ps[i].to, ps[i].from + Math.max(0, t - start) * ps[i].speed) }
    start += l
  }
  return { i: 0, start: 0, at: 0 }
}
/** Cuts the part under `t` in two. Unchanged when `t` is too close to an end. */
export function split(ps: Part[], t: number, key: number) {
  const { i, at } = partAt(ps, t), p = ps[i]
  if (!p || at - p.from < SHORTEST || p.to - at < SHORTEST) return ps
  return [...ps.slice(0, i), { ...p, to: at }, { ...p, key, from: at, blur: p.blur.map((b) => [...b] as Part['blur'][0]) }, ...ps.slice(i + 1)]
}
const swap = (ps: Part[], i: number, by: number) => { const r = [...ps], j = i + by; if (j < 0 || j >= ps.length) return ps; [r[i], r[j]] = [r[j], r[i]]; return r }

/** One video element per recording in the edit. Falls back to a downloaded copy when the stream is refused. */
function Player({ id, shown, keep, fail }: { id: number; shown: boolean; keep: (v: HTMLVideoElement | null) => void; fail: (why: string) => void }) {
  const [src, setSrc] = useState(pic(`video/${id}`))
  const tried = useRef(false)
  return <video ref={keep} hidden={!shown} src={src} crossOrigin="anonymous" preload="auto" playsInline onError={async () => {
    if (tried.current) return fail('This video cannot be played here')
    tried.current = true
    const r = await fetch(pic(`video/${id}`)).catch(() => null)
    if (r?.ok) setSrc(URL.createObjectURL(await r.blob())); else fail('The video file is missing')
  }} />
}

export function Video({ id, active }: TabProps) {
  const [it, setIt] = useState<Item | null>(null)
  const [parts, setPartsNow] = useState<Part[]>([])
  const [chosen, setChosen] = useState(0)
  const [playing, setPlaying] = useState(false)
  const [now, setNow] = useState(0)
  const [blurring, setBlurring] = useState(false)
  const [drawn, setDrawn] = useState<Part['blur'][0] | null>(null)
  const [others, setOthers] = useState<Item[]>([])
  const [status, setStatus] = useState('')
  const [busy, setBusy] = useState<'' | 'video' | 'gif' | 'other'>('')
  const progress = useProgress()
  const players = useRef<Record<number, HTMLVideoElement | null>>({})
  const line = useRef<HTMLDivElement>(null)
  const places = useRef<HTMLDivElement>(null)
  const hold = useRef<{ what: 'at' | 'a' | 'b'; x: number; part: Part; scale: number } | null>(null)
  const undo = useRef<Part[][]>([])
  const nextKey = useRef(2)
  const stopGif = useRef(false)
  const state = useRef({ parts, now })
  state.current = { parts, now }

  const whole = useCallback((i: Item): Part => ({ key: 1, id: i.id, from: 0, to: i.ms / 1000, speed: 1, blur: [] }), [])
  useEffect(() => { call<Item>('get_item', { id }).then((i) => { setIt(i); setPartsNow([whole(i)]); setChosen(1) }, (e) => setStatus(String(e))) }, [id, whole])

  const end = total(parts), here = partAt(parts, now), playingPart = parts[here.i]
  const part = parts.find((p) => p.key === chosen) ?? playingPart
  const changed = !!it && JSON.stringify(parts) !== JSON.stringify([{ ...whole(it), key: parts[0]?.key }])
  const shape = it ? it.w / it.h : 1

  const setParts = useCallback((ps: Part[], keep = true) => { if (ps !== state.current.parts) { if (keep) undo.current.push(state.current.parts); setPartsNow(ps) } }, [])
  const seek = useCallback((ps: Part[], t: number) => {
    const c = Math.max(0, Math.min(total(ps), t)), w = partAt(ps, c), v = players.current[ps[w.i]?.id]
    if (v && Math.abs(v.currentTime - w.at) > 0.001) v.currentTime = w.at
    setNow(c)
  }, [])
  const pause = useCallback(() => { for (const v of Object.values(players.current)) v?.pause(); setPlaying(false) }, [])
  useEffect(() => { if (!active) pause() }, [active, pause])
  const jump = useCallback((t: number) => { pause(); seek(state.current.parts, t) }, [pause, seek])

  // Plays the parts one after another, each at its own speed.
  useEffect(() => {
    if (!playing) return
    let frame = 0, i = partAt(state.current.parts, state.current.now).i
    const start = (p: Part, at: number) => {
      const v = players.current[p.id]
      if (!v) return
      if (Math.abs(v.currentTime - at) > 0.05) v.currentTime = at
      v.playbackRate = p.speed
      v.play().catch((e) => { if (e?.name !== 'AbortError') { setStatus('This video cannot be played here'); setPlaying(false) } })
    }
    const w = partAt(state.current.parts, state.current.now)
    start(state.current.parts[w.i], w.at)
    const tick = () => {
      const ps = state.current.parts, p = ps[i], v = p && players.current[p.id]
      if (!p || !v) return setPlaying(false)
      const before = ps.slice(0, i).reduce((t, x) => t + length(x), 0)
      if (!v.seeking && (v.currentTime >= p.to - 0.015 || v.ended)) {
        const next = ps[i + 1]
        // The next part continues the same recording: only the speed changes, so there is no jump.
        if (next && next.id === p.id && Math.abs(next.from - p.to) < 0.001 && !v.ended) v.playbackRate = next.speed
        else { v.pause(); if (next) start(next, next.from) }
        if (!next) { setNow(total(ps)); return setPlaying(false) }
        i++
        setNow(before + length(p))
      } else if (!v.seeking) setNow(before + Math.max(0, v.currentTime - p.from) / p.speed)
      frame = requestAnimationFrame(tick)
    }
    frame = requestAnimationFrame(tick)
    return () => { cancelAnimationFrame(frame); for (const v of Object.values(players.current)) v?.pause() }
  }, [playing])

  const toggle = useCallback(() => {
    if (playing) return pause()
    if (state.current.now >= total(state.current.parts) - 0.05) seek(state.current.parts, 0)
    setTimeout(() => setPlaying(true))
  }, [playing, pause, seek])
  const cut = useCallback(() => {
    const { parts: ps, now: t } = state.current, key = nextKey.current++, r = split(ps, t, key)
    if (r === ps) return setStatus('Move the orange line to the place where you want to split')
    setParts(r); setChosen(key); setStatus('')
  }, [setParts])
  const drop = useCallback((key: number) => {
    const ps = state.current.parts
    if (ps.length < 2) return setStatus('Split the video first, then remove a part')
    const at = ps.findIndex((p) => p.key === key), r = ps.filter((p) => p.key !== key)
    setParts(r); setChosen(r[Math.min(at, r.length - 1)].key); pause()
    seek(r, r.slice(0, at).reduce((t, p) => t + length(p), 0)); setStatus('')
  }, [setParts, pause, seek])
  const back = useCallback(() => {
    const ps = undo.current.pop()
    if (!ps) return
    pause(); setPartsNow(ps); setChosen((k) => ps.some((p) => p.key === k) ? k : ps[0].key); seek(ps, state.current.now); setStatus('')
  }, [pause, seek])
  const change = (key: number, p: Partial<Part>) => setParts(parts.map((x) => x.key === key ? { ...x, ...p } : x))

  useEffect(() => {
    if (!active) return
    const f = (e: KeyboardEvent) => {
      if (busy || (e.target as HTMLElement).closest('input, textarea')) return
      const k = e.key.toLowerCase()
      if (e.ctrlKey && k === 'z') back()
      else if (e.ctrlKey || e.altKey) return
      else if (k === ' ') toggle()
      else if (k === 's') cut()
      else if (k === 'delete') drop(chosen)
      else if (k === 'escape') setBlurring(false)
      else if (k === 'arrowleft') jump(state.current.now - (e.shiftKey ? 1 : FRAME))
      else if (k === 'arrowright') jump(state.current.now + (e.shiftKey ? 1 : FRAME))
      else return
      e.preventDefault()
    }
    addEventListener('keydown', f)
    return () => removeEventListener('keydown', f)
  }, [active, busy, toggle, jump, cut, drop, back, chosen])

  // Dragging on the timeline: the orange line, or a handle that trims the chosen part.
  const move = (e: PointerEvent) => {
    const h = hold.current
    if (!h) return
    const r = line.current!.getBoundingClientRect()
    if (h.what === 'at') return seek(parts, (e.clientX - r.left) / r.width * end)
    const longest = (others.find((o) => o.id === h.part.id) ?? it!).ms / 1000, by = (e.clientX - h.x) * h.scale * h.part.speed
    const p = h.what === 'a' ? { ...h.part, from: Math.max(0, Math.min(h.part.to - SHORTEST, h.part.from + by)) } : { ...h.part, to: Math.min(longest, Math.max(h.part.from + SHORTEST, h.part.to + by)) }
    const ps = parts.map((x) => x.key === p.key ? p : x), i = ps.indexOf(p)
    setPartsNow(ps)
    const before = ps.slice(0, i).reduce((t, x) => t + length(x), 0)
    seek(ps, h.what === 'a' ? before : before + length(p) - 0.001)
  }
  const grab = (what: 'at' | 'a' | 'b', p?: Part) => (e: PointerEvent) => {
    if (e.button || busy) return
    e.stopPropagation()
    line.current!.setPointerCapture(e.pointerId)
    pause()
    if (what !== 'at') undo.current.push(parts)
    hold.current = { what, x: e.clientX, part: p ?? playingPart, scale: end / line.current!.clientWidth }
    if (what === 'at') {
      move(e)
      const r = line.current!.getBoundingClientRect()
      setChosen(parts[partAt(parts, (e.clientX - r.left) / r.width * end).i].key)
    } else setChosen(p!.key)
  }
  const spot = (e: PointerEvent): [number, number] => {
    const r = places.current!.getBoundingClientRect()
    return [Math.max(0, Math.min(1, (e.clientX - r.left) / r.width)), Math.max(0, Math.min(1, (e.clientY - r.top) / r.height))]
  }
  const drawFrom = useRef<[number, number] | null>(null), drew = useRef(false)
  const rect = (e: PointerEvent): Part['blur'][0] | null => {
    const a = drawFrom.current
    if (!a) return null
    const b = spot(e)
    return [Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.abs(a[0] - b[0]), Math.abs(a[1] - b[1])]
  }

  useEvent('edited', (p) => progress.at(Number(p) / 100))
  const render = async () => {
    const out = await call<number>('edit_video', { parts: parts.map((p) => ({ id: p.id, from: Math.round(p.from * 1000), to: Math.round(p.to * 1000), speed: p.speed, blur: p.blur })) })
    undo.current = []
    return out
  }
  const job = async (kind: 'video' | 'gif' | 'other', what: string, work: () => Promise<string>) => {
    pause(); setBlurring(false); setBusy(kind); setStatus('')
    if (what) progress.start(what)
    try { setStatus(await work()) } catch (e) { setStatus(String(e)) }
    progress.stop(); setBusy('')
  }
  const fresh = () => { if (it) { setPartsNow([whole(it)]); setChosen(1); seek([whole(it)], 0) } }
  const saveNew = () => job('video', 'Saving the video', async () => { const n = await render(); await call('open_editor', { id: n }); fresh(); return 'Saved as a new video. This one is unchanged.' })
  const result = async () => changed ? await render() : id

  /** Draws the edit at `t` seconds, blur included, into a picture of `w` × `h`. */
  const paint = async (g: CanvasRenderingContext2D, t: number, w: number, h: number) => {
    const at = partAt(parts, t), p = parts[at.i], v = players.current[p.id]!
    if (Math.abs(v.currentTime - at.at) > 0.001) {
      const seeked = new Promise((ok) => v.addEventListener('seeked', ok, { once: true }))
      v.currentTime = Math.min(at.at, (v.duration || at.at) - 0.02)
      await seeked
    }
    const k = Math.min(w / v.videoWidth, h / v.videoHeight), vw = v.videoWidth * k, vh = v.videoHeight * k, x = (w - vw) / 2, y = (h - vh) / 2
    g.fillStyle = '#000'; g.fillRect(0, 0, w, h); g.drawImage(v, x, y, vw, vh)
    for (const [bx, by, bw, bh] of p.blur) {
      const small = document.createElement('canvas'), block = Math.max(6, v.videoHeight / 45)
      small.width = Math.max(1, Math.round(bw * v.videoWidth / block)); small.height = Math.max(1, Math.round(bh * v.videoHeight / block))
      const s = small.getContext('2d')!
      s.imageSmoothingQuality = 'high'
      s.drawImage(v, bx * v.videoWidth, by * v.videoHeight, bw * v.videoWidth, bh * v.videoHeight, 0, 0, small.width, small.height)
      g.drawImage(small, x + bx * vw, y + by * vh, bw * vw, bh * vh)
    }
  }
  const saveFrame = () => job('other', '', async () => {
    const c = document.createElement('canvas')
    c.width = it!.w; c.height = it!.h
    await paint(c.getContext('2d')!, now, c.width, c.height)
    await call('add_frame', new Uint8Array(await (await blob(c)).arrayBuffer()))
    return 'Picture copied and saved in your library.'
  })
  const gif = (save: boolean) => job('gif', 'Making the GIF', async () => {
    const k = Math.min(1, 800 / it!.w), w = Math.round(it!.w * k), h = Math.round(it!.h * k), frames = Math.max(1, Math.floor(end * 10)), was = now
    const c = document.createElement('canvas')
    c.width = w; c.height = h
    const g = c.getContext('2d', { willReadFrequently: true })!
    g.imageSmoothingQuality = 'high'
    stopGif.current = false
    await call('gif_start', { w, h })
    for (let f = 0; f < frames; f++) {
      if (stopGif.current) { seek(parts, was); return 'Cancelled.' }
      await paint(g, f / 10, w, h)
      await call('gif_frame', new Uint8Array(g.getImageData(0, 0, w, h).data.buffer), { headers: { 'x-time': '10' } })
      progress.at((f + 1) / frames)
    }
    const done = await call<boolean>('gif_end', { save })
    seek(parts, was)
    return done ? save ? 'GIF saved.' : 'GIF copied. Paste it as a file.' : ''
  })

  const loadOthers = useCallback(() => call<{ items: Item[] }>('list_items').then((r) => setOthers(r.items.filter((i) => i.kind === 'video')), () => {}), [])
  useEffect(() => { if (active) loadOthers() }, [active, loadOthers])
  const add = (i: Item) => { const key = nextKey.current++; setParts([...parts, { ...whole(i), key }]); setChosen(key); setStatus('') }

  if (!it || !playingPart) return <div className="video"><p className="empty" role="status">{tr(status)}</p></div>
  const sources = [...new Set(parts.map((p) => p.id))], at = parts.indexOf(part), more = others.filter((o) => o.id !== id)
  const box = (() => {
    const src = others.find((o) => o.id === playingPart.id) ?? it, s = src.w / src.h
    return s > shape ? { left: 0, right: 0, top: `${(1 - shape / s) * 50}%`, bottom: `${(1 - shape / s) * 50}%` } : { top: 0, bottom: 0, left: `${(1 - s / shape) * 50}%`, right: `${(1 - s / shape) * 50}%` }
  })()

  return (
    <div className="video">
      <header>
        <button className="icon" aria-label={playing ? tr('Pause') : tr('Play')} title={playing ? tr('Pause (Space)') : tr('Play (Space)')} disabled={!!busy} onClick={toggle}><Icon name={playing ? 'pause' : 'play'} fill={!playing} /></button>
        <button className="icon" aria-label={tr('One frame back')} title={tr('One frame back (←)')} onClick={() => jump(now - FRAME)}><Icon name="back" /></button>
        <button className="icon" aria-label={tr('One frame forward')} title={tr('One frame forward (→)')} onClick={() => jump(now + FRAME)}><Icon name="next" /></button>
        <span className="time"><b>{clock(now * 1000, true)}</b> / {clock(end * 1000, true)}</span>
        {progress.on ? <Progress state={progress} /> : <span className="status" role="status">{tr(status)}</span>}
        {(busy === 'gif' || busy === 'video') && <button className="pill" onClick={() => { if (busy === 'gif') stopGif.current = true; else run('stop_edit') }}>{tr('Cancel')}</button>}
        {changed && !busy && <button className="pill" title={tr('Makes a new video. This one stays as it is')} onClick={saveNew}><Icon name="save" size={15} />{tr('Save as new')}</button>}
        <button className="pill" disabled={!!busy} onClick={saveFrame} title={tr('Copies this moment as a picture')}><Icon name="photo" size={15} />{tr('Save frame')}</button>
        <Menu label={tr('Copy or save')} className="pill primary" disabled={!!busy} button={<>{tr('Share')}<Icon name="down" size={13} /></>}>
          <button onClick={() => job('video', changed ? 'Saving the video' : '', async () => { await call('copy_item', { id: await result() }); return 'Copied. Paste it as a file.' })}>{tr('Copy video')}</button>
          <button onClick={() => job('video', changed ? 'Saving the video' : '', async () => (await call<boolean>('save_video', { id: await result() })) ? 'Video saved.' : '')}>{tr('Save as MP4')}</button>
          <hr />
          <button onClick={() => gif(false)}>{tr('Copy as GIF')}</button>
          <button onClick={() => gif(true)}>{tr('Save as GIF')}</button>
        </Menu>
      </header>
      <div className="screen" onClick={() => { if (!blurring && !busy) toggle() }}>
        <div className={blurring ? 'film drawing' : 'film'} style={{ aspectRatio: shape, maxWidth: it.w, '--shape': shape } as React.CSSProperties}>
          {sources.map((s) => <Player key={s} id={s} shown={s === playingPart.id} fail={setStatus} keep={(v) => {
            players.current[s] = v
            if (v && s === playingPart.id && v.readyState === 0) v.addEventListener('loadedmetadata', () => seek(state.current.parts, state.current.now), { once: true })
          }} />)}
          <div className="places" ref={places} style={box}
            onPointerDown={(e) => { if (!blurring || e.button) return; e.currentTarget.setPointerCapture(e.pointerId); drawFrom.current = spot(e); drew.current = true }}
            onPointerMove={(e) => { const r = rect(e); if (r) setDrawn(r) }}
            onPointerUp={(e) => {
              const r = rect(e)
              drawFrom.current = null; setDrawn(null)
              if (r && r[2] > 0.01 && r[3] > 0.01) { change(playingPart.key, { blur: [...playingPart.blur, r] }); setBlurring(false); setStatus(parts.length > 1 ? '' : 'To blur only a moment, split the video around it first') }
            }}
            onClick={(e) => { if (drew.current) e.stopPropagation(); drew.current = false }}>
            {[...playingPart.blur, ...(drawn ? [drawn] : [])].map((b, i) => (
              <div key={i} className="hazy" style={{ left: `${b[0] * 100}%`, top: `${b[1] * 100}%`, width: `${b[2] * 100}%`, height: `${b[3] * 100}%` }}>
                {i < playingPart.blur.length && !playing && <button className="icon" aria-label={tr('Remove this blur')} title={tr('Remove this blur')} onClick={(e) => { e.stopPropagation(); change(playingPart.key, { blur: playingPart.blur.filter((_, j) => j !== i) }) }}><Icon name="x" size={13} /></button>}
              </div>
            ))}
          </div>
        </div>
      </div>
      <div className="edits">
        <button className="pill" disabled={!!busy} onClick={cut} title={tr('Cuts the video in two at the orange line (S)')}><Icon name="split" size={15} />{tr('Split')}</button>
        <button className="pill" disabled={!!busy || parts.length < 2} onClick={() => drop(part.key)} title={tr('Removes the chosen part (Delete)')}><Icon name="trash" size={15} />{tr('Remove part')}</button>
        <button className="pill" disabled={!!busy} aria-pressed={blurring} onClick={() => {
          pause()
          if (part !== playingPart) jump(parts.slice(0, at).reduce((t, p) => t + length(p), 0))
          setBlurring(!blurring); setStatus(blurring ? '' : 'Drag over what nobody should see')
        }}><Icon name="hide" size={15} />{tr('Blur')}</button>
        <div className="seg" role="group" aria-label={tr('Speed of the chosen part')}>
          {SPEEDS.map((s) => <button key={s} disabled={!!busy} aria-pressed={part.speed === s} title={tr('Speed of the chosen part: {0}×', s)} onClick={() => { pause(); change(part.key, { speed: s }) }}>{s}×</button>)}
        </div>
        <i />
        {parts.length > 1 && <>
          <button className="icon" aria-label={tr('Move this part earlier')} title={tr('Move this part earlier')} disabled={!!busy || at < 1} onClick={() => { pause(); setParts(swap(parts, at, -1)) }}><Icon name="back" size={16} /></button>
          <button className="icon" aria-label={tr('Move this part later')} title={tr('Move this part later')} disabled={!!busy || at > parts.length - 2} onClick={() => { pause(); setParts(swap(parts, at, 1)) }}><Icon name="next" size={16} /></button>
        </>}
        <button className="icon" aria-label={tr('Undo')} title={tr('Undo (Ctrl + Z)')} disabled={!!busy || !undo.current.length} onClick={back}><Icon name="undo" size={16} /></button>
        <Menu label={tr('Add another video at the end')} className="pill" up disabled={!!busy} button={<><Icon name="plus" size={15} />{tr('Add video')}</>}>
          {more.length
            ? <div className="shelf">{more.map((o) => <button key={o.id} title={tr('Recording {0}', clock(o.ms))} aria-label={tr('Add recording of {0}', clock(o.ms))} onClick={() => add(o)}><img src={thumb(o)} alt="" loading="lazy" /></button>)}</div>
            : <p>{tr('Your other recordings show up here.')}</p>}
        </Menu>
      </div>
      <div className="line" ref={line} onPointerDown={grab('at')} onPointerMove={move} onPointerUp={() => { hold.current = null }} onPointerCancel={() => { hold.current = null }}>
        {parts.map((p) => (
          <div key={p.key} className={p === part ? 'part on' : 'part'} style={{ width: `${length(p) / end * 100}%` }}>
            <span>{p.id !== id && <Icon name="record" size={13} />}{p.speed !== 1 && <b>{p.speed}×</b>}{p.blur.length > 0 && <Icon name="hide" size={13} />}</span>
            {p === part && <><i aria-hidden="true" title={tr('Drag to trim the start')} onPointerDown={grab('a', p)} /><i aria-hidden="true" title={tr('Drag to trim the end')} onPointerDown={grab('b', p)} /></>}
          </div>
        ))}
        <span className="head" style={{ left: `${end ? now / end * 100 : 0}%` }} />
      </div>
    </div>
  )
}

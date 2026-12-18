import { useCallback, useEffect, useRef, useState, type PointerEvent } from 'react'
import { blob, call, clock, pic, type Item } from './api'
import { Icon } from './Icon'
import type { TabProps } from './Tabs'
import { Menu } from './Menu'

const FRAME = 1 / 30

export function Video({ id, active }: TabProps) {
  const [it, setIt] = useState<Item | null>(null)
  const [src, setSrc] = useState(pic(`video/${id}`))
  const [playing, setPlaying] = useState(false)
  const [now, setNow] = useState(0)
  const [cut, setCut] = useState<[number, number]>([0, 0])
  const [status, setStatus] = useState('')
  const [busy, setBusy] = useState(false)
  const video = useRef<HTMLVideoElement>(null)
  const bar = useRef<HTMLDivElement>(null)
  const hold = useRef<'a' | 'b' | 'at' | null>(null)
  const stopGif = useRef(false)
  const tried = useRef(false)

  useEffect(() => { call<Item>('get_item', { id }).then((i) => { setIt(i); setCut([0, i.ms / 1000]) }, (e) => setStatus(String(e))) }, [id])
  useEffect(() => { if (!active) video.current?.pause() }, [active])
  const end = (it?.ms ?? 1) / 1000
  const trimmed = cut[0] > 0.05 || cut[1] < end - 0.05

  useEffect(() => {
    if (!playing) return
    let t = 0
    const f = () => {
      const v = video.current
      if (v) {
        if (v.currentTime >= cut[1] - 0.01 && cut[1] < end - 0.05) { v.pause(); v.currentTime = cut[1] }
        setNow(v.currentTime)
      }
      t = requestAnimationFrame(f)
    }
    f()
    return () => cancelAnimationFrame(t)
  }, [playing, cut, end])

  const seek = useCallback((t: number) => { const v = video.current; if (v) { v.currentTime = Math.max(0, Math.min(end, t)); setNow(v.currentTime) } }, [end])
  const toggle = useCallback(() => {
    const v = video.current
    if (!v) return
    if (!v.paused) return v.pause()
    if (v.currentTime < cut[0] - 0.02 || v.currentTime >= cut[1] - 0.05) v.currentTime = cut[0]
    v.play().catch(() => setStatus('This video cannot be played here'))
  }, [cut])
  const step = useCallback((n: number) => { video.current?.pause(); seek((video.current?.currentTime ?? 0) + n * FRAME) }, [seek])

  useEffect(() => {
    if (!active) return
    const f = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.altKey) return
      if (e.key === ' ') toggle()
      else if (e.key === 'ArrowLeft') step(e.shiftKey ? -30 : -1)
      else if (e.key === 'ArrowRight') step(e.shiftKey ? 30 : 1)
      else return
      e.preventDefault()
    }
    addEventListener('keydown', f)
    return () => removeEventListener('keydown', f)
  }, [active, toggle, step])

  const drag = (e: PointerEvent) => {
    if (!hold.current) return
    const r = bar.current!.getBoundingClientRect(), t = Math.max(0, Math.min(1, (e.clientX - r.left) / r.width)) * end, gap = Math.min(0.2, end)
    if (hold.current === 'a') { const v = Math.min(t, cut[1] - gap); setCut([Math.max(0, v), cut[1]]); seek(v) }
    else if (hold.current === 'b') { const v = Math.max(t, cut[0] + gap); setCut([cut[0], Math.min(end, v)]); seek(v) }
    else seek(t)
  }
  const grab = (what: 'a' | 'b' | 'at') => (e: PointerEvent) => {
    e.stopPropagation()
    bar.current!.setPointerCapture(e.pointerId)
    video.current?.pause()
    hold.current = what
    if (what === 'at') drag(e)
  }

  const work = async (text: string, f: () => Promise<string>) => {
    setBusy(true); setStatus(text)
    try { setStatus(await f()) } catch (e) { setStatus(String(e)) }
    setBusy(false)
  }
  const still = () => work('', async () => {
    const v = video.current!, c = document.createElement('canvas')
    c.width = v.videoWidth; c.height = v.videoHeight
    c.getContext('2d')!.drawImage(v, 0, 0)
    await call('add_frame', new Uint8Array(await (await blob(c)).arrayBuffer()))
    return 'Picture copied and saved in your library.'
  })
  const gif = (save: boolean) => work('Making the GIF', async () => {
    const v = video.current!, size = Math.min(1, 800 / v.videoWidth), w = Math.round(v.videoWidth * size), h = Math.round(v.videoHeight * size)
    const [a, b] = cut, n = Math.max(1, Math.floor((b - a) * 10)), back = v.currentTime
    const c = document.createElement('canvas'), g = (c.width = w, c.height = h, c.getContext('2d', { willReadFrequently: true })!)
    g.imageSmoothingQuality = 'high'
    v.pause(); stopGif.current = false
    await call('gif_start', { w, h })
    for (let i = 0; i < n; i++) {
      if (stopGif.current) { seek(back); return 'Cancelled.' }
      const t = Math.min(end - 0.02, a + i / 10)
      if (Math.abs(v.currentTime - t) > 0.001) { const done = new Promise((ok) => v.addEventListener('seeked', ok, { once: true })); v.currentTime = t; await done }
      g.drawImage(v, 0, 0, w, h)
      await call('gif_frame', new Uint8Array(g.getImageData(0, 0, w, h).data.buffer), { headers: { 'x-time': '10' } })
      setStatus(`Making the GIF, ${Math.round((i + 1) / n * 100)}%`)
    }
    const done = await call<boolean>('gif_end', { save })
    seek(back)
    return !done ? '' : save ? 'GIF saved.' : 'GIF copied. Paste it as a file.'
  })
  const trim = () => work('Trimming', async () => {
    const n = await call<number>('trim_video', { id, from: Math.round(cut[0] * 1000), to: Math.round(cut[1] * 1000) })
    await call('open_editor', { id: n })
    setCut([0, end])
    return ''
  })

  const pct = (t: number) => `${(t / end) * 100}%`
  const making = busy && status.startsWith('Making')
  return (
    <div className="video">
      <header>
        <button className="icon" aria-label={playing ? 'Pause' : 'Play'} title={playing ? 'Pause (Space)' : 'Play (Space)'} onClick={toggle}><Icon name={playing ? 'pause' : 'play'} fill={!playing} /></button>
        <button className="icon" aria-label="One frame back" title="One frame back (←)" onClick={() => step(-1)}><Icon name="back" /></button>
        <button className="icon" aria-label="One frame forward" title="One frame forward (→)" onClick={() => step(1)}><Icon name="next" /></button>
        <span className="time"><b>{clock(now * 1000, true)}</b> / {clock(end * 1000, true)}</span>
        <span className="status" role="status">{status}</span>
        {making && <button className="pill" onClick={() => { stopGif.current = true }}>Cancel</button>}
        {trimmed && !busy && <button className="pill" title="Makes a new video of this part" onClick={trim}><Icon name="cut" size={15} />Trim</button>}
        <button className="pill" disabled={busy || !it} onClick={still} title="Copies this moment as a picture"><Icon name="photo" size={15} />Save frame</button>
        <Menu label="Copy or save" className="pill primary" disabled={busy || !it} button={<>Share<Icon name="down" size={13} /></>}>
          <button onClick={() => work('', async () => { await call('copy_item', { id }); return 'Copied. Paste it as a file.' })}>Copy video</button>
          <button onClick={() => work('', async () => await call<boolean>('save_video', { id }) ? 'Video saved.' : '')}>Save as MP4</button>
          <hr />
          <button onClick={() => gif(false)}>Copy as GIF</button>
          <button onClick={() => gif(true)}>Save as GIF</button>
        </Menu>
      </header>
      <div className="screen" onClick={toggle}>
        {it && <video ref={video} src={src} crossOrigin="anonymous" preload="auto" playsInline onPlay={() => setPlaying(true)} onPause={() => setPlaying(false)}
          onError={async () => {
            // Some players cannot read from our address. Then the whole file goes to the player.
            if (tried.current) return setStatus('This video cannot be played here')
            tried.current = true
            const r = await fetch(pic(`video/${id}`)).catch(() => null)
            if (r?.ok) setSrc(URL.createObjectURL(await r.blob())); else setStatus('The video file is missing')
          }} />}
      </div>
      <div className="line" ref={bar} onPointerDown={grab('at')} onPointerMove={drag} onPointerUp={() => { hold.current = null }} onPointerCancel={() => { hold.current = null }}>
        <div className="range" style={{ left: pct(cut[0]), right: `calc(100% - ${pct(cut[1])})` }}>
          <i role="slider" aria-label="Start" aria-valuenow={cut[0]} title="Drag to trim the start" onPointerDown={grab('a')} /><i role="slider" aria-label="End" aria-valuenow={cut[1]} title="Drag to trim the end" onPointerDown={grab('b')} />
        </div>
        <span className="head" style={{ left: pct(now) }} />
      </div>
    </div>
  )
}

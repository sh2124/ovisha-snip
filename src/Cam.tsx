import { useCallback, useEffect, useRef, useState } from 'react'
import { call, run, useEvent, type Settings } from './api'
import { Icon } from './Icon'
import { SYSTEM } from './system'

type Link = { url: string; ip: string; code: string[] }

/** One path for the whole QR code, with the quiet edge that scanners need. */
export function QrCode({ code }: { code: string[] }) {
  const n = code.length
  return <svg className="qr" viewBox={`-3 -3 ${n + 6} ${n + 6}`} shapeRendering="crispEdges" role="img" aria-label="QR code"><rect x="-3" y="-3" width={n + 6} height={n + 6} fill="#fff" /><path fill="#000" d={code.map((r, y) => [...r].map((c, x) => c === '1' ? `M${x} ${y}h1v1h-1z` : '').join('')).join('')} /></svg>
}

export const cameras = async () => (await navigator.mediaDevices.enumerateDevices()).filter((d) => d.kind === 'videoinput')

/** The round camera in a recording. It is a window on the screen, so it is recorded like everything else. */
export function Cam() {
  const video = useRef<HTMLVideoElement>(null)
  const pc = useRef<RTCPeerConnection | null>(null)
  const own = useRef<MediaStream | null>(null)
  const turn = useRef(0)
  const [on, setOn] = useState(false)
  const [live, setLive] = useState(false)
  const [mirror, setMirror] = useState(true)
  const [link, setLink] = useState<Link | null>(null)
  const [note, setNote] = useState('')
  const ip = useRef('')

  const stop = useCallback(() => {
    turn.current++
    own.current?.getTracks().forEach((t) => t.stop()); own.current = null
    pc.current?.close(); pc.current = null
    if (video.current) video.current.srcObject = null
    setLive(false); setLink(null); setNote('')
  }, [])
  const phone = useCallback(async () => {
    // Many Linux systems ship their web view without it.
    if (typeof RTCPeerConnection === 'undefined') return setNote(`The web view of this ${SYSTEM} cannot talk to a phone. Choose a camera in Settings`)
    try {
      const l = await call<Link>('phone_open')
      ip.current = l.ip
      setLink(l); run('cam_do', { what: 'code' })
    } catch (e) { setNote(String(e)) }
  }, [])
  const start = useCallback(async () => {
    stop()
    const mine = turn.current
    const { settings } = await call<{ settings: Settings }>('get_settings')
    if (settings.cam === 'phone') return phone()
    setNote('Starting'); setMirror(true)
    const ask = (id?: string) => navigator.mediaDevices.getUserMedia({ audio: false, video: { deviceId: id ? { exact: id } : undefined, width: { ideal: 1280 }, height: { ideal: 720 } } })
    setTimeout(() => { if (mine === turn.current && !own.current) setNote('The camera does not answer. Plug it in again, or close other programs that use it') }, 12000)
    try {
      // The chosen camera may be unplugged. Then any other one is better than none.
      const s = await ask(settings.cam).catch((e) => { if (settings.cam && e.name !== 'NotAllowedError') return ask(); throw e })
      if (mine !== turn.current) return s.getTracks().forEach((t) => t.stop())
      own.current = s
      video.current!.srcObject = s
      setLive(true); setNote('')
    } catch (e) {
      const n = (e as Error)?.name
      if (mine === turn.current) setNote(n === 'NotFoundError' ? 'No camera found' : n === 'NotAllowedError' ? `Allow the camera in the privacy settings of ${SYSTEM}` : n === 'NotReadableError' ? 'Another program uses the camera' : 'The camera did not start')
    }
  }, [stop, phone])

  useEvent('cam', (v) => { setOn(v as boolean); if (!v) stop(); else if (!own.current && !pc.current) start() })
  useEvent('phone', async (offer) => {
    let p: RTCPeerConnection | null = null
    try {
      const p_ = p = new RTCPeerConnection()
      pc.current?.close(); pc.current = p
      p.ondatachannel = (e) => { e.channel.onmessage = (m) => setMirror(m.data === 'front') }
      p.ontrack = (e) => { video.current!.srcObject = e.streams[0] ?? new MediaStream([e.track]) }
      p.onconnectionstatechange = () => {
        if (pc.current !== p_) return
        if (p_.connectionState === 'connected') { setLive(true); setLink(null); setNote(''); run('cam_do', { what: 'fit' }) }
        // The phone can scan the code again and go on.
        else if (['failed', 'disconnected'].includes(p_.connectionState)) { setLive(false); phone() }
      }
      await p.setRemoteDescription({ type: 'offer', sdp: offer as string })
      await p.setLocalDescription(await p.createAnswer())
      await new Promise<void>((ok) => { if (p_.iceGatheringState === 'complete') return ok(); p_.onicegatheringstatechange = () => { if (p_.iceGatheringState === 'complete') ok() }; setTimeout(ok, 3000) })
      // The web view hides the address of this computer behind a name that many phones cannot look up.
      await call('phone_answer', { sdp: p.localDescription!.sdp.replace(/[\w-]+\.local/g, ip.current) })
    } catch (e) {
      // An empty answer tells the phone at once that it did not work.
      console.error('phone', e); run('phone_answer', { sdp: '' })
      if (pc.current === p) pc.current = null
      p?.close()
    }
  })
  // Made just now for a recording that already wants it
  useEffect(() => {
    call<{ cam: boolean } | null>('rec_state').then((r) => { if (r?.cam) { setOn(true); start() } }, () => {})
    return stop
  }, [start, stop])

  const from = useRef<[number, number] | null>(null)
  if (!on) return <video ref={video} hidden />
  return (
    <div className="cam" onPointerDown={(e) => { from.current = e.button ? null : [e.screenX, e.screenY] }} onPointerUp={() => { from.current = null }}
      onPointerMove={(e) => { const f = from.current; if (f && Math.hypot(e.screenX - f[0], e.screenY - f[1]) > 3) { from.current = null; run('cam_do', { what: 'drag' }) } }}>
      <video ref={video} autoPlay playsInline muted className={mirror ? 'mirror' : ''} hidden={!live} />
      {!live && (link ? <div className="scan"><b>Scan with your phone</b><QrCode code={link.code} /><span>Same Wi-Fi. Accept the warning once</span></div> : <p>{note}</p>)}
      <div className="tools" onPointerDown={(e) => e.stopPropagation()}>
        {live && <button className="icon" aria-label="Change size" title="Change size" onClick={() => run('cam_do', { what: 'size' })}><Icon name="full" size={15} /></button>}
        <button className="icon" aria-label="Close camera" title="Close camera" onClick={() => run('cam_do', { what: 'close' })}><Icon name="x" size={15} /></button>
      </div>
    </div>
  )
}

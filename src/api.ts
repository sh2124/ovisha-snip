import { convertFileSrc, invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { useCallback, useEffect, useRef, useState } from 'react'

export type Item = { id: number; kind: 'snip' | 'image' | 'video' | 'text' | 'color' | 'step'; text: string | null; w: number; h: number; ms: number; created: number; pinned: boolean; marked: boolean; rev: number; found: string | null; folder: number | null; tags: string[] }
export type Settings = {
  saveSnips: boolean; saveText: boolean; saveImages: boolean; saveFile: boolean; animate: boolean; autoUpdate: boolean; theme: 'system' | 'light' | 'dark'; languages: string[]; startWithWindows: boolean
  limit: number; blocked: string[]; keys: Record<string, string>
  floatOn: boolean; floatButtons: string[]; floatVertical: boolean; floatFade: boolean
  recMic: boolean; recSystem: boolean; recPointer: boolean; recClicks: boolean; recZoom: boolean; recKeys: boolean; recCam: boolean; recWait: number; recScript: boolean; cam: string; camSize: number; readPictures: boolean
}
export type Step = { title: string; text: string; item: number | null }
export type Guide = { id: number; title: string; intro: string; steps: Step[]; changed: number; folder: number | null; tags: string[] }
export type Folder = { id: number; name: string }
export type WinRect = { id: number; x: number; y: number; w: number; h: number; title: string }

/** Address of a picture served by the Rust side. */
export const pic = (path: string) => convertFileSrc('', 'snip') + path
export const call = invoke
/** For actions whose failure the person cannot do anything about. */
export const run = (cmd: string, args?: Record<string, unknown>) => { invoke(cmd, args).catch((e) => console.error(cmd, e)) }

export function useEvent(name: string, fn: (payload: unknown) => void) {
  const last = useRef(fn)
  last.current = fn
  useEffect(() => {
    const off = listen(name, (e) => last.current(e.payload))
    return () => { off.then((f) => f()) }
  }, [name])
}

export const isPic = (i: Item) => i.kind === 'snip' || i.kind === 'image'
export const thumb = (i: Item) => pic(`item/${i.id}/thumb?${i.rev}`)
export function ago(t: number) {
  const m = Math.floor((Date.now() - t) / 60000)
  if (m < 1) return 'Just now'
  if (m < 60) return `${m} min ago`
  if (m < 1440) return `${Math.floor(m / 60)} hr ago`
  return new Date(t).toLocaleDateString(undefined, { day: 'numeric', month: 'short' })
}
/** `1:05`, or `1:05.3` with tenths. */
export function clock(ms: number, tenths?: boolean) {
  const s = ms / 1000, m = Math.floor(s / 60), r = s - m * 60
  return `${m}:${tenths ? (Math.floor(r * 10) / 10).toFixed(1).padStart(4, '0') : String(Math.floor(r)).padStart(2, '0')}`
}
export const load = (src: string) => new Promise<HTMLImageElement>((ok, no) => {
  const i = new Image()
  i.crossOrigin = 'anonymous'
  i.onload = () => ok(i)
  i.onerror = () => no('A picture could not be opened')
  i.src = src
})
export const blob = (c: HTMLCanvasElement, type = 'image/png', q?: number) => new Promise<Blob>((ok, no) => c.toBlob((b) => b ? ok(b) : no('The picture could not be prepared'), type, q))

/** A short message at the bottom of a screen. */
export type Say = (text: string, undo?: () => void) => void

export type UpdateState = { stage: '' | 'checking' | 'latest' | 'ready' | 'failed'; version: string; current: string; store: boolean }
export function useUpdate() {
  const [u, setU] = useState<UpdateState | null>(null)
  const load = useCallback(() => { call<UpdateState>('update_state').then(setU, () => {}) }, [])
  useEffect(load, [load])
  useEvent('update', load)
  return u
}

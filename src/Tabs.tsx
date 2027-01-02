import { getCurrentWindow } from '@tauri-apps/api/window'
import { useCallback, useEffect, useRef, useState } from 'react'
import { call, clock, thumb, useEvent, type Guide, type Item } from './api'
import { Editor } from './Editor'
import { GuideView } from './Guide'
import { locale, tr, useLang } from './lang'
import { Icon } from './Icon'
import { Library } from './Library'
import { SettingsView } from './Settings'
import { Video } from './Video'

type Kind = 'home' | 'snip' | 'video' | 'guide' | 'settings'
type Tab = { kind: Kind; id: number }
/** What each open tab gives the window. `leave` saves what is not saved yet. */
export type TabProps = { id: number; active: boolean; leaving: (f: (() => Promise<void>) | null) => void }

const keyOf = (t: Tab) => `${t.kind}-${t.id}`
const HOME: Tab = { kind: 'home', id: 0 }
const stored = (): Tab[] => { try { return JSON.parse(localStorage.getItem('tabs') ?? '[]') } catch { return [] } }

/** The window with tabs. The first tab is the library and always stays. */
export function Main() {
  const lang = useLang()
  const [tabs, setTabs] = useState<Tab[]>([])
  const [at, setAt] = useState('home-0')
  const [info, setInfo] = useState<Record<string, { name: string; pic?: string }>>({})
  const [drag, setDrag] = useState<string | null>(null)
  const leave = useRef<Record<string, (() => Promise<void>) | null>>({})
  const strip = useRef<HTMLDivElement>(null)
  const ready = useRef(false)

  const refresh = useCallback(async (list: Tab[]) => {
    const found = await Promise.all(list.map(async (t): Promise<[string, { name: string; pic?: string } | null]> => {
      if (t.kind === 'settings') return [keyOf(t), { name: tr('Settings') }]
      try {
        if (t.kind === 'guide') return [keyOf(t), { name: (await call<Guide>('get_guide', { id: t.id })).title || tr('Untitled guide') }]
        const i = await call<Item>('get_item', { id: t.id })
        return [keyOf(t), { name: i.kind === 'video' ? tr('Recording {0}', clock(i.ms)) : i.kind === 'step' ? tr('Guide picture') : new Date(i.created).toLocaleTimeString(locale(), { hour: 'numeric', minute: '2-digit' }), pic: thumb(i) }]
      } catch { return [keyOf(t), null] }
    }))
    const gone = found.filter((f) => !f[1]).map((f) => f[0])
    setInfo(Object.fromEntries(found.filter((f) => f[1])) as Record<string, { name: string }>)
    // A tab whose item was removed closes by itself.
    if (gone.length) { setTabs((l) => l.filter((t) => !gone.includes(keyOf(t)))); setAt((a) => gone.includes(a) ? 'home-0' : a) }
  }, [])

  const open = useCallback((list: Tab[]) => {
    const real = list.filter((t) => t.kind !== 'home')
    setTabs((l) => [...l, ...real.filter((t, i) => ![...l, ...real.slice(0, i)].some((x) => keyOf(x) === keyOf(t)))])
    if (list.length) setAt(keyOf(list.at(-1)!))
  }, [])
  const take = useCallback(async () => open((await call<[Kind, number][]>('take_tabs')).map(([kind, id]) => ({ kind, id }))), [open])

  useEffect(() => {
    const old = stored()
    setTabs(old)
    ready.current = true
    take()
  }, [take])
  useEvent('tabs', take)
  const changed = () => { refresh(tabs) }
  useEvent('items', changed)
  useEvent('guides', changed)
  useEffect(() => {
    if (!ready.current) return
    refresh(tabs)
    try { localStorage.setItem('tabs', JSON.stringify(tabs)) } catch { /* The tabs are only a convenience. */ }
  }, [tabs, refresh, lang])
  useEffect(() => { strip.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' }) }, [at, tabs])

  const shut = useCallback(async (key: string) => {
    if (key === 'home-0') return
    try { await leave.current[key]?.() } catch { return setAt(key) }
    delete leave.current[key]
    const i = tabs.findIndex((t) => keyOf(t) === key)
    setTabs((l) => l.filter((t) => keyOf(t) !== key))
    setAt((a) => a !== key ? a : keyOf(tabs[i + 1] ?? tabs[i - 1] ?? HOME))
  }, [tabs])

  useEffect(() => {
    const w = getCurrentWindow()
    const off = w.onCloseRequested(async (e) => {
      e.preventDefault()
      await Promise.allSettled(Object.values(leave.current).map((f) => f?.()))
      w.destroy()
    })
    return () => { off.then((f) => f()) }
  }, [])

  useEffect(() => {
    const f = (e: KeyboardEvent) => {
      if (!e.ctrlKey || e.altKey) return
      const all = ['home-0', ...tabs.map(keyOf)], i = all.indexOf(at)
      if (e.key === 'Tab') setAt(all[(i + (e.shiftKey ? all.length - 1 : 1)) % all.length])
      else if (e.key.toLowerCase() === 'w') shut(at)
      else if (/^[1-9]$/.test(e.key)) setAt(all[Math.min(all.length, Number(e.key)) - 1])
      else return
      e.preventDefault()
    }
    addEventListener('keydown', f)
    return () => removeEventListener('keydown', f)
  }, [tabs, at, shut])

  const over = (key: string) => {
    if (!drag || drag === key) return
    const from = tabs.findIndex((t) => keyOf(t) === drag), to = tabs.findIndex((t) => keyOf(t) === key)
    if (from < 0 || to < 0) return
    const l = [...tabs]
    l.splice(to, 0, ...l.splice(from, 1))
    setTabs(l)
  }

  return (
    <main className="app">
      <div className="tabs" role="tablist" ref={strip} onWheel={(e) => { strip.current!.scrollLeft += e.deltaY }}>
        <button role="tab" className="tab first" aria-selected={at === 'home-0'} onClick={() => setAt('home-0')}><Icon name="home" size={15} />{tr('Library')}</button>
        {tabs.map((t) => {
          const key = keyOf(t), x = info[key]
          return (
            <div key={key} className={drag === key ? 'tab held' : 'tab'} role="tab" tabIndex={0} aria-selected={at === key} title={x?.name} draggable
              onPointerDown={(e) => { if (e.button === 0) setAt(key) }} onKeyDown={(e) => { if (e.key === 'Enter') setAt(key) }}
              onMouseDown={(e) => { if (e.button === 1) e.preventDefault() }} onAuxClick={(e) => { if (e.button === 1) shut(key) }}
              onDragStart={(e) => { e.dataTransfer.effectAllowed = 'move'; e.dataTransfer.setData('text/plain', ''); setDrag(key) }} onDragEnter={() => over(key)} onDragOver={(e) => e.preventDefault()} onDragEnd={() => setDrag(null)}>
              {x?.pic ? <img src={x.pic} alt="" draggable={false} /> : <Icon name={t.kind === 'settings' ? 'set' : 'guide'} size={15} />}
              <span>{x?.name ?? ''}</span>
              <button aria-label={tr('Close')} title={tr('Close (Ctrl + W)')} onPointerDown={(e) => e.stopPropagation()} onClick={(e) => { e.stopPropagation(); shut(key) }}><Icon name="x" size={12} /></button>
            </div>
          )
        })}
      </div>
      <section hidden={at !== 'home-0'}><Library active={at === 'home-0'} /></section>
      {tabs.map((t) => {
        const key = keyOf(t), p: TabProps = { id: t.id, active: at === key, leaving: (f) => { leave.current[key] = f } }
        return (
          <section key={key} hidden={at !== key}>
            {t.kind === 'snip' ? <Editor {...p} /> : t.kind === 'video' ? <Video {...p} /> : t.kind === 'guide' ? <GuideView {...p} /> : <SettingsView active={p.active} />}
          </section>
        )
      })}
    </main>
  )
}

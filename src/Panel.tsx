import { memo, useCallback, useDeferredValue, useEffect, useRef, useState } from 'react'
import { ago, call, clock, isPic, keepSame, run, searchText, thumb, useEvent, useSame, type Item, type Settings } from './api'
import { tr, useLang } from './lang'
import { Icon } from './Icon'
import { Switch } from './Switch'
import { coverJob, readJob, readNew } from './read'
import { Replies } from './Replies'

type Tab = 'all' | 'pictures' | 'text' | 'pinned' | 'replies'
const TABS: [Tab, string][] = [['all', 'All'], ['pictures', 'Media'], ['text', 'Text'], ['pinned', 'Pinned'], ['replies', 'Replies']]

const seen = (i: Item) => isPic(i) || i.kind === 'video'

/** One item in the list. Drawn again only when something about it changes. */
const Row = memo(function Row({ i, now, when, act, gone }: { i: Item; now: boolean; when: string; act: (cmd: string, args: Record<string, unknown>) => void; gone: (id: number) => void }) {
  useLang()
  return (
    <article className={now ? 'now' : ''}>
      <button className="body" aria-label={tr('Copy this again')} onClick={() => act('copy_item', { id: i.id })}>
        {seen(i) ? <img src={thumb(i)} alt="" loading="lazy" /> : i.kind === 'color' && <i style={{ background: i.text! }} />}
        <span><span className="text">{isPic(i) ? `${i.w} × ${i.h}` : i.kind === 'video' ? tr('Recording {0}', clock(i.ms)) : i.text!.slice(0, 300)}</span><small>{now ? tr('Ready to paste') : when}</small></span>
      </button>
      <div className="acts">
        {seen(i) && <button className="icon" aria-label={tr('Open')} title={isPic(i) ? tr('Mark up') : tr('Open')} onClick={() => act('open_editor', { id: i.id })}><Icon name={isPic(i) ? 'pencil' : 'play'} size={15} /></button>}
        {isPic(i) && <button className="icon" aria-label={tr('Pin to the screen')} title={tr('Pin to the screen')} onClick={() => act('pin_to_screen', { id: i.id })}><Icon name="front" size={15} /></button>}
        <button className={i.pinned ? 'icon on' : 'icon'} aria-label={tr('Always keep')} title={i.pinned ? tr('Do not keep') : tr('Always keep')} aria-pressed={i.pinned} onClick={() => act('pin_item', { id: i.id, on: !i.pinned })}><Icon name="pin" size={15} fill={i.pinned} /></button>
        <button className="icon remove" aria-label={tr('Remove')} title={tr('Remove')} onClick={() => gone(i.id)}><Icon name="trash" size={15} /></button>
      </div>
    </article>
  )
})

export function Panel() {
  const [items, setItems] = useState<Item[]>([])
  const [current, setCurrent] = useState(0)
  const [set, setSet] = useState<Settings | null>(null)
  const [tab, setTab] = useState<Tab>('all')
  const [q, setQ] = useState('')
  const [note, setNote] = useState<{ text: string; undo?: boolean | (() => void) } | null>(null)
  const timer = useRef(0)
  const list = useRef<HTMLDivElement>(null)
  const search = useRef<HTMLInputElement>(null)

  const load = useCallback(async () => {
    const r = await call<{ items: Item[]; current: number }>('list_items')
    setItems((old) => keepSame(old, r.items)); setCurrent(r.current)
  }, [])
  const loadSet = useCallback(async () => setSet((await call<{ settings: Settings }>('get_settings')).settings), [])
  useEffect(() => { load(); loadSet() }, [load, loadSet])
  useEvent('items', load)
  // Waits until nothing new has come for a while.
  const quiet = useRef(0)
  const later = useCallback(() => { clearTimeout(quiet.current); quiet.current = window.setTimeout(readNew, 5000) }, [])
  useEffect(later, [later])
  useEvent('items', later)
  useEvent('settings', later)
  useEvent('read', readJob)
  useEvent('cover', (no) => coverJob(no as number))
  useEvent('settings', loadSet)
  useEvent('replies', () => { setTab('replies'); setQ('') })
  useEffect(() => {
    const f = (e: KeyboardEvent) => {
      if (e.key === 'Escape') return run('hide_window')
      const all = [...list.current!.querySelectorAll<HTMLElement>('.body')], at = all.indexOf(document.activeElement as HTMLElement)
      if (e.key === 'ArrowDown') all[Math.min(all.length - 1, at + 1)]?.focus()
      else if (e.key === 'ArrowUp') (at > 0 ? all[at - 1] : search.current)?.focus()
      else if (e.key === 'Delete' && at >= 0) { all[at].parentElement!.querySelector<HTMLElement>('.remove')!.click(); (all[at + 1] ?? all[at - 1] ?? search.current)?.focus() }
      else return
      e.preventDefault()
    }
    // Ready to type as soon as it opens.
    const g = () => search.current?.focus()
    addEventListener('keydown', f); addEventListener('focus', g)
    return () => { removeEventListener('keydown', f); removeEventListener('focus', g) }
  }, [])

  const say = (text: string, undo?: boolean | (() => void)) => {
    clearTimeout(timer.current)
    setNote({ text, undo })
    timer.current = window.setTimeout(() => setNote(null), 6000)
  }
  const act = useSame((cmd: string, args: Record<string, unknown>) => call(cmd, args).catch((e) => say(String(e))))
  const gone = useSame((id: number) => { act('remove_items', { ids: [id] }).then(() => say('Removed.', true)) })

  const find = useDeferredValue(q).trim().toLowerCase()
  const shown = items.filter((i) => (tab === 'all' || (tab === 'pinned' ? i.pinned : tab === 'pictures' ? seen(i) : !seen(i))) && (!find || searchText(i).includes(find)))

  return (
    <main className="panel">
      <header>
        <input ref={search} type="search" aria-label={tr('Search copied text')} placeholder={tr('Search clipboard')} value={q} onChange={(e) => setQ(e.target.value)} />
        <button className="icon" aria-label={tr('Open library')} title={tr('Open library')} onClick={() => run('do_action', { what: 'home' })}><Icon name="home" /></button>
        <button className="icon" aria-label={tr('Record')} title={tr('Record')} onClick={() => run('do_action', { what: 'record' })}><Icon name="record" /></button>
        <button className="icon primary" aria-label={tr('New snip')} title={tr('New snip')} onClick={() => run('do_action', { what: 'area' })}><Icon name="area" /></button>
      </header>
      <nav>
        <div className="seg">{TABS.map(([id, label]) => <button key={id} aria-pressed={tab === id} onClick={() => setTab(id)}>{tr(label)}</button>)}</div>
        {tab !== 'replies' && <button className="danger" disabled={!items.length} onClick={() => call<number>('clear_items').then((n) => say(n ? 'History cleared. Pinned items are kept.' : 'Pinned items stay until you remove them.', n > 0), (e) => say(String(e)))}>{tr('Clear')}</button>}
      </nav>
      <div className="list" ref={list}>
        {tab === 'replies' && <Replies find={find} say={say} />}
        {tab !== 'replies' && shown.map((i) => <Row key={i.id} i={i} now={i.id === current} when={ago(i.created)} act={act} gone={gone} />)}
        {tab !== 'replies' && !shown.length && <p className="empty">{items.length ? tr('Nothing here. Try another word or choose All.') : tr('Take a snip and it will appear here, ready to paste.')}</p>}
      </div>
      {note && <div className="dock" role="status"><span>{tr(note.text)}</span>{note.undo && <button className="pill" onClick={() => { if (typeof note.undo === 'function') note.undo(); else act('undo_remove', {}); setNote(null) }}>{tr('Undo')}</button>}</div>}
      {set && (
        <div className="allow">
          <b>{tr('Save copied text')}</b>
          <Switch label={tr('Save copied text')} on={set.saveText} flip={() => { const v = { ...set, saveText: !set.saveText }; setSet(v); act('set_settings', { settings: v }) }} />
        </div>
      )}
    </main>
  )
}

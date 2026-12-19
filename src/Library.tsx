import { getCurrentWindow } from '@tauri-apps/api/window'
import { useCallback, useEffect, useRef, useState } from 'react'
import { ago, call, clock, isPic, pic, run, thumb, useEvent, useUpdate, type Guide, type Item } from './api'
import { Icon } from './Icon'

type Show = 'all' | 'pictures' | 'videos' | 'text' | 'guides'
const SHOW: [Show, string][] = [['all', 'All'], ['pictures', 'Pictures'], ['videos', 'Videos'], ['text', 'Text'], ['guides', 'Guides']]

/** Gets out of the way first, so that this window is not in the picture. */
export const act = async (what: string) => { await getCurrentWindow().minimize().catch(() => {}); setTimeout(() => run('do_action', { what }), 250) }

export function Library({ active }: { active: boolean }) {
  const [items, setItems] = useState<Item[]>([])
  const [guides, setGuides] = useState<Guide[]>([])
  const [current, setCurrent] = useState(0)
  const [show, setShow] = useState<Show>('all')
  const [q, setQ] = useState('')
  const [picked, setPicked] = useState<number[]>([])
  const [note, setNote] = useState<{ text: string; undo?: () => void } | null>(null)
  const update = useUpdate()
  const timer = useRef(0)
  const search = useRef<HTMLInputElement>(null)

  const load = useCallback(async () => {
    const r = await call<{ items: Item[]; current: number }>('list_items')
    setItems(r.items); setCurrent(r.current)
    setPicked((p) => p.filter((id) => r.items.some((i) => i.id === id)))
  }, [])
  const loadGuides = useCallback(async () => setGuides(await call<Guide[]>('list_guides')), [])
  useEffect(() => { load(); loadGuides() }, [load, loadGuides])
  useEvent('items', load)
  useEvent('guides', loadGuides)

  const say = useCallback((text: string, undo?: () => void) => {
    clearTimeout(timer.current)
    setNote({ text, undo })
    timer.current = window.setTimeout(() => setNote(null), 5000)
  }, [])
  const ask = (cmd: string, args?: Record<string, unknown>) => call(cmd, args).catch((e) => { say(String(e)); throw e })
  const remove = useCallback((ids: number[]) => {
    ask('remove_items', { ids }).then(() => say(ids.length > 1 ? `${ids.length} items removed.` : 'Removed.', () => ask('undo_remove')), () => {})
    setPicked([])
  }, [say])

  useEffect(() => {
    if (!active) return
    const f = (e: KeyboardEvent) => {
      const typing = (e.target as HTMLElement).tagName === 'INPUT'
      if (e.ctrlKey && e.key === 'f') search.current?.focus()
      else if (e.key === 'Escape') { setPicked([]); setQ('') }
      else if (e.key === 'Delete' && !typing && picked.length) remove(picked)
      else return
      e.preventDefault()
    }
    addEventListener('keydown', f)
    return () => removeEventListener('keydown', f)
  }, [active, picked, remove])

  const find = q.trim().toLowerCase(), has = (...t: (string | null)[]) => !find || t.some((x) => x?.toLowerCase().includes(find))
  const shown = show === 'guides' ? [] : items.filter((i) => (show === 'all' || (show === 'pictures' ? isPic(i) : show === 'videos' ? i.kind === 'video' : !isPic(i) && i.kind !== 'video')) && has(i.text, i.found))
  const books = show === 'guides' || (show === 'all' && find) ? guides.filter((g) => has(g.title, g.intro, ...g.steps.flatMap((s) => [s.title, s.text]))) : []
  const flip = (id: number) => setPicked(picked.includes(id) ? picked.filter((x) => x !== id) : [...picked, id])
  const open = (i: Item) => {
    if (picked.length && isPic(i)) flip(i.id)
    else if (isPic(i) || i.kind === 'video') run('open_editor', { id: i.id })
    else ask('copy_item', { id: i.id }).then(() => say('Copied.'), () => {})
  }
  const pics = picked.filter((id) => items.some((i) => i.id === id && isPic(i)))

  return (
    <div className="library">
      <header>
        <div className="seg">{SHOW.map(([id, label]) => <button key={id} aria-pressed={show === id} onClick={() => { setShow(id); setPicked([]) }}>{label}</button>)}</div>
        <input ref={search} type="search" aria-label="Search text, guides and words in pictures" placeholder="Search, also in pictures" value={q} onChange={(e) => setQ(e.target.value)} />
        {update?.stage === 'ready' && <button className="pill fresh" title={`Restarts the app with version ${update.version}`} onClick={() => ask('install_update').catch(() => {})}><i />Update</button>}
        <button className="icon" aria-label="Settings" title="Settings" onClick={() => run('open_settings', { tab: null })}><Icon name="set" /></button>
        <button className="pill" onClick={() => act('record')}><Icon name="record" size={16} />Record</button>
        <button className="pill primary" onClick={() => act('area')}><Icon name="area" size={16} />Snip</button>
      </header>
      <div className="grid">
        {show === 'guides' && <button className="cell new" onClick={() => ask('new_guide', { items: [] }).catch(() => {})}><Icon name="plus" />New guide</button>}
        {show === 'guides' && <button className="cell new" title="Every click becomes a step with a picture" onClick={() => act('steps')}><Icon name="steps" />From my clicks</button>}
        {books.map((g) => {
          const first = g.steps.find((s) => s.item)
          return (
            <article key={`g${g.id}`} className="cell">
              <button className="body" onClick={() => run('open_guide', { id: g.id })}>
                <span className="face">{first ? <img src={pic(`item/${first.item}/thumb?${g.changed}`)} alt="" loading="lazy" draggable={false} /> : <Icon name="guide" size={28} />}</span>
                <span className="under"><b>{g.title || 'Untitled guide'}</b><small>{g.steps.length === 1 ? '1 step' : `${g.steps.length} steps`}, {ago(g.changed).toLowerCase()}</small></span>
              </button>
              <div className="acts"><button className="icon" aria-label="Remove guide" title="Remove" onClick={() => ask('remove_guide', { id: g.id, gone: true }).then(() => say('Guide removed.', () => ask('remove_guide', { id: g.id, gone: false })), () => {})}><Icon name="trash" size={15} /></button></div>
            </article>
          )
        })}
        {shown.map((i) => (
          <article key={i.id} className={`cell ${picked.includes(i.id) ? 'picked' : ''}`}>
            <button className="body" aria-label={isPic(i) ? 'Open picture' : i.kind === 'video' ? 'Open video' : 'Copy text'} onClick={() => open(i)}>
              {isPic(i) || i.kind === 'video'
                ? <span className="face"><img src={thumb(i)} alt="" loading="lazy" draggable={false} />{i.kind === 'video' && <i className="len"><Icon name="play" size={10} fill />{clock(i.ms)}</i>}</span>
                : i.kind === 'color' ? <span className="face" style={{ background: i.text! }} /> : <span className="face words">{i.text!.slice(0, 300)}</span>}
              <span className="under"><small>{i.id === current ? <em>Ready to paste</em> : i.kind === 'color' ? i.text : ago(i.created)}</small></span>
            </button>
            <button className="pick" role="checkbox" aria-checked={picked.includes(i.id)} aria-label="Select" title="Select" onClick={() => flip(i.id)}>{picked.includes(i.id) && <Icon name="check" size={12} />}</button>
            <div className="acts">
              <button className="icon" aria-label="Copy" title="Copy" onClick={() => ask('copy_item', { id: i.id }).then(() => say('Copied.'), () => {})}><Icon name="copy" size={15} /></button>
              <button className={i.pinned ? 'icon on' : 'icon'} aria-label={i.pinned ? 'Unpin' : 'Pin'} title={i.pinned ? 'Unpin' : 'Pin'} onClick={() => ask('pin_item', { id: i.id, on: !i.pinned }).catch(() => {})}><Icon name="pin" size={15} fill={i.pinned} /></button>
              <button className="icon" aria-label="Remove" title="Remove" onClick={() => remove([i.id])}><Icon name="trash" size={15} /></button>
            </div>
          </article>
        ))}
        {!shown.length && !books.length && show !== 'guides' && <p className="empty">{find ? `Nothing found for “${q.trim()}”.` : show === 'videos' ? 'Choose Record to make your first video.' : show === 'text' ? 'Text you copy shows up here.' : 'Take a snip and it shows up here.'}</p>}
      </div>
      {picked.length > 0 ? (
        <div className="dock">
          <span>{picked.length} selected</span>
          <button className="pill primary" disabled={!pics.length} title={pics.length ? undefined : 'Select pictures to make a guide'} onClick={() => ask('new_guide', { items: pics }).then(() => setPicked([]), () => {})}><Icon name="guide" size={15} />Make guide</button>
          <button className="pill" onClick={() => remove(picked)}><Icon name="trash" size={15} />Remove</button>
          <button className="icon" aria-label="Clear selection" title="Clear selection (Esc)" onClick={() => setPicked([])}><Icon name="x" size={15} /></button>
        </div>
      ) : note && <div className="dock" role="status"><span>{note.text}</span>{note.undo && <button className="pill" onClick={() => { note.undo!(); setNote(null) }}>Undo</button>}</div>}
    </div>
  )
}

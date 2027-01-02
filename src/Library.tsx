import { getCurrentWindow } from '@tauri-apps/api/window'
import { memo, useCallback, useDeferredValue, useEffect, useRef, useState, type ReactNode } from 'react'
import { ago, call, clock, isPic, keepSame, pic, run, searchText, thumb, useEvent, useSame, useUpdate, type Folder, type Guide, type Item } from './api'
import { Compare } from './Compare'
import { tr, useLang } from './lang'
import { Icon } from './Icon'
import { dayKey, dayName, joinedBytes, LAYOUTS, type Layout } from './join'
import { Menu } from './Menu'

type Show = 'all' | 'pictures' | 'videos' | 'text' | 'guides'
const SHOW: [Show, string][] = [['all', 'All'], ['pictures', 'Pictures'], ['videos', 'Videos'], ['text', 'Text'], ['guides', 'Guides']]
/** What the grid is limited to: one day, one folder or one tag. */
type Place = { day?: string; folder?: number; tag?: string } | null
type Thing = Item | Guide

/** Gets out of the way first, so that this window is not in the picture. */
export const act = async (what: string) => { await getCurrentWindow().minimize().catch(() => {}); setTimeout(() => run('do_action', { what }), 250) }
const remember = (key: string, value: string) => { try { localStorage.setItem(key, value) } catch { /* private mode */ } }

/** The small picture on a card in a pile. */
const face = (t: Thing): ReactNode => {
  if ('steps' in t) {
    const first = t.steps.find((s) => s.item)
    return first ? <img src={pic(`item/${first.item}/thumb?${t.changed}`)} alt="" loading="lazy" draggable={false} /> : <Icon name="guide" size={24} />
  }
  if (t.kind === 'color') return <i style={{ background: t.text! }} />
  if (t.kind === 'text') return <em>{t.text!.slice(0, 90)}</em>
  return <><img src={thumb(t)} alt="" loading="lazy" draggable={false} />{t.kind === 'video' && <b><Icon name="play" size={10} fill /></b>}</>
}

/** A day or folder as a small pile of tilted cards that spread out when pointed at. */
function Pile({ name, things, folder, open, drop }: { name: string; things: Thing[]; folder?: boolean; open: () => void; drop?: (ids: string) => void }) {
  const plain = (t: Thing) => +('kind' in t && (t.kind === 'text' || t.kind === 'color'))
  const top = [...things].sort((a, b) => plain(a) - plain(b)).slice(0, 4), n = top.length
  return (
    <button className="stack" aria-label={tr('{0}, {1} items', name, things.length)} onClick={open}
      onDragOver={drop && ((e) => { e.preventDefault(); e.currentTarget.dataset.over = '1' })}
      onDragLeave={drop && ((e) => { delete e.currentTarget.dataset.over })}
      onDrop={drop && ((e) => { e.preventDefault(); delete e.currentTarget.dataset.over; drop(e.dataTransfer.getData('text/plain')) })}>
      <span className="fan" data-n={n}>
        {n ? top.map((t, i) => <span key={t.id} className="card" style={{ '--at': i - (n - 1) / 2, '--lean': [-5, 6, -10, 11][i], zIndex: n - i } as React.CSSProperties}>{face(t)}</span>) : <Icon name="folder" size={30} />}
      </span>
      <span className="label">{folder && <Icon name="folder" size={14} />}<b>{name}</b><small>{things.length}</small></span>
    </button>
  )
}

/** A one-line name field: Enter keeps it, Esc or clicking away stops. */
export function NameField({ start = '', hint, done, stop }: { start?: string; hint: string; done: (name: string) => void; stop?: () => void }) {
  const [v, setV] = useState(start)
  return (
    <form className="name" onSubmit={(e) => { e.preventDefault(); if (v.trim()) { done(v); setV('') } }} onKeyDown={(e) => { if (e.key === 'Escape' && stop) { e.stopPropagation(); stop() } }}>
      <input autoFocus aria-label={hint} placeholder={hint} value={v} maxLength={60} onChange={(e) => setV(e.target.value)} onBlur={() => stop?.()} />
    </form>
  )
}

type CellDo = { open: (i: Item) => void; flip: (id: number) => void; edit: (i: Item) => void; copy: (i: Item) => void; pin: (i: Item) => void; remove: (i: Item) => void; drag: (id: number, e: React.DragEvent) => void }
/** One item in the grid. Drawn again only when something about it changes. */
const Cell = memo(function Cell({ i, picked, now, when, open, flip, edit, copy, pin, remove, drag }: { i: Item; picked: boolean; now: boolean; when: string } & CellDo) {
  useLang()
  return (
    <article className={`cell ${picked ? 'picked' : ''}`} draggable onDragStart={(e) => drag(i.id, e)}>
      <button className="body" aria-label={isPic(i) ? tr('Open picture') : i.kind === 'video' ? tr('Open video') : tr('Copy text')} onClick={() => open(i)}>
        {isPic(i) || i.kind === 'video'
          ? <span className="face"><img src={thumb(i)} alt="" loading="lazy" draggable={false} />{i.kind === 'video' && <i className="len"><Icon name="play" size={10} fill />{clock(i.ms)}</i>}</span>
          : i.kind === 'color' ? <span className="face" style={{ background: i.text! }} /> : <span className="face words">{i.text!.slice(0, 300)}</span>}
        <span className="under"><small>{now ? <em>{tr('Ready to paste')}</em> : i.kind === 'color' ? i.text : when}{i.tags.length > 0 && <i className="tagged"> · {i.tags.join(', ')}</i>}</small></span>
      </button>
      <button className="pick" role="checkbox" aria-checked={picked} aria-label={tr('Select')} title={tr('Select')} onClick={() => flip(i.id)}>{picked && <Icon name="check" size={12} />}</button>
      <div className="acts">
        {i.kind !== 'color' && <button className="icon" aria-label={tr('Edit')} title={i.kind === 'video' ? tr('Edit: cut, join, blur, speed') : i.kind === 'text' ? tr('Edit the text') : tr('Edit: arrows, notes, crop, blur')} onClick={() => edit(i)}><Icon name="pencil" size={15} /></button>}
        <button className="icon" aria-label={tr('Copy')} title={tr('Copy')} onClick={() => copy(i)}><Icon name="copy" size={15} /></button>
        <button className={i.pinned ? 'icon on' : 'icon'} aria-label={i.pinned ? tr('Unpin') : tr('Pin')} title={i.pinned ? tr('Unpin') : tr('Pin')} onClick={() => pin(i)}><Icon name="pin" size={15} fill={i.pinned} /></button>
        <button className="icon" aria-label={tr('Remove')} title={tr('Remove')} onClick={() => remove(i)}><Icon name="trash" size={15} /></button>
      </div>
    </article>
  )
})

export function Library({ active }: { active: boolean }) {
  useLang()
  const [items, setItems] = useState<Item[]>([])
  const [guides, setGuides] = useState<Guide[]>([])
  const [current, setCurrent] = useState(0)
  const [show, setShow] = useState<Show>('all')
  const [q, setQ] = useState('')
  const [picked, setPicked] = useState<number[]>([])
  const [folders, setFolders] = useState<Folder[]>([])
  const [place, setPlace] = useState<Place>(null)
  const [side, setSide] = useState(() => localStorage.getItem('side') === '1')
  const [byDay, setByDay] = useState(() => localStorage.getItem('days') !== '0')
  const [editing, setEditing] = useState<{ id: number; text: string } | null>(null)
  const [naming, setNaming] = useState<number | null>(null)
  const [over, setOver] = useState<number | null>(null)
  const [pair, setPair] = useState<[Item, Item] | null>(null)
  const [note, setNote] = useState<{ text: string; undo?: () => void } | null>(null)
  const update = useUpdate()
  const timer = useRef(0)
  const search = useRef<HTMLInputElement>(null)

  const load = useCallback(async () => {
    const r = await call<{ items: Item[]; current: number; folders: Folder[] }>('list_items')
    setItems((old) => keepSame(old, r.items)); setCurrent(r.current); setFolders(r.folders)
    setPicked((p) => p.filter((id) => id < 0 || r.items.some((i) => i.id === id)))
    setPlace((p) => p?.folder && !r.folders.some((f) => f.id === p.folder) ? null : p)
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
  const ask = <T,>(cmd: string, args?: Record<string, unknown>) => call<T>(cmd, args).catch((e) => { say(String(e)); throw e })
  const remove = useCallback((ids: number[]) => {
    const books = ids.filter((id) => id < 0), things = ids.filter((id) => id > 0)
    const guidesGone = (gone: boolean) => Promise.all(books.map((id) => ask('remove_guide', { id: -id, gone })))
    Promise.all([things.length ? ask('remove_items', { ids: things }) : null, guidesGone(true)])
      .then(() => say(ids.length > 1 ? `${ids.length} items removed.` : 'Removed.', () => { if (things.length) ask('undo_remove'); guidesGone(false) }), () => {})
    setPicked([])
  }, [say])

  useEffect(() => {
    if (!active || pair || editing) return
    const f = (e: KeyboardEvent) => {
      const typing = /INPUT|TEXTAREA/.test((e.target as HTMLElement).tagName)
      if (e.ctrlKey && e.key === 'f') search.current?.focus()
      else if (e.key === 'Escape') { if (picked.length || q) { setPicked([]); setQ('') } else setPlace(null) }
      else if (e.key === 'Delete' && !typing && picked.length) remove(picked)
      else return
      e.preventDefault()
    }
    addEventListener('keydown', f)
    return () => removeEventListener('keydown', f)
  }, [active, picked, remove, pair, editing, q])

  // Typing comes first. The results follow as soon as there is time.
  const find = useDeferredValue(q).trim().toLowerCase(), has = (...t: (string | null)[]) => !find || t.some((x) => x?.toLowerCase().includes(find))
  const day = (t: Thing) => dayKey('created' in t ? t.created : t.changed)
  const inPlace = (t: Thing) => !place || (place.day ? day(t) === place.day : place.folder ? t.folder === place.folder : t.tags.includes(place.tag!))
  const shown = show === 'guides' ? [] : items.filter((i) => (show === 'all' || (show === 'pictures' ? isPic(i) : show === 'videos' ? i.kind === 'video' : !isPic(i) && i.kind !== 'video')) && inPlace(i) && (!find || searchText(i).includes(find)))
  const books = show === 'guides' || (show === 'all' && (find || place)) ? guides.filter((g) => inPlace(g) && has(g.title, ...g.tags, g.intro, ...g.steps.flatMap((s) => [s.title, s.text]))) : []
  const flip = (id: number) => setPicked(picked.includes(id) ? picked.filter((x) => x !== id) : [...picked, id])
  const open = (i: Item) => {
    if (picked.length && isPic(i)) flip(i.id)
    else if (isPic(i) || i.kind === 'video') run('open_editor', { id: i.id })
    else ask('copy_item', { id: i.id }).then(() => say('Copied.'), () => {})
  }
  const edit = (i: Item) => i.kind === 'text' ? setEditing({ id: i.id, text: i.text! }) : run('open_editor', { id: i.id })
  const days = (list: Thing[]) => {
    const m = new Map<string, Thing[]>()
    for (const t of list) { const d = day(t), l = m.get(d); if (l) l.push(t); else m.set(d, [t]) }
    return [...m].sort((a, b) => b[0].localeCompare(a[0]))
  }
  // Today stays a normal grid; earlier days become piles.
  const grouped = byDay && !find && !place && show !== 'guides'
  const today = dayKey(Date.now())
  const todays = grouped ? shown.filter((i) => day(i) === today) : shown
  const earlier = grouped ? days([...shown, ...(show === 'all' ? guides : [])].filter((t) => day(t) !== today)) : []
  const inFolder = (f: Folder) => [...shown, ...(show === 'all' ? guides : [])].filter((t) => t.folder === f.id)
  const pics = picked.filter((id) => items.some((i) => i.id === id && isPic(i)))
  const tags = [...new Set([...items, ...guides].flatMap((t) => t.tags))].sort((a, b) => a.localeCompare(b))
  const count = (p: { folder?: number; tag?: string }) => [...items, ...guides].filter((t) => p.folder ? t.folder === p.folder : t.tags.includes(p.tag!)).length
  const sort = (ids: number[], o: { folder?: number; tag?: string; on?: boolean }) =>
    ask('sort_items', { items: ids.filter((id) => id > 0), guides: ids.filter((id) => id < 0).map((id) => -id), folder: o.folder ?? null, tag: o.tag ?? null, on: o.on ?? true })
  const move = (ids: number[], folder: number) => sort(ids, { folder }).then(() => {
    setPicked([])
    say(folder ? `Moved to ${folders.find((f) => f.id === folder)?.name ?? 'the folder'}.` : 'Taken out of the folder.')
  }, () => {})
  const dropped = (data: string, folder: number) => { const ids = data.split(',').map(Number).filter(Boolean); if (ids.length) move(ids, folder) }
  const withSide = side || folders.length > 0 || tags.length > 0
  const pickedThings: Thing[] = [...items, ...guides.map((g) => ({ ...g, id: -g.id }))].filter((t) => picked.includes(t.id))
  const joinPics = async (how: Layout) => {
    try {
      await call('add_frame', await joinedBytes(pics.map((id) => items.find((i) => i.id === id)!), how))
      setPicked([]); say('Joined. The new picture is copied and in your library.')
    } catch (e) { say(String(e)) }
  }
  const drag = (id: number, e: React.DragEvent) => { e.dataTransfer.effectAllowed = 'move'; e.dataTransfer.setData('text/plain', String(picked.includes(id) ? picked : id)) }
  const cellDo: CellDo = {
    open: useSame(open), flip: useSame(flip), edit: useSame(edit), drag: useSame(drag),
    copy: useSame((i: Item) => { ask('copy_item', { id: i.id }).then(() => say('Copied.'), () => {}) }),
    pin: useSame((i: Item) => { ask('pin_item', { id: i.id, on: !i.pinned }).catch(() => {}) }),
    remove: useSame((i: Item) => remove([i.id])),
  }
  const n = shown.length + books.length

  return (
    <div className="library">
      <header>
        <div className="seg">{SHOW.map(([id, label]) => <button key={id} aria-pressed={show === id} onClick={() => { setShow(id); setPicked([]) }}>{tr(label)}</button>)}</div>
        <input ref={search} type="search" aria-label={tr('Search text, guides and words in pictures')} placeholder={tr('Search, also in pictures')} value={q} onChange={(e) => setQ(e.target.value)} />
        {update?.stage === 'ready' && <button className="pill fresh" title={tr('Restarts the app with version {0}', update.version)} onClick={() => ask('install_update').catch(() => {})}><i />{tr('Update')}</button>}
        <button className="icon" aria-label={tr('Group by day')} title={byDay ? tr('Show everything in one list') : tr('Group by day')} aria-pressed={byDay} onClick={() => { setByDay(!byDay); setPlace(null); remember('days', byDay ? '0' : '1') }}><Icon name="days" /></button>
        {!folders.length && !tags.length && <button className="icon" aria-label={tr('Folders')} title={tr('Folders')} aria-pressed={side} onClick={() => { setSide(!side); remember('side', side ? '' : '1') }}><Icon name="folder" /></button>}
        <button className="icon" aria-label={tr('Suggest a feature or report a bug')} title={tr('Suggest a feature or report a bug')} onClick={() => run('open_settings', { tab: 'feedback' })}><Icon name="idea" /></button>
        <button className="icon" aria-label={tr('Settings')} title={tr('Settings')} onClick={() => run('open_settings', { tab: null })}><Icon name="set" /></button>
        <button className="pill" onClick={() => act('record')}><Icon name="record" size={16} />{tr('Record')}</button>
        <button className="pill primary" onClick={() => act('area')}><Icon name="area" size={16} />{tr('Snip')}</button>
      </header>
      <div className="body2">
        {withSide && (
          <nav aria-label={tr('Folders and tags')}>
            <button aria-current={!place} onClick={() => setPlace(null)}><Icon name="home" size={15} /><span>{tr('Everything')}</span></button>
            <h2>{tr('Folders')}<button className="icon" aria-label={tr('New folder')} title={tr('New folder')} onClick={() => setNaming(0)}><Icon name="plus" size={14} /></button></h2>
            {naming === 0 && <NameField hint={tr('Name, such as a client')} stop={() => setNaming(null)} done={(name) => { ask('folder', { what: 'add', id: 0, name }).then(() => setNaming(null), () => {}) }} />}
            {!folders.length && naming !== 0 && <p>{tr('Keep the things of one client or project together.')}</p>}
            {folders.map((f) => naming === f.id
              ? <NameField key={f.id} start={f.name} hint={tr('Name of the folder')} stop={() => setNaming(null)} done={(name) => { ask('folder', { what: 'rename', id: f.id, name }).then(() => setNaming(null), () => {}) }} />
              : (
                <div key={f.id} className={over === f.id ? 'spot over' : 'spot'} onDragOver={(e) => { e.preventDefault(); setOver(f.id) }} onDragLeave={() => setOver(null)}
                  onDrop={(e) => { e.preventDefault(); setOver(null); dropped(e.dataTransfer.getData('text/plain'), f.id) }}>
                  <button aria-current={place?.folder === f.id} title={f.name} onClick={() => setPlace({ folder: f.id })} onDoubleClick={() => setNaming(f.id)}><Icon name="folder" size={15} /><span>{f.name}</span><small>{count({ folder: f.id })}</small></button>
                  <button className="icon" aria-label={tr('Rename {0}', f.name)} title={tr('Rename')} onClick={() => setNaming(f.id)}><Icon name="pencil" size={13} /></button>
                  <button className="icon" aria-label={tr('Remove the folder {0}', f.name)} title={tr('Remove the folder. Its items stay')}
                    onClick={() => ask('folder', { what: 'remove', id: f.id, name: '' }).then(() => say('Folder removed. Its items are in your history.', () => ask('folder', { what: 'restore', id: f.id, name: '' })), () => {})}><Icon name="trash" size={13} /></button>
                </div>
              ))}
            {tags.length > 0 && <h2>{tr('Tags')}</h2>}
            {tags.map((t) => <button key={t} aria-current={place?.tag === t} title={t} onClick={() => setPlace({ tag: t })}><Icon name="tag" size={15} /><span>{t}</span><small>{count({ tag: t })}</small></button>)}
          </nav>
        )}
        <div className="grid">
          {place?.day && (
            <div className="crumb">
              <button className="pill" onClick={() => { setPlace(null); setPicked([]) }}><Icon name="back" size={14} />{tr('All days')}</button>
              <b>{dayName(place.day, true)}</b>
              <small>{n === 1 ? tr('1 item') : tr('{0} items', n)}</small>
              {shown.length > 0 && <button className="link" onClick={() => setPicked(shown.map((i) => i.id))}>{tr('Select all')}</button>}
            </div>
          )}
          {grouped && (todays.length > 0 || earlier.length > 0) && <h2>{tr('Today')}{!todays.length && <small>{tr('Nothing yet')}</small>}</h2>}
          {show === 'guides' && <button className="cell new" onClick={() => ask('new_guide', { items: [] }).catch(() => {})}><Icon name="plus" />{tr('New guide')}</button>}
          {show === 'guides' && <button className="cell new" title={tr('Every click becomes a step with a picture')} onClick={() => act('steps')}><Icon name="steps" />{tr('From my clicks')}</button>}
          {books.map((g) => {
            const first = g.steps.find((s) => s.item)
            return (
              <article key={`g${g.id}`} className={`cell ${picked.includes(-g.id) ? 'picked' : ''}`} draggable onDragStart={(e) => drag(-g.id, e)}>
                <button className="body" onClick={() => run('open_guide', { id: g.id })}>
                  <span className="face">{first ? <img src={pic(`item/${first.item}/thumb?${g.changed}`)} alt="" loading="lazy" draggable={false} /> : <Icon name="guide" size={28} />}</span>
                  <span className="under"><b>{g.title || tr('Untitled guide')}</b><small>{g.steps.length === 1 ? tr('1 step') : tr('{0} steps', g.steps.length)}, {ago(g.changed).toLowerCase()}</small></span>
                </button>
                <button className="pick" role="checkbox" aria-checked={picked.includes(-g.id)} aria-label={tr('Select')} title={tr('Select')} onClick={() => flip(-g.id)}>{picked.includes(-g.id) && <Icon name="check" size={12} />}</button>
                <div className="acts">
                  <button className="icon" aria-label={tr('Edit')} title={tr('Edit the guide')} onClick={() => run('open_guide', { id: g.id })}><Icon name="pencil" size={15} /></button>
                  <button className="icon" aria-label={tr('Remove guide')} title={tr('Remove')} onClick={() => ask('remove_guide', { id: g.id, gone: true }).then(() => say('Guide removed.', () => ask('remove_guide', { id: g.id, gone: false })), () => {})}><Icon name="trash" size={15} /></button>
                </div>
              </article>
            )
          })}
          {todays.map((i) => <Cell key={i.id} i={i} picked={picked.includes(i.id)} now={i.id === current} when={ago(i.created)} {...cellDo} />)}
          {earlier.length > 0 && <h2>{tr('Earlier')}</h2>}
          {earlier.map(([d, things]) => <Pile key={d} name={dayName(d)} things={things} open={() => { setPlace({ day: d }); setPicked([]) }} />)}
          {grouped && folders.length > 0 && (shown.length > 0 || show === 'all') && <>
            <h2>{tr('Folders')}</h2>
            {folders.map((f) => <Pile key={`f${f.id}`} folder name={f.name} things={inFolder(f)} open={() => { setPlace({ folder: f.id }); setPicked([]) }} drop={(ids) => dropped(ids, f.id)} />)}
          </>}
          {!shown.length && !books.length && !earlier.length && show !== 'guides' && <p className="empty">{find ? tr('Nothing found for “{0}”.', q.trim()) : place?.folder ? tr('Nothing here yet. Drag things onto the folder, or select them and choose Folder.') : show === 'videos' ? tr('Choose Record to make your first video.') : show === 'text' ? tr('Text you copy shows up here.') : tr('Take a snip and it shows up here.')}</p>}
        </div>
      </div>
      {editing && (
        <div className="veil" onPointerDown={(e) => { if (e.target === e.currentTarget) setEditing(null) }}>
          <form role="dialog" aria-label={tr('Edit the text')} onSubmit={(e) => { e.preventDefault(); ask('edit_text', { id: editing.id, text: editing.text }).then(() => { setEditing(null); say('Text saved.') }, () => {}) }}
            onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); setEditing(null) } if (e.key === 'Enter' && e.ctrlKey) e.currentTarget.requestSubmit() }}>
            <textarea autoFocus aria-label={tr('Text')} value={editing.text} onChange={(e) => setEditing({ ...editing, text: e.target.value })} />
            <footer><button type="button" className="pill" onClick={() => setEditing(null)}>{tr('Cancel')}</button><button className="pill primary" disabled={!editing.text.trim()}>{tr('Save')}</button></footer>
          </form>
        </div>
      )}
      {pair && <Compare pair={pair} close={() => setPair(null)} />}
      {picked.length > 0 ? (
        <div className="dock">
          <span>{tr('{0} selected', picked.length)}</span>
          <button className="pill primary" disabled={!pics.length} title={pics.length ? undefined : tr('Select pictures to make a guide')} onClick={() => ask('new_guide', { items: pics }).then(() => setPicked([]), () => {})}><Icon name="guide" size={15} />{tr('Make guide')}</button>
          {pics.length > 1 && <Menu up label={tr('Join in one picture')} className="pill" button={<><Icon name="join" size={15} />{tr('Join')}</>}>
            {LAYOUTS.filter(([id]) => id !== 'grid' || pics.length > 2).map(([id, name]) => <button key={id} onClick={() => joinPics(id)}>{tr(name)}</button>)}
          </Menu>}
          {pics.length === 2 && picked.length === 2 && <button className="pill" onClick={() => setPair([items.find((i) => i.id === picked[0])!, items.find((i) => i.id === picked[1])!])}><Icon name="compare" size={15} />{tr('Compare')}</button>}
          <Menu up keep label={tr('Put in a folder')} className="pill" button={<><Icon name="folder" size={15} />{tr('Folder')}</>}>
            {(shut) => <>
              {folders.map((f) => <button key={f.id} onClick={() => { shut(); move(picked, f.id) }}>{f.name}</button>)}
              {pickedThings.some((t) => t.folder && folders.some((f) => f.id === t.folder)) && <button onClick={() => { shut(); move(picked, 0) }}>{tr('No folder')}</button>}
              {folders.length > 0 && <hr />}
              <NameField hint={tr('New folder')} done={(name) => { shut(); ask<number>('folder', { what: 'add', id: 0, name }).then((id) => move(picked, id), () => {}) }} />
            </>}
          </Menu>
          <Menu up keep label={tr('Add or remove tags')} className="pill" button={<><Icon name="tag" size={15} />{tr('Tag')}</>}>
            {tags.map((t) => {
              const all = pickedThings.length > 0 && pickedThings.every((x) => x.tags.includes(t))
              return <button key={t} role="menuitemcheckbox" aria-checked={all} onClick={() => sort(picked, { tag: t, on: !all }).catch(() => {})}><Icon name={all ? 'check' : 'tag'} size={14} />{t}</button>
            })}
            {tags.length > 0 && <hr />}
            <NameField hint={tr('New tag')} done={(t) => { sort(picked, { tag: t }).catch(() => {}) }} />
          </Menu>
          <button className="pill" onClick={() => remove(picked)}><Icon name="trash" size={15} />{tr('Remove')}</button>
          <button className="icon" aria-label={tr('Clear selection')} title={tr('Clear selection (Esc)')} onClick={() => setPicked([])}><Icon name="x" size={15} /></button>
        </div>
      ) : note && <div className="dock" role="status"><span>{tr(note.text)}</span>{note.undo && <button className="pill" onClick={() => { note.undo!(); setNote(null) }}>{tr('Undo')}</button>}</div>}
    </div>
  )
}

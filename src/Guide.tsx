import { useCallback, useEffect, useRef, useState } from 'react'
import { call, pic, run, thumb, useEvent, isPic, type Guide, type Item, type Step } from './api'
import { tr } from './lang'
import { Icon } from './Icon'
import { act } from './Library'
import type { TabProps } from './Tabs'
import { Menu } from './Menu'
import { drawSlide, makeFile, makeHtml, pictures, plain, type FileKind, type Pics } from './export'

const KINDS: [FileKind, string][] = [['pdf', 'PDF'], ['docx', 'Word'], ['pptx', 'PowerPoint'], ['html', 'Web page']]
type Row = Step & { key: number }

/** A text box that grows with its text. */
function Grow({ value, onChange, label, className }: { value: string; onChange: (v: string) => void; label: string; className?: string }) {
  const ref = useRef<HTMLTextAreaElement>(null)
  useEffect(() => { const t = ref.current!; t.style.height = '0'; t.style.height = `${t.scrollHeight}px` })
  return <textarea ref={ref} className={className} rows={1} aria-label={label} placeholder={label} value={value} onChange={(e) => onChange(e.target.value)} />
}

export function GuideView({ id, active, leaving }: TabProps) {
  const [title, setTitle] = useState('')
  const [intro, setIntro] = useState('')
  const [rows, setRows] = useState<Row[] | null>(null)
  const [revs, setRevs] = useState<Record<number, number>>({})
  const [slides, setSlides] = useState(false)
  const [at, setAt] = useState(0)
  const [status, setStatus] = useState('')
  const [busy, setBusy] = useState(false)
  const [drag, setDrag] = useState<number | null>(null)
  const [lift, setLift] = useState<number | null>(null)
  const [library, setLibrary] = useState<Item[]>([])
  const [pics, setPics] = useState<Pics>({})
  const n = useRef(0), dirty = useRef(false), timer = useRef(0)
  const slide = useRef<HTMLCanvasElement>(null)
  const rowsOf = (s: Step[]) => s.map((x) => ({ ...x, key: ++n.current }))

  useEffect(() => { call<Guide>('get_guide', { id }).then((g) => { setTitle(g.title); setIntro(g.intro); setRows(rowsOf(g.steps)) }, (e) => setStatus(String(e))) }, [id])

  const steps = (rows ?? []).map(({ title, text, item }): Step => ({ title, text, item }))
  const guide: Guide = { id, title, intro, steps, changed: 0, folder: null, tags: [] }
  const now = useRef(guide)
  now.current = guide
  const save = useCallback(async () => {
    clearTimeout(timer.current)
    if (!dirty.current) return
    dirty.current = false
    const { title, intro, steps } = now.current
    try { await call('save_guide', { id, title, intro, steps }) } catch (e) { dirty.current = true; setStatus(String(e)); throw e }
  }, [id])
  const touch = () => { dirty.current = true; setStatus(''); clearTimeout(timer.current); timer.current = window.setTimeout(() => save().catch(() => {}), 500) }
  useEffect(() => { leaving(save) }, [save])

  // Pictures can be marked up in their own tab, so their version is checked when something changes.
  const ids = steps.flatMap((s) => s.item ?? []).join()
  const look = useCallback(async () => {
    setLibrary((await call<{ items: Item[] }>('list_items')).items.filter(isPic))
    const all = await Promise.all(ids.split(',').filter(Boolean).map((i) => call<Item>('get_item', { id: Number(i) }).catch(() => null)))
    setRevs(Object.fromEntries(all.filter((i) => !!i).map((i) => [i.id, i.rev])))
  }, [ids])
  useEffect(() => { look() }, [look])
  useEvent('items', look)

  const version = JSON.stringify(revs)
  useEffect(() => { if (slides) pictures(now.current, revs).then(setPics, (e) => setStatus(String(e))) }, [slides, ids, version])
  useEffect(() => {
    const c = slide.current
    if (slides && c) { c.width = 1600; c.height = 900; drawSlide(c.getContext('2d')!, guide, at, pics) }
  })
  useEffect(() => { if (at > steps.length) setAt(steps.length) }, [steps.length, at])
  useEffect(() => {
    if (!active || !slides) return
    const f = (e: KeyboardEvent) => {
      if (['ArrowRight', 'ArrowDown', ' ', 'PageDown'].includes(e.key)) setAt((a) => Math.min(now.current.steps.length, a + 1))
      else if (['ArrowLeft', 'ArrowUp', 'PageUp'].includes(e.key)) setAt((a) => Math.max(0, a - 1))
      else return
      e.preventDefault()
    }
    addEventListener('keydown', f)
    return () => removeEventListener('keydown', f)
  }, [active, slides])

  if (!rows) return <div className="guide"><p className="empty">{tr(status)}</p></div>
  const set = (l: Row[]) => { setRows(l); touch() }
  const edit = (i: number, v: Partial<Step>) => set(rows.map((r, j) => j === i ? { ...r, ...v } : r))
  const shift = (from: number, to: number) => { if (to < 0 || to >= rows.length) return; const l = [...rows]; l.splice(to, 0, ...l.splice(from, 1)); set(l) }
  const add = async (items: number[], to?: number) => {
    try {
      const made = await call<Step[]>('add_steps', { items })
      if (to == null) set([...rows, ...rowsOf(made)]); else edit(to, { item: made[0].item })
    } catch (e) { setStatus(String(e)) }
  }
  const work = async (text: string, f: () => Promise<string>) => {
    setBusy(true); setStatus(text)
    try { setStatus(await f()) } catch (e) { setStatus(String(e)) }
    setBusy(false)
  }
  const make = (kind: FileKind, name: string) => work(`Making the ${name} file`, async () => {
    const file = await makeFile(kind, guide, await pictures(guide, revs))
    return await call<boolean>('export_guide', file, { headers: { 'x-name': encodeURIComponent(`${title.trim().slice(0, 80) || 'Guide'}.${kind}`) } }) ? `${name} saved.` : ''
  })
  const choose = (pick: (i: number) => void) => library.length
    ? <div className="shelf">{library.map((i) => <button key={i.id} aria-label={tr('Use this picture')} onClick={() => pick(i.id)}><img src={thumb(i)} alt="" loading="lazy" /></button>)}</div>
    : <p>{tr('Take a snip first. It shows up here.')}</p>

  return (
    <div className="guide">
      <header>
        <div className="seg"><button aria-pressed={!slides} onClick={() => setSlides(false)}>{tr('Steps')}</button><button aria-pressed={slides} onClick={() => setSlides(true)}>{tr('Slides')}</button></div>
        <span className="status" role="status">{tr(status)}</span>
        <button className="pill" disabled={busy || !rows.length} title={tr('Copy everything, to paste in an email or document')} onClick={() => work('', async () => { await call('copy_guide', { html: makeHtml(guide, await pictures(guide, revs), true), text: plain(guide) }); return 'Copied.' })}><Icon name="copy" size={15} />{tr('Copy all')}</button>
        <Menu label={tr('Export')} className="pill primary" disabled={busy || !rows.length} button={<>{tr('Export')}<Icon name="down" size={13} /></>}>
          {KINDS.map(([k, name]) => <button key={k} onClick={() => make(k, tr(name))}>{tr(name)}</button>)}
        </Menu>
      </header>
      {slides ? (
        <div className="slides">
          <canvas ref={slide} aria-label={at ? tr('Step {0}', at) : tr('First slide')} />
          <div><button className="icon" aria-label={tr('Previous')} disabled={!at} onClick={() => setAt(at - 1)}><Icon name="back" /></button><span>{tr('{0} of {1}', at + 1, steps.length + 1)}</span><button className="icon" aria-label={tr('Next')} disabled={at >= steps.length} onClick={() => setAt(at + 1)}><Icon name="next" /></button></div>
        </div>
      ) : (
        <div className="sheetpage">
          <div className="sheetbody">
            <Grow className="big" label={tr('Guide title')} value={title} onChange={(v) => { setTitle(v.replace(/\n/g, ' ')); touch() }} />
            <Grow label={tr('Short introduction (optional)')} value={intro} onChange={(v) => { setIntro(v); touch() }} />
            {rows.map((r, i) => (
              <article key={r.key} className={drag === r.key ? 'held' : ''} draggable={lift === r.key}
                onDragStart={(e) => { e.dataTransfer.effectAllowed = 'move'; e.dataTransfer.setData('text/plain', ''); setDrag(r.key) }} onDragEnd={() => { setDrag(null); setLift(null) }}
                onDragOver={(e) => e.preventDefault()} onDragEnter={() => { if (drag != null && drag !== r.key) shift(rows.findIndex((x) => x.key === drag), i) }}>
                <div className="side">
                  <b>{i + 1}</b>
                  <button className="icon grip" aria-label={tr('Move step {0}. Use the up and down arrow keys', i + 1)} title={tr('Drag to move')} onPointerDown={() => setLift(r.key)} onPointerUp={() => setLift(null)} onKeyDown={(e) => { if (e.key === 'ArrowUp') shift(i, i - 1); else if (e.key === 'ArrowDown') shift(i, i + 1); else return; e.preventDefault() }}><Icon name="grip" size={16} /></button>
                </div>
                <div className="words">
                  <Grow className="head" label={tr('What to do')} value={r.title} onChange={(v) => edit(i, { title: v.replace(/\n/g, ' ') })} />
                  <Grow label={tr('Details (optional)')} value={r.text} onChange={(v) => edit(i, { text: v })} />
                  {r.item ? (
                    <div className="shot">
                      <img src={pic(`item/${r.item}/view?${revs[r.item] ?? 0}`)} alt="" draggable={false} onDoubleClick={() => run('open_editor', { id: r.item })} />
                      <div className="acts"><button className="icon" aria-label={tr('Mark up')} title={tr('Mark up')} onClick={() => run('open_editor', { id: r.item })}><Icon name="pencil" size={15} /></button><button className="icon" aria-label={tr('Remove picture')} title={tr('Remove picture')} onClick={() => edit(i, { item: null })}><Icon name="x" size={15} /></button></div>
                    </div>
                  ) : <Menu keep label={tr('Add a picture')} className="link" button={<><Icon name="photo" size={15} />{tr('Add picture')}</>}>{(shut) => choose((p) => { add([p], i); shut() })}</Menu>}
                </div>
                <button className="icon gone" aria-label={tr('Remove step {0}', i + 1)} title={tr('Remove step')} onClick={() => set(rows.filter((x) => x.key !== r.key))}><Icon name="trash" size={15} /></button>
              </article>
            ))}
            <footer>
              <Menu keep up={rows.length > 0} label={tr('Add a step with a picture')} className="pill" button={<><Icon name="photo" size={15} />{tr('Add picture step')}</>}>{(shut) => choose((p) => { add([p]); shut() })}</Menu>
              <button className="pill" onClick={() => set([...rows, ...rowsOf([{ title: '', text: '', item: null }])])}><Icon name="plus" size={15} />{tr('Add text step')}</button>
              <button className="pill" onClick={() => act('area')}><Icon name="area" size={15} />{tr('New snip')}</button>
            </footer>
          </div>
        </div>
      )}
    </div>
  )
}

import { useCallback, useEffect, useState } from 'react'
import { call } from './api'
import { tr } from './lang'
import { Icon } from './Icon'

type Reply = { id: number; name: string; text: string }

/** Texts that are used again and again. A click puts one into the program that was open before. */
export function Replies({ find, say }: { find: string; say: (text: string, undo?: () => void) => void }) {
  const [all, setAll] = useState<Reply[]>([])
  const [edit, setEdit] = useState<Reply | null>(null)
  const load = useCallback(async () => { try { setAll(JSON.parse(await call<string | null>('get_kept', { what: 'replies' }) ?? '[]')) } catch { setAll([]) } }, [])
  useEffect(() => { load() }, [load])
  const keep = (l: Reply[]) => { setAll(l); call('set_kept', { what: 'replies', value: JSON.stringify(l) }).catch((e) => { say(String(e)); load() }) }
  const done = () => {
    if (!edit?.text.trim()) return
    const r = { ...edit, name: edit.name.trim(), text: edit.text }
    keep(all.some((x) => x.id === r.id) ? all.map((x) => x.id === r.id ? r : x) : [...all, r])
    setEdit(null)
  }
  const form = edit && (
    <form className="reply" onSubmit={(e) => { e.preventDefault(); done() }} onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); setEdit(null) } else if (e.key.startsWith('Arrow') || e.key === 'Delete') e.stopPropagation(); if (e.key === 'Enter' && e.ctrlKey) done() }}>
      <input autoFocus aria-label={tr('Name')} placeholder={tr('Name, such as Address')} value={edit.name} onChange={(e) => setEdit({ ...edit, name: e.target.value })} />
      <textarea aria-label={tr('Text')} placeholder={tr('The text to paste')} value={edit.text} onChange={(e) => setEdit({ ...edit, text: e.target.value })} />
      <div><button type="button" className="pill" onClick={() => setEdit(null)}>{tr('Cancel')}</button><button className="pill primary" disabled={!edit.text.trim()}>{tr('Save')}</button></div>
    </form>
  )
  const shown = all.filter((r) => !find || (r.name + ' ' + r.text).toLowerCase().includes(find))
  return <>
    {shown.map((r) => edit?.id === r.id ? <div key={r.id}>{form}</div> : (
      <article key={r.id}>
        <button className="body" aria-label={r.name ? tr('Paste {0}', r.name) : tr('Paste this reply')} onClick={() => call('paste_reply', { text: r.text }).catch((e) => say(String(e)))}>
          <span><span className="text">{r.name && <b>{r.name}</b>}{r.text.slice(0, 200)}</span></span>
        </button>
        <div className="acts">
          <button className="icon" aria-label={tr('Change')} title={tr('Change')} onClick={() => setEdit(r)}><Icon name="pencil" size={15} /></button>
          <button className="icon remove" aria-label={tr('Remove')} title={tr('Remove')} onClick={() => { const before = all; keep(all.filter((x) => x.id !== r.id)); say('Removed.', () => keep(before)) }}><Icon name="trash" size={15} /></button>
        </div>
      </article>
    ))}
    {edit && !all.some((r) => r.id === edit.id) ? form : <button className="dash" onClick={() => setEdit({ id: Math.max(0, ...all.map((r) => r.id)) + 1, name: '', text: '' })}><Icon name="plus" size={15} />{tr('New reply')}</button>}
    {!all.length && !edit && <p className="empty">{tr('Save texts you send often, such as your address or a quotation message. A click pastes them where you were typing.')}</p>}
  </>
}

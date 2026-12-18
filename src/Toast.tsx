import { useCallback, useEffect, useState } from 'react'
import { call, pic, run, useEvent } from './api'
import { Icon } from './Icon'

type T = { title: string; body: string; id: number | null; button: string; count: number | null }

export function Toast() {
  const [t, setT] = useState<T | null>(null)
  const load = useCallback(async () => setT(await call<T>('toast_state')), [])
  useEffect(() => { load() }, [load])
  useEvent('toast', load)
  if (!t) return null
  return (
    <div className="toast" role="status">
      {t.id && <img src={pic(`item/${t.id}/thumb?0`)} alt="" />}
      {t.count && <b className="count">{t.count}</b>}
      <div><b>{t.title}</b><span>{t.body}</span></div>
      {t.id && <button onClick={() => run('open_editor', { id: t.id })}>{t.button}</button>}
      {!t.id && t.button && <button onClick={() => run('install_update')}>{t.button}</button>}
      {!t.count && <button className="icon" aria-label="Close" onClick={() => run('hide_window')}><Icon name="x" size={14} /></button>}
    </div>
  )
}

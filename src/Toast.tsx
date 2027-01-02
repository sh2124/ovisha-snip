import { useCallback, useEffect, useState } from 'react'
import { call, pic, run, useEvent } from './api'
import { tr } from './lang'
import { Icon } from './Icon'

type T = { title: string; body: string; id: number | null; button: string; count: number | null; code: string }

export function Toast() {
  const [t, setT] = useState<T | null>(null)
  const load = useCallback(async () => setT(await call<T>('toast_state')), [])
  useEffect(() => { load() }, [load])
  useEvent('toast', load)
  if (!t) return null
  return (
    <div className="toast" role="status">
      {t.id && <button className="see" aria-label={tr('Mark up')} onClick={() => run('open_editor', { id: t.id })}><img src={pic(`item/${t.id}/thumb?0`)} alt="" /></button>}
      {t.count && <b className="count">{t.count}</b>}
      <div><b>{tr(t.title)}</b><span>{t.code ? t.body : tr(t.body)}</span></div>
      {t.code && <button onClick={() => run('use_code')}>{tr(t.button)}</button>}
      {!t.code && t.id && <button onClick={() => run('open_editor', { id: t.id })}>{tr(t.button)}</button>}
      {!t.code && !t.id && t.button && <button onClick={() => run('install_update')}>{tr(t.button)}</button>}
      {t.id && t.button === 'Mark up' && <button className="icon" aria-label={tr('Pin to the screen')} title={tr('Pin to the screen')} onClick={() => run('pin_to_screen', { id: t.id })}><Icon name="front" size={16} /></button>}
      {!t.count && <button className="icon" aria-label={tr('Close')} onClick={() => run('hide_window')}><Icon name="x" size={14} /></button>}
    </div>
  )
}

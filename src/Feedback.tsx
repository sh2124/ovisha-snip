import { useEffect, useState } from 'react'
import { call, useUpdate } from './api'
import { tr } from './lang'
import { Icon } from './Icon'

type Kind = 'feature' | 'bug'
type Draft = { kind: Kind; title: string; what: string; more: string; name: string }
const EMPTY: Draft = { kind: 'feature', title: '', what: '', more: '', name: '' }
const WORDS: Record<Kind, { title: string; hint: string; what: string; more: string }> = {
  feature: { title: 'Name of your idea', hint: 'Such as: Record only one monitor', what: 'What should it do?', more: 'How would it help you?' },
  bug: { title: 'What is wrong?', hint: 'Such as: The video has no sound', what: 'What happened?', more: 'How can we see it too? List the steps' },
}

async function windowsName() {
  const nav = navigator as Navigator & { userAgentData?: { platform: string; getHighEntropyValues?: (h: string[]) => Promise<{ platform?: string; platformVersion?: string }> } }
  const v = await nav.userAgentData?.getHighEntropyValues?.(['platformVersion']).catch(() => null)
  const n = v?.platformVersion ?? ''
  return v?.platform === 'Windows' && n ? `Windows ${Number(n.split('.')[0]) >= 13 ? '11' : '10'}` : 'Windows'
}

/** A polite email to the team. Nothing is sent from here: the person checks it and presses Send themselves. */
export function email(d: Draft, version: string, system: string) {
  const bug = d.kind === 'bug'
  const part = (head: string, text: string) => text.trim() ? `${head}\n${text.trim()}\n\n` : ''
  return {
    subject: `Ovisha Snip ${bug ? 'bug report' : 'feature suggestion'}: ${d.title.trim()}`,
    body: `Hello Ovisha Snip team,\n\n${bug ? 'I found a problem in Ovisha Snip and would like to report it.' : 'I have a suggestion for a new feature in Ovisha Snip.'}\n\n`
      + part(bug ? 'PROBLEM' : 'SUGGESTION', d.title) + part(bug ? 'WHAT HAPPENED' : 'WHAT IT SHOULD DO', d.what) + part(bug ? 'STEPS TO SEE IT' : 'HOW IT WOULD HELP', d.more)
      + `DETAILS\nApp version: ${version}\nSystem: ${system}\n\nThank you for your time.\n\nKind regards,\n${d.name.trim() || 'An Ovisha Snip user'}`,
  }
}
const saved = (): Draft => { try { return { ...EMPTY, ...JSON.parse(localStorage.getItem('feedback') ?? '{}') } } catch { return EMPTY } }

export function Feedback() {
  const [d, setD] = useState(saved)
  const [to, setTo] = useState('')
  const [system, setSystem] = useState('Windows')
  const [status, setStatus] = useState('')
  const version = useUpdate()?.current ?? ''
  useEffect(() => { call<string>('mailbox').then(setTo); windowsName().then(setSystem) }, [])
  const change = (p: Partial<Draft>) => {
    const n = { ...d, ...p }
    setD(n); setStatus('')
    try { localStorage.setItem('feedback', JSON.stringify(n)) } catch { /* private mode */ }
  }
  const w = WORDS[d.kind], ready = !!d.title.trim() && !!d.what.trim(), mail = email(d, version, system)
  const open = (gmail: boolean) => call<boolean>('write_email', { ...mail, gmail }).then(
    (filled) => setStatus(filled ? 'Your email is open. Check it, then choose Send.' : 'Your email is open and the message is copied. Press Ctrl + V in it, then choose Send.'),
    (e) => setStatus(String(e)))
  return (
    <form className="feedback" onSubmit={(e) => { e.preventDefault(); if (ready) open(true) }}>
      <div className="seg">{([['feature', 'Suggest a feature'], ['bug', 'Report a bug']] as const).map(([k, name]) => <button key={k} type="button" aria-pressed={d.kind === k} onClick={() => change({ kind: k })}>{tr(name)}</button>)}</div>
      <label>{tr(w.title)}<input value={d.title} maxLength={120} placeholder={tr(w.hint)} onChange={(e) => change({ title: e.target.value })} /></label>
      <label>{tr(w.what)}<textarea rows={4} value={d.what} maxLength={4000} onChange={(e) => change({ what: e.target.value })} /></label>
      <label><span>{tr(w.more)} <small>{tr('(optional)')}</small></span><textarea rows={3} value={d.more} maxLength={4000} onChange={(e) => change({ more: e.target.value })} /></label>
      <label><span>{tr('Your name')} <small>{tr('(optional)')}</small></span><input value={d.name} maxLength={80} onChange={(e) => change({ name: e.target.value })} /></label>
      <details><summary>{tr('See the email')}</summary><pre>{`To: ${to}\nSubject: ${mail.subject}\n\n${mail.body}`}</pre></details>
      <footer>
        <button className="pill primary" disabled={!ready}><Icon name="mail" size={15} />{tr('Open in Gmail')}</button>
        <button type="button" className="pill" disabled={!ready} onClick={() => open(false)}>{tr('Open in my mail app')}</button>
        {(d.title || d.what || d.more) && <button type="button" className="link" onClick={() => change({ title: '', what: '', more: '' })}>{tr('Clear')}</button>}
      </footer>
      <p role="status">{tr(status) || (ready ? [tr('Nothing is sent before you choose Send in your email.'), d.kind === 'bug' && tr('You can paste a snip of the problem in it too.')].filter(Boolean).join(' ') : tr('Fill in the first two to continue.'))}</p>
    </form>
  )
}

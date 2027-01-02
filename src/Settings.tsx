import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react'
import { ACTIONS, FLOAT_ACTIONS, keyText } from './actions'
import { call, run, useEvent, useUpdate, type Settings } from './api'
import { Feedback } from './Feedback'
import { languageName, tr } from './lang'
import { Icon, type IconName } from './Icon'
import { Switch } from './Switch'
import { getBrand, NO_BRAND, readLogo, setBrand, type Brand } from './brand'
import { cameras } from './Cam'
import { BUILT_IN, LANGUAGES } from './languages'

type Flag = { [K in keyof Settings]: Settings[K] extends boolean ? K : never }[keyof Settings]
type Tab = 'general' | 'record' | 'keys' | 'float' | 'guides' | 'privacy' | 'feedback'
const TABS: [Tab, string, IconName][] = [['general', 'General', 'set'], ['record', 'Recording', 'record'], ['keys', 'Shortcuts', 'keys'], ['float', 'Floating button', 'float'], ['guides', 'Guides', 'guide'], ['privacy', 'Privacy', 'shield'], ['feedback', 'Feedback', 'idea']]
const INSIDE: [string, string][] = [['1 – 8', 'Change mode while capturing'], ['Esc', 'Cancel a capture or close the clipboard'], ['↑ ↓ Enter', 'Choose an item in the clipboard and copy it'], ['Delete', 'Remove the chosen clipboard item or shape'], ['A, B, N, X', 'Arrow, box, note and blur in Mark up'], ['T', 'Read the text in Mark up'], ['G', 'Background in Mark up'], ['Ctrl + Z', 'Undo in Mark up']]
const appName = (exe: string) => { const n = exe.replace(/\.exe$/i, ''); return n[0].toUpperCase() + n.slice(1) }

type Press = Pick<KeyboardEvent, 'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey' | 'code'>
const held = (e: Press) => [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', e.metaKey && 'Super'].filter(Boolean) as string[]
/** Turns a key press into text like `Alt+Shift+S`, or null when it cannot be a shortcut. */
function readKeys(e: Press): string | null {
  const key = /^Key[A-Z]$/.test(e.code) ? e.code.slice(3) : /^Digit\d$/.test(e.code) ? e.code.slice(5) : /^F\d{1,2}$|^PrintScreen$|^Space$/.test(e.code) ? e.code : null
  const mods = held(e)
  if (!key || (!mods.length || (mods.length === 1 && mods[0] === 'Shift')) && !/^F\d|^Print/.test(key)) return null
  return [...mods, key].join('+')
}

const Caps = ({ k }: { k: string }) => <span className="caps">{keyText(k).split(' + ').map((x) => <kbd key={x}>{x}</kbd>)}</span>

const megabytes = (b: number) => b < 1e6 ? tr('less than 1 MB') : b < 1e9 ? `${Math.round(b / 1e6)} MB` : `${(b / 1e9).toFixed(1)} GB`

export function SettingsView({ active }: { active: boolean }) {
  const [set, setSet] = useState<Settings | null>(null)
  const [defaults, setDefaults] = useState<Settings | null>(null)
  const [errors, setErrors] = useState<Record<string, string>>({})
  const [tab, setTab] = useState<Tab>('general')
  const [rec, setRec] = useState<string | null>(null)
  const [now, setNow] = useState<string[]>([])
  const [apps, setApps] = useState<string[] | null>(null)
  const [used, setUsed] = useState<number | null>(null)
  /** Choosing a language to add, or the code of the one that is being downloaded */
  const [adding, setAdding] = useState<string | null>(null)
  const [noLanguage, setNoLanguage] = useState('')
  const [fail, setFail] = useState('')
  const [brand, setB] = useState<Brand>(NO_BRAND)
  useEffect(() => { getBrand().then(setB) }, [])
  const dress = (v: Partial<Brand>) => { const b = { ...brand, ...v }; setB(b); setFail(''); setBrand(b).catch((e) => setFail(String(e))) }
  const [cams, setCams] = useState<MediaDeviceInfo[]>([])
  useEffect(() => {
    if (!active || tab !== 'record' || !navigator.mediaDevices) return
    const f = () => cameras().then(setCams, () => {})
    f(); navigator.mediaDevices.addEventListener('devicechange', f)
    return () => navigator.mediaDevices.removeEventListener('devicechange', f)
  }, [active, tab])
  const update = useUpdate()
  const first = useRef(true)
  const load = useCallback(async () => {
    const r = await call<{ settings: Settings; defaults: Settings; keyErrors: Record<string, string>; tab: Tab | '' }>('get_settings')
    setSet(r.settings); setDefaults(r.defaults); setErrors(r.keyErrors)
    if (first.current && r.tab) setTab(r.tab)
    first.current = false
  }, [])
  useEffect(() => { load() }, [load])
  useEffect(() => { if (active) call<number>('storage').then(setUsed, () => {}) }, [active])
  useEvent('settings', load)
  useEvent('tab', (t) => setTab(t as Tab))

  const save = (v: Partial<Settings>) => {
    const next = { ...set!, ...v }
    setSet(next); setFail('')
    return call('set_settings', { settings: next }).catch((e) => { setFail(String(e)); load() })
  }
  const stop = useCallback(() => { setRec(null); setNow([]); call('pause_keys', { on: false }).then(load) }, [load])

  // Listens to the whole window while a new shortcut is being pressed.
  useEffect(() => {
    if (!rec || !set) return
    const key = (e: KeyboardEvent) => {
      e.preventDefault(); e.stopPropagation()
      setNow(held(e))
      // Windows reports Print Screen only when it is let go.
      if (e.type === 'keyup' && e.code !== 'PrintScreen') return
      if (e.code === 'Escape') return stop()
      const k = readKeys(e)
      if (!k) return
      const used = ACTIONS.find((a) => a.id !== rec && set.keys[a.id] === k)
      const keys = { ...set.keys, [rec]: k }
      if (used) keys[used.id] = ''
      save({ keys }).then(() => { stop(); if (used) setFail(`${keyText(k)} was used for “${tr(used.label)}”. That action has no shortcut now.`) })
    }
    addEventListener('keydown', key, true); addEventListener('keyup', key, true); addEventListener('blur', stop)
    return () => { removeEventListener('keydown', key, true); removeEventListener('keyup', key, true); removeEventListener('blur', stop) }
  })
  if (!set || !defaults) return null

  const flag = (id: Flag, label: string, hint?: string) => (
    <div className="row"><div><b>{tr(label)}</b>{hint && <small>{tr(hint)}</small>}</div><Switch label={tr(label)} on={set[id]} flip={() => save({ [id]: !set[id] })} /></div>
  )
  const group = (title: string | null, body: ReactNode, foot?: string) => <section>{title && <h2>{tr(title)}</h2>}<div className="card">{body}</div>{foot && <small>{tr(foot)}</small>}</section>
  const changed = ACTIONS.some((a) => set.keys[a.id] !== defaults.keys[a.id])

  return (
    <div className="settings">
      <nav aria-label={tr('Settings')}>
        {TABS.map(([id, label, icon]) => <button key={id} aria-current={tab === id ? 'page' : undefined} onClick={() => { setTab(id); setFail('') }}><Icon name={icon} />{tr(label)}</button>)}
      </nav>
      <div className="page">
        {fail && <p className="alert" role="alert">{tr(fail)}</p>}

        {tab === 'general' && <>
          {group('Keep in history', <>
            {flag('saveSnips', 'Snips')}
            {flag('saveText', 'Copied text', 'When off, copy and paste still works. Only the history skips it.')}
            {flag('saveImages', 'Pictures from other apps')}
            <div className="row"><div><b>{tr('Number of items')}</b><small>{tr('The oldest go first. Pinned items always stay.')}</small></div>
              <div className="seg">{[25, 50, 100, 500].map((n) => <button key={n} aria-pressed={set.limit === n} onClick={() => save({ limit: n })}>{n}</button>)}</div></div>
            <div className="row"><div><b>{tr('Space used')}</b></div><span className="value">{used == null ? '' : megabytes(used)}</span></div>
          </>)}
          {group('Text in pictures', <div className="chips">
            {set.languages.map((c) => <button key={c} disabled={set.languages.length === 1} aria-label={tr('Remove {0}', languageName(c, LANGUAGES[c]))} onClick={() => save({ languages: set.languages.filter((x) => x !== c) })}>{languageName(c, LANGUAGES[c] ?? c)}<Icon name="x" /></button>)}
            {adding == null && <button className="dash" onClick={() => { setAdding(''); setNoLanguage('') }}><Icon name="plus" />{tr('Add language')}</button>}
          </div>, 'Text is read on this computer. Fewer languages read faster.')}
          {group(null, flag('readPictures', 'Find text in pictures', 'Reads new snips in the background, so that search finds words in them'))}
          {adding != null && noLanguage && <p className="alert" role="alert">{tr(noLanguage)}</p>}
          {adding != null && group('Choose a language', <div className="chips">
            {Object.entries(LANGUAGES).filter(([c]) => !set.languages.includes(c)).map(([c, name]) => <button key={c} disabled={!!adding} onClick={async () => {
              setNoLanguage('')
              if (!BUILT_IN.includes(c)) { setAdding(c); try { await call('add_language', { code: c }) } catch (e) { setNoLanguage(String(e)); return setAdding('') } }
              save({ languages: [...set.languages, c] }); setAdding(null)
            }}>{adding === c ? tr('Downloading') : languageName(c, name)}</button>)}
            <button className="dash" disabled={!!adding} onClick={() => setAdding(null)}>{tr('Cancel')}</button>
          </div>, 'A new language is downloaded once. It is smaller than 6 MB.')}
          {group('After a snip or recording', <>{flag('animate', 'Fly into the floating button', 'A short animation shows that it is saved and ready to paste')}{flag('hidePrivate', 'Hide phone numbers and emails', 'Covers them in every new snip before it is copied, which takes a moment. Small or unclear text can be missed, so look before you share.')}{flag('saveFile', 'Also save as a file', 'In Pictures or Videos, in the Ovisha Snip folder')}</>)}
          {group('Language', <div className="row"><div><b>{tr('Menus')}</b></div><div className="seg">{([['system', tr('Like Windows')], ['en', 'English'], ['hi', 'हिन्दी'], ['mr', 'मराठी']] as const).map(([id, name]) => <button key={id} lang={id === 'system' ? undefined : id} aria-pressed={set.uiLanguage === id} onClick={() => save({ uiLanguage: id })}>{name}</button>)}</div></div>)}
          {group('Look', <div className="row"><div><b>{tr('Colors')}</b></div><div className="seg">{([['system', 'Like Windows'], ['light', 'Light'], ['dark', 'Dark']] as const).map(([id, name]) => <button key={id} aria-pressed={set.theme === id} onClick={() => save({ theme: id })}>{tr(name)}</button>)}</div></div>)}
          {group('Windows', flag('startWithWindows', 'Start with Windows'))}
          {update && group('Updates', <>
            {flag('autoUpdate', 'Update by itself', 'Downloads new versions in the background')}
            <div className="row"><div><b>{tr('Version {0}', update.current)}</b>{update.stage && <small role="status">{{ checking: tr('Looking for a new version'), latest: tr('You have the newest version'), ready: tr('Version {0} is ready', update.version), failed: tr('Could not reach the update server. Try again later.') }[update.stage]}</small>}</div>
              {update.stage === 'ready' ? <button className="pill primary" onClick={() => call('install_update').catch((e) => setFail(String(e)))}>{tr('Restart and update')}</button>
                : <button className="pill" disabled={update.stage === 'checking'} onClick={() => run('check_update')}>{tr('Check now')}</button>}</div>
          </>)}
        </>}

        {tab === 'record' && <>
          {group('Sound', <>
            {flag('recSystem', 'Computer sound')}
            {flag('recMic', 'Microphone')}
          </>, 'You can also change these on the bar before you start.')}
          {group('Before it starts', <>
            <div className="row"><div><b>{tr('Countdown')}</b></div>
              <div className="seg">{[0, 3, 5, 10].map((n) => <button key={n} aria-pressed={set.recWait === n} onClick={() => save({ recWait: n })}>{n ? tr('{0} s', n) : tr('Off')}</button>)}</div></div>
            {flag('recScript', 'Teleprompter', 'Your text on the screen, to read aloud. It is not in the video.')}
          </>)}
          {group('Mouse', <>
            {flag('recPointer', 'Show the pointer')}
            {flag('recClicks', 'Show a ring on clicks')}
            {flag('recZoom', 'Zoom in on clicks', 'Moves closer where you click, and back after two seconds')}
          </>)}
          {group('Keyboard', flag('recKeys', 'Show shortcuts', 'Such as Ctrl + C. What you type is never shown.'))}
          {group('Camera', <>
            {flag('recCam', 'Show the camera', 'A round picture in a corner of the recording')}
            <div className="row"><div><b>{tr('Camera')}</b>{set.cam === 'phone' && <small>{tr('A code to scan appears when you record')}</small>}</div>
              <select aria-label={tr('Camera')} value={cams.some((c) => c.deviceId === set.cam) || set.cam === 'phone' ? set.cam : ''} onChange={(e) => save({ cam: e.target.value })}>
                <option value="">{cams[0]?.label || tr('First camera')}</option>
                {cams.filter((c, i) => i > 0 || c.deviceId === set.cam).map((c, i) => <option key={c.deviceId} value={c.deviceId}>{c.label || tr('Camera {0}', i + 2)}</option>)}
                <option value="phone">{tr('My phone over Wi-Fi')}</option>
              </select></div>
          </>)}
          <p className="plain">{tr('Videos are MP4, 30 frames a second. Full HD takes about 30 MB a minute.')}</p>
        </>}

        {tab === 'keys' && <>
          {group('Anywhere in Windows', ACTIONS.map((a) => (
            <div className="row key" key={a.id}>
              <Icon name={a.icon} />
              <div><b>{tr(a.label)}</b>{errors[a.id] && <small className="bad">{tr(errors[a.id])}</small>}</div>
              <button className="keys" aria-label={tr('Change the shortcut for {0}', tr(a.label))} aria-pressed={rec === a.id}
                onClick={() => { if (rec) return stop(); setFail(''); run('pause_keys', { on: true }); setRec(a.id) }}>
                {rec === a.id ? (now.length ? <Caps k={now.join('+')} /> : tr('Press new keys')) : set.keys[a.id] ? <Caps k={set.keys[a.id]} /> : tr('Add')}
              </button>
              <button className="icon" aria-label={tr('Remove the shortcut for {0}', tr(a.label))} title={tr('Remove shortcut')} disabled={!set.keys[a.id] || !!rec} onClick={() => save({ keys: { ...set.keys, [a.id]: '' } }).then(load)}><Icon name="x" /></button>
            </div>
          )), 'Click a shortcut, then press the new keys. Esc cancels.')}
          <button className="soft" disabled={!changed} onClick={() => save({ keys: defaults.keys }).then(load)}>{tr('Reset all shortcuts')}</button>
          {group('Inside Ovisha Snip', INSIDE.map(([k, what]) => <div className="row key" key={k}><div>{tr(what)}</div><span className="caps"><kbd>{k}</kbd></span></div>))}
        </>}

        {tab === 'float' && <>
          {group(null, flag('floatOn', 'Show the floating button', 'Click it for a new snip. Point at it for more. Drag it anywhere.'))}
          {set.floatOn && <>
            {group('Buttons', <>
              <div className="preview"><span className={`float open ${set.floatVertical ? 'down' : 'right'}`}><span className="pillbox"><span className="main"><Icon name="area" /><i /></span>{FLOAT_ACTIONS.filter((a) => set.floatButtons.includes(a.id)).map((a) => <span key={a.id}><Icon name={a.icon} /></span>)}<span className="off"><Icon name="x" /></span></span></span></div>
              {FLOAT_ACTIONS.map((a) => (
                <div className="row key" key={a.id}><Icon name={a.icon} /><div><b>{tr(a.label)}</b></div>
                  <Switch label={tr(a.label)} on={set.floatButtons.includes(a.id)} flip={() => save({ floatButtons: set.floatButtons.includes(a.id) ? set.floatButtons.filter((x) => x !== a.id) : [...set.floatButtons, a.id] })} /></div>
              ))}
            </>)}
            {group('Look', <>
              <div className="row"><div><b>{tr('Opens')}</b></div><div className="seg"><button aria-pressed={!set.floatVertical} onClick={() => save({ floatVertical: false })}>{tr('Sideways')}</button><button aria-pressed={set.floatVertical} onClick={() => save({ floatVertical: true })}>{tr('Up or down')}</button></div></div>
              {flag('floatFade', 'See-through when not in use')}
            </>)}
          </>}
        </>}

        {tab === 'guides' && <>
          {group('Your brand', <>
            <div className="row"><div><b>{tr('Logo')}</b></div>
              {brand.logo && <img className="logo" src={brand.logo} alt={tr('Your logo')} />}
              <label className="pill pickfile">{brand.logo ? tr('Change') : tr('Choose picture')}<input type="file" accept="image/*" onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ''; if (f) readLogo(f).then((logo) => dress({ logo }), (x) => setFail(String(x))) }} /></label>
              {brand.logo && <button className="icon" aria-label={tr('Remove logo')} title={tr('Remove logo')} onClick={() => dress({ logo: '' })}><Icon name="trash" size={16} /></button>}
            </div>
            <div className="row"><div><b>{tr('Name')}</b></div><input className="text" aria-label={tr('Name')} placeholder={tr('Company name')} value={brand.name} maxLength={80} onChange={(e) => dress({ name: e.target.value })} /></div>
            <div className="row"><div><b>{tr('Color')}</b></div><input type="color" aria-label={tr('Color')} value={brand.color} onChange={(e) => dress({ color: e.target.value })} />{brand.color.toLowerCase() !== NO_BRAND.color.toLowerCase() && <button className="pill" onClick={() => dress({ color: NO_BRAND.color })}>{tr('Reset')}</button>}</div>
          </>, 'Shown on guides you export as PDF, Word, PowerPoint or a web page.')}
        </>}

        {tab === 'feedback' && <Feedback />}
        {tab === 'privacy' && <>
          {group('Never save from these apps', <div className="chips">
            {set.blocked.map((b) => <button key={b} aria-label={tr('Remove {0}', appName(b))} onClick={() => save({ blocked: set.blocked.filter((x) => x !== b) })}>{appName(b)}<Icon name="x" /></button>)}
            {!apps && <button className="dash" onClick={async () => setApps(await call<string[]>('running_apps'))}><Icon name="plus" />{tr('Add app')}</button>}
          </div>, 'Copying still works in these apps. Nothing from them is kept.')}
          {apps && group('Choose an app that is open now', <div className="chips">
            {apps.filter((a) => !set.blocked.includes(a)).map((a) => <button key={a} onClick={() => { save({ blocked: [...set.blocked, a] }); setApps(null) }}>{appName(a)}</button>)}
            <button className="dash" onClick={() => setApps(null)}>{tr('Cancel')}</button>
          </div>)}
          <p className="plain">{tr('Your history stays on this computer. Nothing is uploaded.')}</p>
        </>}
      </div>
    </div>
  )
}

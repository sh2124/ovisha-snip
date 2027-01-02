const agent = navigator.userAgent
export const mac = /Mac OS X/.test(agent), linux = /Linux/.test(agent)
/** As people call it */
export const SYSTEM = mac ? 'your Mac' : linux ? 'your computer' : 'Windows'

// On a Mac ⌘ does what Ctrl does elsewhere. The screens only ask for Ctrl, so here ⌘ counts as that too.
if (mac) addEventListener('keydown', (e) => { if (e.metaKey && !e.ctrlKey) Object.defineProperty(e, 'ctrlKey', { get: () => true }) }, true)
/** The real Ctrl key, for choosing shortcuts */
export const realCtrl = (e: { ctrlKey: boolean }) => e instanceof KeyboardEvent ? e.getModifierState('Control') : e.ctrlKey

const SIGNS: [RegExp, string][] = mac ? [[/\bCtrl\b/, '⌃'], [/\bAlt\b/, '⌥'], [/\bShift\b/, '⇧'], [/\bSuper\b/, '⌘']] : linux ? [] : [[/\bSuper\b/, 'Win']]
/** A shortcut as the keys of this computer are labelled */
export const keyText = (k?: string) => SIGNS.reduce((t, [from, to]) => t.replace(from, to), k ?? '').replaceAll('+', ' + ')
/** `Ctrl + C` in a sentence, which is ⌘C on a Mac */
export const ctrl = (key: string) => mac ? `⌘${key}` : `Ctrl + ${key}`

import type { IconName } from './Icon'

/** The same list as `ACTIONS` in `store.rs`. */
export const ACTIONS: { id: string; label: string; icon: IconName }[] = [
  { id: 'area', label: 'New snip', icon: 'area' },
  { id: 'window', label: 'Snip a window', icon: 'window' },
  { id: 'full', label: 'Snip full screen', icon: 'full' },
  { id: 'free', label: 'Snip freeform', icon: 'free' },
  { id: 'repeat', label: 'Repeat last area', icon: 'repeat' },
  { id: 'record', label: 'Record the screen', icon: 'record' },
  { id: 'steps', label: 'Make a guide from clicks', icon: 'steps' },
  { id: 'scroll', label: 'Scrolling capture', icon: 'scroll' },
  { id: 'pin', label: 'Pin last snip to the screen', icon: 'front' },
  { id: 'text', label: 'Copy text from screen', icon: 'text' },
  { id: 'color', label: 'Pick a color', icon: 'color' },
  { id: 'panel', label: 'Open clipboard', icon: 'clip' },
  { id: 'replies', label: 'Saved replies', icon: 'reply' },
  { id: 'home', label: 'Open Ovisha Snip', icon: 'home' },
  { id: 'float', label: 'Show or hide floating button', icon: 'float' },
]
/** What can be on the floating button. A new snip is always its main click. */
export const FLOAT_ACTIONS = ACTIONS.filter((a) => !['area', 'float'].includes(a.id))
export const keyText = (k?: string) => (k ?? '').replace('Super', 'Win').replaceAll('+', ' + ')

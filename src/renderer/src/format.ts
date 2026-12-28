const isMac = navigator.platform.toLowerCase().includes('mac')

const KEY_LABELS: Record<string, string> = {
  Ctrl: isMac ? '⌃' : 'Ctrl',
  Alt: isMac ? '⌥' : 'Alt',
  Shift: isMac ? '⇧' : 'Shift',
  Super: isMac ? '⌘' : 'Win',
  Space: 'Space',
  Backquote: '`',
  Minus: '-',
  Equal: '=',
  BracketLeft: '[',
  BracketRight: ']',
  Backslash: '\\',
  Semicolon: ';',
  Quote: "'",
  Comma: ',',
  Period: '.',
  Slash: '/',
  ArrowUp: '↑',
  ArrowDown: '↓',
  ArrowLeft: '←',
  ArrowRight: '→',
  MouseMiddle: 'Mouse wheel button',
  MouseBack: 'Mouse back button',
  MouseForward: 'Mouse forward button',
  AudioVolumeUp: 'Volume up',
  AudioVolumeDown: 'Volume down',
  AudioVolumeMute: 'Mute',
  MediaPlayPause: 'Play/Pause',
  MediaStop: 'Stop',
  MediaTrackNext: 'Next track',
  MediaTrackPrevious: 'Previous track',
  ScrollLock: 'Scroll Lock'
}

/** Whether a shortcut is a mouse button rather than keys. */
export function isMouseButton(shortcut: string): boolean {
  return shortcut.startsWith('Mouse')
}

/** `Ctrl+Shift+KeyD` → `['Ctrl', 'Shift', 'D']` */
export function shortcutKeys(shortcut: string): string[] {
  return shortcut
    .split('+')
    .filter(Boolean)
    .map((part) => {
      if (KEY_LABELS[part]) return KEY_LABELS[part]
      if (part.startsWith('Key')) return part.slice(3)
      if (part.startsWith('Digit')) return part.slice(5)
      if (part.startsWith('Numpad')) return `Num ${part.slice(6)}`
      // `LaunchMail` → `Launch Mail`
      return part.replace(/([a-z])([A-Z])/g, '$1 $2')
    })
}

const MODIFIER_CODES = new Set([
  'ControlLeft',
  'ControlRight',
  'ShiftLeft',
  'ShiftRight',
  'AltLeft',
  'AltRight',
  'MetaLeft',
  'MetaRight'
])

/** Keys nobody types with, so a shortcut can take one over on its own. */
const SPARE_KEY = /^(F([1-9]|1\d|2[0-4])|Pause|ScrollLock|Insert|(Audio|Media|Browser|Launch)\w+)$/

/** What these do in nearly every app, with Ctrl (or ⌘) alone. */
const EVERYDAY: Record<string, string> = { KeyC: 'copies', KeyV: 'pastes', KeyX: 'cuts', KeyZ: 'undoes' }

const KEYPAD_TIP = 'On a programmable keypad, set the key to send F13 to F24 in the software that came with it.'

/**
 * Reads a shortcut from a keydown event: the accelerator, or why these keys cannot be one.
 * `null` while only modifiers are held.
 */
export function readShortcut(e: KeyboardEvent): { shortcut: string } | { refused: string } | null {
  if (MODIFIER_CODES.has(e.code)) return null
  if (!e.code || e.code === 'Unidentified') {
    return { refused: `That key does not say which key it is, so it cannot be a shortcut. ${KEYPAD_TIP}` }
  }
  const parts: string[] = []
  if (e.ctrlKey) parts.push('Ctrl')
  if (e.altKey) parts.push('Alt')
  if (e.shiftKey) parts.push('Shift')
  if (e.metaKey) parts.push('Super')
  const modifiers = parts.join('+')
  const pressed = shortcutKeys([...parts, e.code].join('+')).join('+')
  // A key people type with would stop working everywhere else. Shift does not change that.
  if ((modifiers === '' || modifiers === 'Shift') && !SPARE_KEY.test(e.code)) {
    return {
      refused: `That sends a plain ${pressed}, which you need for typing. Hold ${isMac ? '⌃, ⌥ or ⌘' : 'Ctrl, Alt or Win'} with it, or use another key. ${KEYPAD_TIP}`
    }
  }
  if (modifiers === (isMac ? 'Super' : 'Ctrl') && EVERYDAY[e.code]) {
    return { refused: `${pressed} ${EVERYDAY[e.code]} in other apps, and would stop doing so. Use something else.` }
  }
  parts.push(e.code)
  return { shortcut: parts.join('+') }
}

export function bytes(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(2)} GB`
  return `${Math.round(n / 1e6)} MB`
}

const languageNames = new Intl.DisplayNames(['en'], { type: 'language' })
export function languageName(code: string): string {
  if (code === 'auto') return 'Detect automatically'
  try {
    return languageNames.of(code) ?? code
  } catch {
    return code
  }
}

export function timeAgo(ms: number): string {
  const s = Math.max(0, Math.round((Date.now() - ms) / 1000))
  if (s < 60) return 'just now'
  if (s < 3600) return `${Math.floor(s / 60)} min ago`
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`
  return new Date(ms).toLocaleDateString(undefined, { month: 'short', day: 'numeric' })
}

export function errorText(err: unknown): string {
  const raw = err instanceof Error ? err.message : String(err)
  // Electron prefixes errors thrown across IPC.
  return raw.replace(/^Error invoking remote method '[^']+': (Error: )?/, '')
}

/** US dollars. Amounts under a cent keep enough digits to be more than zero. */
export function money(dollars: number): string {
  if (dollars === 0) return '$0.00'
  if (dollars < 0.01) return `$${dollars.toFixed(4)}`
  return `$${dollars.toFixed(2)}`
}

/** Minutes of audio, from seconds. */
export function minutes(seconds: number): string {
  if (seconds < 60) return `${Math.round(seconds)} s`
  return `${Math.round(seconds / 60).toLocaleString()} min`
}

export interface Spent {
  cost: number
  seconds: number
}

/** Adds up hourly cloud costs by the local day, week (from Monday) and month containing `now`. */
export function spentSince(
  hours: readonly { hour: number; transcribe: number; rewrite: number; seconds: number }[],
  now: Date = new Date()
): { today: Spent; week: Spent; month: Spent } {
  const day = new Date(now.getFullYear(), now.getMonth(), now.getDate())
  const week = new Date(day)
  week.setDate(day.getDate() - ((day.getDay() + 6) % 7))
  const month = new Date(now.getFullYear(), now.getMonth(), 1)
  const total = (from: Date): Spent =>
    hours
      .filter((h) => h.hour * 3_600_000 >= from.getTime())
      .reduce((sum, h) => ({ cost: sum.cost + h.transcribe + h.rewrite, seconds: sum.seconds + h.seconds }), {
        cost: 0,
        seconds: 0
      })
  return { today: total(day), week: total(week), month: total(month) }
}

/** Offers text as a file; the person chooses where it goes. */
export function saveFile(name: string, contents: string, type: string): void {
  const url = URL.createObjectURL(new Blob([contents], { type }))
  const link = document.createElement('a')
  link.href = url
  link.download = name
  link.click()
  window.setTimeout(() => URL.revokeObjectURL(url), 60_000)
}

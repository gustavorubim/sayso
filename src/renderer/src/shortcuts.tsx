import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import type { Settings } from '../../shared/types'
import type { AppState } from './App'
import { Keys } from './components'
import { isMouseButton, readShortcut } from './format'

// MouseEvent.button numbers. Left and right are missing on purpose: taking those over would
// make the computer unusable.
const MOUSE_BUTTONS: Record<number, string> = { 1: 'MouseMiddle', 3: 'MouseBack', 4: 'MouseForward' }

/** Recording gives up after this long. The engine takes its shortcuts back by itself a little later. */
const RECORDING_LIMIT_MS = 45_000

/** Shows a shortcut and records a new one from whatever is pressed: keys or, on Windows, a mouse button. */
export function ShortcutInput(props: {
  /** What the shortcut is called, for screen readers. */
  name: string
  value: string
  onChange: (shortcut: string) => Promise<boolean>
  /** Offers to leave it without a shortcut. */
  removable?: boolean
}): React.JSX.Element {
  const [recording, setRecording] = useState(false)
  const [refused, setRefused] = useState<string | null>(null)
  const root = useRef<HTMLDivElement>(null)
  const onChange = useRef(props.onChange)
  useEffect(() => {
    onChange.current = props.onChange
  })
  const withMouse = navigator.platform.startsWith('Win')

  const start = async (): Promise<void> => {
    setRefused(null)
    // Keys that are already shortcuts never reach this window, so the engine lets go of them
    // for now. If it cannot, the other keys still work.
    await window.stt.call('pause_shortcuts', { paused: true }).catch(() => null)
    setRecording(true)
  }

  // Before the page is painted: once it says "press keys", it has to be listening.
  useLayoutEffect(() => {
    if (!recording) return
    const stop = (): void => setRecording(false)
    const take = (shortcut: string): void => {
      stop()
      void onChange.current(shortcut)
    }
    const onKey = (e: KeyboardEvent): void => {
      e.preventDefault()
      e.stopPropagation()
      if (e.code === 'Escape') return stop()
      const read = readShortcut(e)
      if (!read) return
      if ('shortcut' in read) take(read.shortcut)
      else setRefused(read.refused)
    }
    const onMouseDown = (e: MouseEvent): void => {
      if (withMouse && MOUSE_BUTTONS[e.button]) e.preventDefault()
      // A click somewhere else means the person has moved on.
      else if (!root.current?.contains(e.target as Node)) stop()
    }
    const onMouseUp = (e: MouseEvent): void => {
      const button = MOUSE_BUTTONS[e.button]
      if (!withMouse || !button) return
      e.preventDefault()
      take(button)
    }
    const limit = window.setTimeout(stop, RECORDING_LIMIT_MS)
    window.addEventListener('keydown', onKey, true)
    window.addEventListener('mousedown', onMouseDown, true)
    window.addEventListener('mouseup', onMouseUp, true)
    window.addEventListener('blur', stop)
    return () => {
      window.clearTimeout(limit)
      window.removeEventListener('keydown', onKey, true)
      window.removeEventListener('mousedown', onMouseDown, true)
      window.removeEventListener('mouseup', onMouseUp, true)
      window.removeEventListener('blur', stop)
      void window.stt.call('pause_shortcuts', { paused: false }).catch(() => null)
    }
  }, [recording, withMouse])

  return (
    <div className="shortcut-input" ref={root}>
      <div className="shortcut-value">
        {recording ? (
          <span className="shortcut-wait">
            {withMouse ? 'Press keys or a mouse button…' : 'Press the new shortcut…'}
          </span>
        ) : props.value ? (
          <Keys shortcut={props.value} />
        ) : (
          <span className="row-hint">Not set</span>
        )}
      </div>
      <div className="shortcut-actions">
        <button
          type="button"
          className="btn"
          aria-label={
            recording
              ? `Cancel recording: ${props.name}`
              : `${props.value ? 'Change' : 'Set'} the shortcut: ${props.name}`
          }
          onClick={() => (recording ? setRecording(false) : void start())}
        >
          {recording ? 'Cancel' : props.value ? 'Change' : 'Set'}
        </button>
        {props.removable && props.value && !recording && (
          <button
            type="button"
            className="btn btn-quiet"
            aria-label={`Remove the shortcut: ${props.name}`}
            onClick={() => void props.onChange('')}
          >
            Remove
          </button>
        )}
      </div>
      {recording && refused && (
        <p className="shortcut-refused" role="status">
          {refused}
        </p>
      )}
    </div>
  )
}

type Mode = Settings['mode']

function ModeChoice(props: {
  name: string
  value: Mode
  disabled: boolean
  onChange: (mode: Mode) => void
}): React.JSX.Element {
  const choices: [Mode, string][] = [
    ['hold', 'Hold to talk'],
    ['toggle', 'Press on/off']
  ]
  return (
    <div className="segmented" role="radiogroup" aria-label={`How it works: ${props.name}`}>
      {choices.map(([mode, label]) => (
        <label key={mode}>
          <input
            type="radio"
            name={`mode-${props.name}`}
            checked={props.value === mode}
            disabled={props.disabled}
            onChange={() => props.onChange(mode)}
          />
          <span>{label}</span>
        </label>
      ))}
    </div>
  )
}

const FIRST: Record<Settings['output'], { name: string; does: string; rewrites: string }> = {
  paste: {
    name: 'Paste',
    does: 'Puts your words at the cursor in one go.',
    rewrites: 'Tidies the wording, then pastes it.'
  },
  type: {
    name: 'Write',
    does: 'Writes your words at the cursor without the clipboard.',
    rewrites: 'Tidies the wording, then writes it.'
  },
  copy: {
    name: 'Copy',
    does: 'Puts your words on the clipboard.',
    rewrites: 'Tidies the wording, then copies it.'
  }
}

/** The four ways to dictate, each with its own shortcut. `rewriteOnly` shows just the second column. */
export function ShortcutGrid({ s, rewriteOnly = false }: { s: AppState; rewriteOnly?: boolean }): React.JSX.Element {
  const { settings, update } = s
  const [hasKey, setHasKey] = useState(false)
  useEffect(() => void window.stt.hasRewriteKey().then(setHasKey), [])

  const first = FIRST[settings.output]
  const cards = [
    { name: first.name, does: first.does, shortcut: 'shortcut', mode: 'mode', rewrites: false },
    {
      name: `${first.name} + rewrite`,
      does: first.rewrites,
      shortcut: 'rewrite_shortcut',
      mode: 'rewrite_mode',
      rewrites: true
    },
    {
      name: 'Type',
      does: 'Types key by key, for apps that do not take pasted text.',
      shortcut: 'typing_shortcut',
      mode: 'typing_mode',
      rewrites: false
    },
    {
      name: 'Type + rewrite',
      does: 'Tidies the wording, then types it key by key.',
      shortcut: 'typing_rewrite_shortcut',
      mode: 'typing_rewrite_mode',
      rewrites: true
    }
  ] as const

  return (
    <div className="shortcut-grid">
      {cards
        .filter((card) => card.rewrites || !rewriteOnly)
        .map((card) => {
          const shortcut = settings[card.shortcut]
          const off = card.rewrites && !settings.rewrite_enabled
          // Held keys would turn text written while speaking into other shortcuts.
          const pressOnly = !card.rewrites && settings.timing === 'live' && !isMouseButton(shortcut)
          return (
            <section key={card.shortcut} className={`shortcut-card ${off ? 'is-off' : ''}`} aria-label={card.name}>
              <h3>{card.name}</h3>
              <p className="row-hint">{card.does}</p>
              {off ? (
                <div className="shortcut-input">
                  <button
                    type="button"
                    className="btn"
                    onClick={() => (hasKey ? void update({ rewrite_enabled: true }) : s.go('rewrite'))}
                  >
                    {hasKey ? 'Turn on rewriting' : 'Set up rewriting'}
                  </button>
                </div>
              ) : (
                <>
                  <ShortcutInput
                    name={card.name}
                    value={shortcut}
                    removable={card.shortcut !== 'shortcut'}
                    onChange={(value) => update({ [card.shortcut]: value })}
                  />
                  <ModeChoice
                    name={card.name}
                    value={pressOnly ? 'toggle' : settings[card.mode]}
                    disabled={pressOnly}
                    onChange={(mode) => void update({ [card.mode]: mode })}
                  />
                </>
              )}
            </section>
          )
        })}
    </div>
  )
}

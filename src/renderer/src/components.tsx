import { Component, type ReactNode, useEffect, useRef, useState } from 'react'
import type { Settings } from '../../shared/types'
import { shortcutFromEvent, shortcutKeys } from './format'

/**
 * Keeps a failure on one screen from blanking the whole window. The sidebar stays usable,
 * so the person can go somewhere else or try again.
 */
export class PageBoundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  state = { error: null as Error | null }

  static getDerivedStateFromError(error: Error): { error: Error } {
    return { error }
  }

  render(): ReactNode {
    if (!this.state.error) return this.props.children
    return (
      <div className="page page-error" role="alert">
        <header className="page-head">
          <h1>This screen could not be shown</h1>
          <p>
            Something went wrong while drawing it. Dictation keeps working. Try another screen, or quit Sayso from the
            tray and open it again.
          </p>
        </header>
        <p className="quiet fine-print">{this.state.error.message}</p>
      </div>
    )
  }
}

export function Keys({ shortcut, size = 'md' }: { shortcut: string; size?: 'md' | 'xl' }): React.JSX.Element {
  return (
    <span className={`keys keys-${size}`}>
      {shortcutKeys(shortcut).map((k, i) => (
        <kbd key={`${k}-${i}`}>{k}</kbd>
      ))}
    </span>
  )
}

export function Toggle(props: {
  label: string
  hint?: string
  checked: boolean
  onChange: (value: boolean) => void
}): React.JSX.Element {
  return (
    <label className="row">
      <span className="row-text">
        <span className="row-label">{props.label}</span>
        {props.hint && <span className="row-hint">{props.hint}</span>}
      </span>
      <input
        type="checkbox"
        className="switch"
        role="switch"
        checked={props.checked}
        onChange={(e) => props.onChange(e.target.checked)}
      />
    </label>
  )
}

export function Field(props: { label: string; hint?: string; children: React.ReactNode }): React.JSX.Element {
  return (
    <div className="row">
      <span className="row-text">
        <span className="row-label">{props.label}</span>
        {props.hint && <span className="row-hint">{props.hint}</span>}
      </span>
      <span className="row-control">{props.children}</span>
    </div>
  )
}

/** Shows the current shortcut and records a new one from the keyboard. */
export function ShortcutInput(props: {
  value: string
  onChange: (shortcut: string) => Promise<boolean>
}): React.JSX.Element {
  const [recording, setRecording] = useState(false)

  useEffect(() => {
    if (!recording) return
    const onKey = (e: KeyboardEvent): void => {
      e.preventDefault()
      e.stopPropagation()
      if (e.code === 'Escape') {
        setRecording(false)
        return
      }
      const shortcut = shortcutFromEvent(e)
      if (shortcut) {
        setRecording(false)
        void props.onChange(shortcut)
      }
    }
    window.addEventListener('keydown', onKey, true)
    return () => window.removeEventListener('keydown', onKey, true)
  }, [recording, props])

  return (
    <span className="shortcut-input">
      {recording ? <span className="shortcut-wait">Press the new shortcut…</span> : <Keys shortcut={props.value} />}
      <button type="button" className="btn" onClick={() => setRecording((r) => !r)}>
        {recording ? 'Cancel' : 'Change'}
      </button>
    </span>
  )
}

type MouseButton = Settings['mouse_button']

// MouseEvent.button numbers. Left and right are missing on purpose: taking those over would
// make the computer unusable.
const MOUSE_BUTTONS: Record<number, MouseButton> = { 1: 'middle', 3: 'back', 4: 'forward' }
const MOUSE_LABELS: Record<MouseButton, string> = {
  none: 'Not set',
  middle: 'Mouse wheel button',
  back: 'Mouse side button (back)',
  forward: 'Mouse side button (forward)'
}

/** Shows the chosen mouse button and records a new one by pressing it. */
export function MouseButtonInput(props: {
  value: MouseButton
  onChange: (button: MouseButton) => Promise<boolean>
}): React.JSX.Element {
  const [recording, setRecording] = useState(false)
  const [hint, setHint] = useState<string | null>(null)
  // The button to go back to if recording ends without a new one; null when not recording.
  const before = useRef<MouseButton | null>(null)
  const onChange = useRef(props.onChange)
  useEffect(() => {
    onChange.current = props.onChange
  })

  const start = async (): Promise<void> => {
    // The engine keeps the current button to itself, so let go of it or it could not be
    // pressed here.
    const current = props.value
    if (current !== 'none' && !(await props.onChange('none'))) return
    before.current = current
    setHint(null)
    setRecording(true)
  }

  useEffect(() => {
    if (!recording) return
    const finish = (button: MouseButton | null): void => {
      const next = button ?? before.current
      before.current = null
      setRecording(false)
      if (next && next !== 'none') void onChange.current(next)
    }
    const onDown = (e: MouseEvent): void => {
      if (MOUSE_BUTTONS[e.button]) e.preventDefault()
    }
    const onUp = (e: MouseEvent): void => {
      const button = MOUSE_BUTTONS[e.button]
      if (!button) return
      e.preventDefault()
      finish(button)
    }
    const onKey = (e: KeyboardEvent): void => {
      e.preventDefault()
      e.stopPropagation()
      if (e.code === 'Escape') finish(null)
      else setHint('That sent a key, not a mouse button. Try another button.')
    }
    const onBlur = (): void => finish(null)
    window.addEventListener('mousedown', onDown, true)
    window.addEventListener('mouseup', onUp, true)
    window.addEventListener('keydown', onKey, true)
    window.addEventListener('blur', onBlur)
    return () => {
      window.removeEventListener('mousedown', onDown, true)
      window.removeEventListener('mouseup', onUp, true)
      window.removeEventListener('keydown', onKey, true)
      window.removeEventListener('blur', onBlur)
      // Left the screen while recording, or pressed Cancel.
      if (before.current) finish(null)
    }
  }, [recording])

  return (
    <span className="shortcut-input">
      {recording ? (
        <span className="shortcut-wait" role="status">
          {hint ?? 'Press the mouse button…'}
        </span>
      ) : props.value === 'none' ? (
        <span className="row-hint">{MOUSE_LABELS.none}</span>
      ) : (
        <span className="keys keys-md">
          <kbd>{MOUSE_LABELS[props.value]}</kbd>
        </span>
      )}
      {!recording && props.value !== 'none' && (
        <button type="button" className="btn btn-quiet" onClick={() => void props.onChange('none')}>
          Remove
        </button>
      )}
      <button
        type="button"
        className="btn"
        aria-label={recording ? 'Cancel recording the typing shortcut' : 'Record the typing shortcut'}
        onClick={() => (recording ? setRecording(false) : void start())}
      >
        {recording ? 'Cancel' : props.value === 'none' ? 'Record' : 'Change'}
      </button>
    </span>
  )
}

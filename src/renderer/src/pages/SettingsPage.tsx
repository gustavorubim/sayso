import { useEffect, useState } from 'react'
import type { MicrophoneTest, Settings } from '../../../shared/types'
import type { AppState } from '../App'
import { Field, Toggle } from '../components'
import { errorText } from '../format'
import { ShortcutGrid, ShortcutInput } from '../shortcuts'

const isLinux = navigator.platform.toLowerCase().includes('linux')

const HEARD: Record<MicrophoneTest['heard'], string> = {
  good: 'Sounds good. Sayso hears you well.',
  quiet: 'Very quiet. Move closer, or turn the microphone up in your sound settings.',
  loud: 'Too loud, so it is distorted. Move back, or turn the microphone down in your sound settings.',
  silent: 'Nothing was heard. Check that the microphone is on, not muted, and the right one.'
}

function MicrophoneCheck({ device }: { device: string | null }): React.JSX.Element {
  const [listening, setListening] = useState(false)
  const [level, setLevel] = useState(0)
  const [result, setResult] = useState<string | null>(null)

  // What was found is about another microphone now.
  useEffect(() => setResult(null), [device])

  useEffect(() => {
    if (!listening) return
    return window.stt.on('level', (value) => setLevel(Math.min(1, Math.pow(value * 9, 0.7))))
  }, [listening])

  const test = async (): Promise<void> => {
    setResult(null)
    setLevel(0)
    setListening(true)
    try {
      const { heard, missing } = await window.stt.call('test_microphone')
      const instead = missing ? `${missing} is not connected, so the default microphone was tested. ` : ''
      setResult(instead + HEARD[heard])
    } catch (err) {
      setResult(errorText(err))
    } finally {
      setListening(false)
    }
  }

  return (
    <Field
      label="Test"
      hint={
        listening
          ? 'Say something, the way you normally would…'
          : (result ?? 'Listens for four seconds. Nothing is kept or sent anywhere.')
      }
    >
      {listening && (
        <span className="mic-level" aria-hidden="true">
          <i style={{ width: `${level * 100}%` }} />
        </span>
      )}
      <button type="button" className="btn" disabled={listening} onClick={() => void test()}>
        {listening ? 'Listening…' : 'Test the microphone'}
      </button>
    </Field>
  )
}

export function SettingsPage(s: AppState): React.JSX.Element {
  const [devices, setDevices] = useState<string[]>([])
  const [checking, setChecking] = useState(false)
  const [checkResult, setCheckResult] = useState<string | null>(null)

  const check = async (): Promise<void> => {
    setChecking(true)
    setCheckResult(null)
    const result = await window.stt.checkForUpdates()
    setChecking(false)
    if (result.message) setCheckResult(result.message)
    else if (result.state === 'none') setCheckResult('You have the latest version.')
    else if (result.state === 'ready') setCheckResult(`Version ${result.version} is ready. Restart to install it.`)
    else if (result.state === 'downloading') setCheckResult(`Downloading version ${result.version}…`)
    else if (result.state === 'available') setCheckResult(`Version ${result.version} is available.`)
  }

  useEffect(() => {
    window.stt
      .call('list_input_devices')
      .then(setDevices)
      .catch(() => setDevices([]))
  }, [])

  const { settings, update } = s
  const isWindows = navigator.platform.startsWith('Win')
  // Keep a saved device selectable even while it is unplugged.
  const deviceOptions =
    settings.input_device && !devices.includes(settings.input_device) ? [settings.input_device, ...devices] : devices

  return (
    <div className="page">
      <header className="page-head">
        <h1>Settings</h1>
      </header>

      <section className="block">
        <h2>Shortcuts</h2>
        <p className="quiet block-note">
          Four ways to dictate, in every app while Sayso is running. Each takes its own keys
          {isWindows && ' or mouse button'}.
        </p>
        <ShortcutGrid s={s} />
        <div className="panel">
          <Field
            label="Cancel"
            hint="Throws away what you are saying. If you have finished speaking, it stops the writing instead."
          >
            <ShortcutInput
              name="Cancel"
              value={settings.cancel_shortcut}
              removable
              onChange={(shortcut) => update({ cancel_shortcut: shortcut })}
            />
          </Field>
          <Field
            label="Write the last one again"
            hint="For when the cursor was in the wrong place, or you need the same words twice."
          >
            <ShortcutInput
              name="Write the last one again"
              value={settings.again_shortcut}
              removable
              onChange={(shortcut) => update({ again_shortcut: shortcut })}
            />
          </Field>
          <Field
            label="When text is written"
            hint={
              settings.timing === 'live'
                ? 'Each sentence appears as soon as you pause, while you keep talking. Shortcuts made of keys then always work by pressing, because held keys would get in the way of the text. Rewriting still waits until you finish.'
                : 'Everything you said appears at once when you finish.'
            }
          >
            <select
              value={settings.timing}
              onChange={(e) => void update({ timing: e.target.value as Settings['timing'] })}
              aria-label="When text is written"
            >
              <option value="after">After I finish speaking</option>
              <option value="live">As I speak, at each pause</option>
            </select>
          </Field>
        </div>
      </section>

      <section className="block">
        <h2>Computer audio</h2>
        <div className="panel">
          <Toggle
            label="Transcribe what the computer is playing"
            hint="A separate shortcut that writes down what you hear through your speakers or headphones: a call, a video, a podcast."
            checked={settings.capture_enabled}
            onChange={(v) => void update({ capture_enabled: v })}
          />
          <Field
            label="Computer audio shortcut"
            hint="Press to start, press again to stop. Text is written at the cursor each time the speaker pauses."
          >
            <ShortcutInput
              name="Computer audio"
              value={settings.capture_shortcut}
              onChange={(shortcut) => update({ capture_shortcut: shortcut })}
            />
          </Field>
        </div>
        <p className="quiet fine-print">
          This hears only what the computer plays, so on a call it writes the other people, not you. Tell people before
          you transcribe a conversation with them; in many places the law requires it.
        </p>
      </section>

      <section className="block">
        <h2>Microphone</h2>
        <div className="panel">
          <Field label="Input device">
            <select
              value={settings.input_device ?? ''}
              onChange={(e) => void update({ input_device: e.target.value || null })}
              aria-label="Input device"
            >
              <option value="">System default</option>
              {deviceOptions.map((d) => (
                <option key={d} value={d}>
                  {d}
                </option>
              ))}
            </select>
          </Field>
          <MicrophoneCheck device={settings.input_device} />
        </div>
      </section>

      <section className="block">
        <h2>Output</h2>
        <div className="panel">
          <Field
            label="Deliver text by"
            hint={
              settings.output === 'paste'
                ? 'Fastest, and works with any length of text.'
                : settings.output === 'type'
                  ? 'For apps that block pasting. Slower on long text.'
                  : 'Nothing is inserted; paste it yourself.'
            }
          >
            <select
              value={settings.output}
              onChange={(e) => void update({ output: e.target.value as Settings['output'] })}
              aria-label="Deliver text by"
            >
              <option value="paste">Pasting at the cursor</option>
              <option value="type">Typing it out</option>
              <option value="copy">Copying to the clipboard only</option>
            </select>
          </Field>
          {settings.output === 'paste' && (
            <Toggle
              label="Put my clipboard back afterwards"
              hint="Restores whatever text you had copied before dictating."
              checked={settings.restore_clipboard}
              onChange={(v) => void update({ restore_clipboard: v })}
            />
          )}
          <Toggle
            label="Add a space after each dictation"
            hint="So the next sentence doesn't run into the last one."
            checked={settings.trailing_space}
            onChange={(v) => void update({ trailing_space: v })}
          />
        </div>
      </section>

      <section className="block">
        <h2>App</h2>
        <div className="panel">
          <Toggle
            label="Show the listening indicator"
            hint="A small pill at the bottom of the screen while recording and writing."
            checked={settings.show_overlay}
            onChange={(v) => void update({ show_overlay: v })}
          />
          {settings.show_overlay && (
            <Toggle
              label="Show words while you speak"
              hint="In the indicator. They can still change; what is written is worked out at the end, as always. Needs a speech model on this computer that is quick enough, and uses more of the processor."
              checked={settings.show_words}
              onChange={(v) => void update({ show_words: v })}
            />
          )}
          {!isLinux && (
            <Toggle
              label="Open at login"
              hint="Starts quietly in the tray."
              checked={settings.launch_at_login}
              onChange={(v) => void update({ launch_at_login: v })}
            />
          )}
          <Field label="Updates" hint={checkResult ?? 'New versions are checked for automatically.'}>
            <button type="button" className="btn" disabled={checking} onClick={() => void check()}>
              {checking ? 'Checking…' : 'Check for updates'}
            </button>
          </Field>
          <Field
            label="Log file"
            hint="Lists what went wrong, to help find a problem. It never contains what you dictate, and it stays on this computer."
          >
            <button type="button" className="btn" onClick={() => window.stt.showLog()}>
              Show the file
            </button>
          </Field>
        </div>
      </section>
    </div>
  )
}

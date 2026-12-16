import { useEffect, useState } from 'react'
import type { Unwritten } from '../../shared/types'
import type { AppState } from './App'
import { errorText, minutes } from './format'

/**
 * What needs the person's attention, above whichever screen is open: words that did not reach
 * the cursor, and things that will not work until they are changed.
 */
export function Attention(s: AppState): React.JSX.Element | null {
  const [dismissed, setDismissed] = useState<string[]>([])
  const problems = Object.entries(s.problems).filter(([, text]) => !dismissed.includes(text))
  if (!s.unwritten && problems.length === 0) return null
  return (
    <div className="attention">
      {s.unwritten && <UnwrittenWords unwritten={s.unwritten} notify={s.notify} />}
      {problems.map(([about, text]) => (
        <section key={about} className="attention-item" role="alert">
          <p>
            {about.startsWith('shortcut-') && <strong>A shortcut does not work. </strong>}
            {text}
          </p>
          <div className="attention-actions">
            {about.startsWith('shortcut-') && (
              <button type="button" className="btn" onClick={() => s.go('settings')}>
                Change shortcuts
              </button>
            )}
            <button type="button" className="btn btn-quiet" onClick={() => setDismissed((d) => [...d, text])}>
              Hide
            </button>
          </div>
        </section>
      ))}
    </div>
  )
}

function UnwrittenWords(props: { unwritten: Unwritten; notify: (message: string) => void }): React.JSX.Element {
  const { text, seconds } = props.unwritten
  const [busy, setBusy] = useState(false)
  const [copied, setCopied] = useState(false)
  const [confirming, setConfirming] = useState(false)
  useEffect(() => setCopied(false), [text])

  const run = async (action: () => Promise<unknown>): Promise<void> => {
    try {
      await action()
    } catch (err) {
      props.notify(errorText(err))
    }
  }
  const retry = async (): Promise<void> => {
    setBusy(true)
    await run(() => window.stt.call('retry_unwritten'))
    setBusy(false)
  }
  const copy = (): Promise<void> =>
    run(async () => {
      await window.stt.call('copy_text', { text })
      setCopied(true)
    })

  const discard = (): void => {
    setConfirming(false)
    void run(() => window.stt.call('discard_unwritten'))
  }

  return (
    <section className="attention-item" aria-label="Words that were not written">
      <p>
        <strong>Some of your words were not written where the cursor was.</strong>
      </p>
      {text && <p className="attention-text">{text}</p>}
      {seconds > 0 && (
        <p className="quiet">
          {text && 'Another '}
          {minutes(seconds)} of speech could not be turned into text. The recording is kept until you quit Sayso.
        </p>
      )}
      <div className="attention-actions">
        {seconds > 0 && (
          <button type="button" className="btn btn-primary" disabled={busy} onClick={() => void retry()}>
            {busy ? 'Writing…' : 'Try again'}
          </button>
        )}
        {text && (
          <button type="button" className="btn" onClick={() => void copy()}>
            {copied ? 'Copied' : 'Copy'}
          </button>
        )}
        {confirming ? (
          <>
            <button type="button" className="btn btn-danger" disabled={busy} onClick={discard}>
              Throw the recording away
            </button>
            <button type="button" className="btn" onClick={() => setConfirming(false)}>
              Keep
            </button>
          </>
        ) : (
          <button
            type="button"
            className="btn btn-quiet"
            disabled={busy}
            onClick={() => (seconds > 0 ? setConfirming(true) : discard())}
          >
            {copied && seconds === 0 ? 'Done' : 'Throw away'}
          </button>
        )}
      </div>
    </section>
  )
}

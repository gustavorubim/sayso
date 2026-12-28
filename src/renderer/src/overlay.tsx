import '@fontsource-variable/fredoka'
import './styles.css'
import { useEffect, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import type { Status } from '../../shared/types'

const BARS = 13

function Overlay(): React.JSX.Element {
  const [status, setStatus] = useState<Status>({ phase: 'idle' })
  const recording = useRef(false)
  const [words, setWords] = useState('')
  const [levels, setLevels] = useState<number[]>(() => Array(BARS).fill(0))

  useEffect(() => {
    const offStatus = window.stt.on('status', (s) => {
      setStatus(s)
      // Also told while recording, when an earlier dictation has been written.
      if (s.phase === 'recording' && !recording.current) {
        setLevels(Array(BARS).fill(0))
        setWords('')
      }
      recording.current = s.phase === 'recording'
    })
    const offLevel = window.stt.on('level', (level) => {
      // Speech RMS is small; lift it into a visible range.
      const shaped = Math.min(1, Math.pow(level * 9, 0.7))
      setLevels((prev) => [...prev.slice(1), shaped])
    })
    const offWords = window.stt.on('words', setWords)
    return () => {
      offStatus()
      offWords()
      offLevel()
    }
  }, [])

  const speaking = status.phase === 'recording' && words !== ''
  return (
    <div className={`pill pill-${status.phase}${speaking ? ' pill-speaking' : ''}`} role="status">
      {status.phase === 'recording' && (
        <>
          <span className="pill-dot" />
          <span className="pill-bars" aria-hidden="true">
            {levels.map((l, i) => (
              <i key={i} style={{ height: `${Math.max(12, l * 100)}%` }} />
            ))}
          </span>
          {speaking ? (
            // Not read aloud: they keep changing, and would talk over the person speaking.
            <span className="pill-words" aria-hidden="true">
              <span>{words}</span>
            </span>
          ) : (
            <span className="pill-text">{status.message === 'computer audio' ? 'Hearing' : 'Listening'}</span>
          )}
          {status.waiting && <span className="pill-waiting">{status.waiting} to write</span>}
        </>
      )}
      {status.phase === 'transcribing' && (
        <>
          <span className="pill-spinner" aria-hidden="true" />
          <span className="pill-text">
            {status.message ?? (status.waiting && status.waiting > 1 ? `Writing ${status.waiting}` : 'Writing')}
          </span>
        </>
      )}
      {status.phase === 'rewriting' && (
        <>
          <span className="pill-spinner" aria-hidden="true" />
          <span className="pill-text">Polishing</span>
        </>
      )}
      {status.phase === 'done' && <span className="pill-text">{status.message ?? 'Done'}</span>}
      {status.phase === 'error' && <span className="pill-text">{status.message ?? 'Something went wrong'}</span>}
    </div>
  )
}

createRoot(document.getElementById('root')!).render(<Overlay />)

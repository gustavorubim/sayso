import { useCallback, useEffect, useRef, useState } from 'react'
import type { Transcript, TranscriptProgress, TranscriptSummary } from '../../../shared/types'
import type { AppState } from '../App'
import { errorText, money, saveFile, timeAgo } from '../format'
import { clock, fileName, speakers, toSubtitles, toText, toTimedText } from '../transcript'

/** How far it is. Without a known length, only how much was heard. */
function Progress({ progress }: { progress: TranscriptProgress | null }): React.JSX.Element {
  if (!progress) return <p className="quiet">Starting…</p>
  const { seconds, total } = progress
  const pct = total ? Math.min(100, Math.round((seconds / total) * 100)) : null
  return (
    <div className="progress" aria-label="Transcribing">
      {pct !== null && (
        <div className="progress-bar" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct}>
          <i style={{ width: `${pct}%` }} />
        </div>
      )}
      <span>{total ? `${clock(seconds)} of ${clock(total)}` : `${clock(seconds)} heard`}</span>
    </div>
  )
}

interface OpenProps {
  s: AppState
  summary: TranscriptSummary
  progress: TranscriptProgress | null
  onBack: () => void
}

function OpenTranscript({ s, summary, progress, onBack }: OpenProps): React.JSX.Element {
  const { id, running, listening } = summary
  const { notify } = s
  const [transcript, setTranscript] = useState<Transcript | null>(null)
  const [copied, setCopied] = useState(false)
  const [confirmDelete, setConfirmDelete] = useState(false)
  const count = useRef(0)
  count.current = transcript?.lines.length ?? 0

  const load = useCallback(async () => {
    try {
      setTranscript(await window.stt.call('get_transcript', { id }))
    } catch (err) {
      notify(errorText(err))
    }
  }, [id, notify])

  // Again when it is finished: a line may have been missed on the way.
  useEffect(() => void load(), [load, running])
  useEffect(
    () =>
      window.stt.on('transcript-progress', (p) => {
        const { line, index } = p
        if (p.id !== id || !line || index === undefined) return
        if (index > count.current) return void load()
        setTranscript((t) => {
          if (!t) return t
          // It may already be there, if the transcript was loaded a moment ago.
          const there = t.lines[index]
          if (there?.at === line.at && there.who === line.who) return t
          // Not always at the end: in a call, the two sides are not written down in turn.
          return { ...t, lines: [...t.lines.slice(0, index), line, ...t.lines.slice(index)] }
        })
      }),
    [id, load]
  )

  const lines = transcript?.lines ?? []
  const copy = async (): Promise<void> => {
    try {
      await window.stt.call('copy_text', { text: toText(lines) })
      setCopied(true)
      window.setTimeout(() => setCopied(false), 1500)
    } catch (err) {
      notify(errorText(err))
    }
  }
  const remove = async (): Promise<void> => {
    try {
      await window.stt.call('delete_transcript', { id })
      onBack()
    } catch (err) {
      notify(errorText(err))
    }
  }

  return (
    <div className="page">
      <header className="page-head">
        <button type="button" className="link" onClick={onBack}>
          All transcripts
        </button>
        <h1>{summary.title}</h1>
        {!running && summary.note && <p>{summary.note}</p>}
      </header>

      <section className="block panel transcript-panel">
        {running ? (
          <div className="transcript-running">
            {listening ? (
              <p>
                <strong>Listening to the call.</strong> <span className="quiet">{clock(progress?.seconds ?? 0)}</span>
              </p>
            ) : (
              <Progress progress={progress} />
            )}
            <button
              type="button"
              className={listening ? 'btn btn-primary' : 'btn'}
              onClick={() => void window.stt.call('stop_transcript')}
            >
              {listening ? 'End' : 'Stop'}
            </button>
          </div>
        ) : (
          <div className="attention-actions">
            <button type="button" className="btn btn-primary" disabled={!lines.length} onClick={() => void copy()}>
              {copied ? 'Copied' : 'Copy the text'}
            </button>
            <button
              type="button"
              className="btn"
              disabled={!lines.length}
              onClick={() => saveFile(fileName(summary, 'txt'), toTimedText(lines), 'text/plain')}
            >
              Save with times
            </button>
            <button
              type="button"
              className="btn"
              disabled={!lines.length}
              onClick={() => saveFile(fileName(summary, 'srt'), toSubtitles(lines), 'application/x-subrip')}
            >
              Save as subtitles
            </button>
            {confirmDelete ? (
              <>
                <button type="button" className="btn btn-danger" onClick={() => void remove()}>
                  Delete this transcript
                </button>
                <button type="button" className="btn" onClick={() => setConfirmDelete(false)}>
                  Keep
                </button>
              </>
            ) : (
              <button type="button" className="btn btn-quiet" onClick={() => setConfirmDelete(true)}>
                Delete
              </button>
            )}
          </div>
        )}
      </section>

      <section className="block">
        <ol className="transcript" aria-label="What was said">
          {lines.map((line, i) => (
            <li key={i}>
              <time>{clock(line.at)}</time>
              <p>
                {line.who && <span className={`who who-${line.who}`}>{speakers[line.who]}</span>}
                {line.text}
              </p>
            </li>
          ))}
        </ol>
      </section>
    </div>
  )
}

export function TranscriptsPage(s: AppState): React.JSX.Element {
  const { notify } = s
  const [list, setList] = useState<TranscriptSummary[] | null>(null)
  const [openId, setOpenId] = useState<number | null>(null)
  const [progress, setProgress] = useState<TranscriptProgress | null>(null)
  const [choosing, setChoosing] = useState(false)

  const refresh = useCallback(async () => {
    try {
      setList(await window.stt.call('list_transcripts'))
    } catch (err) {
      notify(errorText(err))
    }
  }, [notify])
  useEffect(() => {
    void refresh()
    const offs = [
      window.stt.on('transcripts-changed', () => void refresh()),
      window.stt.on('transcript-progress', setProgress)
    ]
    return () => offs.forEach((off) => off())
  }, [refresh])

  const start = async (ask: () => Promise<number | null>): Promise<void> => {
    setChoosing(true)
    try {
      const id = await ask()
      if (id === null) return
      setProgress(null)
      await refresh()
      setOpenId(id)
    } catch (err) {
      notify(errorText(err))
    } finally {
      setChoosing(false)
    }
  }

  const open = list?.find((t) => t.id === openId)
  const progressOf = (t: TranscriptSummary): TranscriptProgress | null => (progress?.id === t.id ? progress : null)
  if (open) {
    return (
      <OpenTranscript key={open.id} s={s} summary={open} progress={progressOf(open)} onBack={() => setOpenId(null)} />
    )
  }

  const model = s.models.find((m) => m.id === s.settings.model_id)
  const busy = list?.some((t) => t.running) ?? false
  return (
    <div className="page">
      <header className="page-head">
        <h1>Transcripts</h1>
        <p>
          Have a recording written down, or a call while it happens: you, and the others. You can keep dictating
          meanwhile. Transcripts stay on this computer until you delete them.
        </p>
      </header>

      <section className="block panel transcript-panel">
        <div className="attention-actions">
          <button
            type="button"
            className="btn btn-primary"
            disabled={choosing || busy || !model?.installed}
            onClick={() => void start(window.stt.transcribeFile)}
          >
            Choose an audio or video file…
          </button>
          <button
            type="button"
            className="btn"
            disabled={choosing || busy || !model?.installed}
            onClick={() => void start(window.stt.transcribeCall)}
          >
            Write down a call…
          </button>
        </div>
        <p className="quiet">
          {!model?.installed
            ? 'Download a speech model first, under Speech models.'
            : model.cloud
              ? `Everything that is said is sent to OpenRouter and on to ${model.maker}, and billed to your account${
                  model.dollars_per_hour === null ? '' : `: about ${money(model.dollars_per_hour)} for an hour`
                }. Pick a model on this computer to keep it private.`
              : `${model.name} does this on your computer. Nothing is sent anywhere.`}
        </p>
      </section>

      <section className="block">
        {list?.length === 0 && <p className="quiet">Nothing here yet.</p>}
        <ul className="history">
          {list?.map((t) => (
            <li key={t.id}>
              <button type="button" className="link transcript-title" onClick={() => setOpenId(t.id)}>
                {t.title}
              </button>
              {t.running && !t.listening && <Progress progress={progressOf(t)} />}
              <div className="history-meta">
                <time>{timeAgo(t.id)}</time>
                {!t.running && <span>{clock(t.seconds)}</span>}
                <span>{t.words === 1 ? '1 word' : `${t.words} words`}</span>
                <span>{s.models.find((m) => m.id === t.model)?.name ?? t.model}</span>
                {t.cost > 0 && <span title="What the cloud charged for it">{money(t.cost)}</span>}
                {t.listening && <span className="tag">Listening</span>}
                {!t.running && !t.complete && <span className="tag">Not finished</span>}
              </div>
            </li>
          ))}
        </ul>
      </section>
    </div>
  )
}

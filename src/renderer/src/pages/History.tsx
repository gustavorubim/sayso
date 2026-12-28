import { useState } from 'react'
import type { AppState } from '../App'
import { Toggle } from '../components'
import { merge } from '../dictionary'
import { errorText, money, timeAgo } from '../format'

/** Teaches the dictionary a word that came out wrong. */
function FixWord({ s, heard, onDone }: { s: AppState; heard: string; onDone: () => void }): React.JSX.Element {
  const [from, setFrom] = useState(heard)
  const [to, setTo] = useState('')
  const [saved, setSaved] = useState(false)

  const save = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault()
    const { list } = merge(s.settings.replacements, [{ from: from.trim(), to: to.trim() }])
    if (await s.update({ replacements: list })) setSaved(true)
  }

  if (saved) {
    return (
      <p className="quiet" role="status">
        From now on “{from.trim()}” is written as “{to.trim()}”.{' '}
        <button type="button" className="link" onClick={() => s.go('dictionary')}>
          Open the dictionary
        </button>
      </p>
    )
  }
  return (
    <form className="replace-form fix-form" onSubmit={(e) => void save(e)}>
      <label>
        What Sayso wrote
        <input value={from} onChange={(e) => setFrom(e.target.value)} autoFocus={!heard} />
      </label>
      <label>
        What it should be
        <input value={to} onChange={(e) => setTo(e.target.value)} autoFocus={Boolean(heard)} />
      </label>
      <span>
        <button type="submit" className="btn btn-primary" disabled={!from.trim() || !to.trim()}>
          Add to dictionary
        </button>
        <button type="button" className="btn btn-quiet" onClick={onDone}>
          Cancel
        </button>
      </span>
    </form>
  )
}

/** The words marked inside `item`, if they are few enough to be a word or a name. */
function markedWords(item: Element | null): string {
  const selection = window.getSelection()
  const text = selection?.toString().trim() ?? ''
  const inside = item && selection?.anchorNode && item.contains(selection.anchorNode)
  if (!inside || text.length > 60 || text.includes('\n')) return ''
  return text.replace(/^[\s.,;:!?“”"()]+|[\s.,;:!?“”"()]+$/g, '')
}

export function HistoryPage(s: AppState): React.JSX.Element {
  const [query, setQuery] = useState('')
  const [copied, setCopied] = useState<number | null>(null)
  const [confirmClear, setConfirmClear] = useState(false)
  const [fixing, setFixing] = useState<{ id: number; heard: string } | null>(null)

  const q = query.trim().toLowerCase()
  const items = q ? s.history.filter((h) => h.text.toLowerCase().includes(q)) : s.history

  const copy = async (id: number, text: string): Promise<void> => {
    try {
      await window.stt.call('copy_text', { text })
      setCopied(id)
      window.setTimeout(() => setCopied((c) => (c === id ? null : c)), 1500)
    } catch (err) {
      s.notify(errorText(err))
    }
  }

  return (
    <div className="page">
      <header className="page-head">
        <h1>History</h1>
        <p>Your last 300 dictations, stored only on this computer.</p>
      </header>

      <section className="block panel">
        <Toggle
          label="Keep history"
          hint="Turn off to stop saving dictations. Existing entries stay until you delete them."
          checked={s.settings.save_history}
          onChange={(v) => void s.update({ save_history: v })}
        />
      </section>

      <section className="block">
        {s.history.length > 0 && (
          <div className="toolbar">
            <input
              type="search"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search history"
              aria-label="Search history"
            />
            {confirmClear ? (
              <>
                <button
                  type="button"
                  className="btn btn-danger"
                  onClick={() => {
                    setConfirmClear(false)
                    void window.stt.call('clear_history')
                  }}
                >
                  Delete all {s.history.length}
                </button>
                <button type="button" className="btn" onClick={() => setConfirmClear(false)}>
                  Keep
                </button>
              </>
            ) : (
              <button type="button" className="btn btn-quiet" onClick={() => setConfirmClear(true)}>
                Delete all
              </button>
            )}
          </div>
        )}

        {s.history.length === 0 && <p className="quiet">Nothing here yet. Dictate something and it will appear.</p>}
        {s.history.length > 0 && items.length === 0 && <p className="quiet">No dictation contains “{query}”.</p>}

        <ul className="history">
          {items.map((h) => (
            <li key={h.id}>
              <p>{h.text}</p>
              <div className="history-meta">
                <time>{timeAgo(h.id)}</time>
                <span>{(h.duration_ms / 1000).toFixed(1)} s</span>
                <span>{s.models.find((m) => m.id === h.model)?.name ?? h.model}</span>
                {h.cost !== undefined && <span title="What the cloud charged for it">{money(h.cost)}</span>}
                {h.rewritten && <span className="tag">Rewritten</span>}
                <span className="history-actions">
                  <button type="button" className="btn btn-quiet" onClick={() => void copy(h.id, h.text)}>
                    {copied === h.id ? 'Copied' : 'Copy'}
                  </button>
                  <button
                    type="button"
                    className="btn btn-quiet"
                    title="Mark the wrong word first, and it is filled in for you"
                    // Otherwise the click would clear what is marked.
                    onMouseDown={(e) => e.preventDefault()}
                    onClick={(e) => setFixing({ id: h.id, heard: markedWords(e.currentTarget.closest('li')) })}
                  >
                    Fix a word
                  </button>
                  <button
                    type="button"
                    className="btn btn-quiet"
                    onClick={() => void window.stt.call('delete_history_item', { id: h.id })}
                  >
                    Delete
                  </button>
                </span>
              </div>
              {fixing?.id === h.id && (
                <FixWord key={fixing.heard} s={s} heard={fixing.heard} onDone={() => setFixing(null)} />
              )}
            </li>
          ))}
        </ul>
      </section>
    </div>
  )
}

import { useRef, useState } from 'react'
import type { AppState } from '../App'
import { Toggle } from '../components'
import { fromCsv, merge, toCsv } from '../dictionary'
import { errorText } from '../format'

export function DictionaryPage(s: AppState): React.JSX.Element {
  const [from, setFrom] = useState('')
  const [to, setTo] = useState('')
  const [note, setNote] = useState<string | null>(null)
  const file = useRef<HTMLInputElement>(null)
  const list = s.settings.replacements

  const add = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault()
    const spoken = from.trim()
    if (!spoken) return
    if (await s.update({ replacements: merge(list, [{ from: spoken, to }]).list })) {
      setFrom('')
      setTo('')
    }
  }

  const save = (): void => {
    const url = URL.createObjectURL(new Blob([toCsv(list)], { type: 'text/csv' }))
    const link = document.createElement('a')
    link.href = url
    link.download = 'Sayso dictionary.csv'
    link.click()
    window.setTimeout(() => URL.revokeObjectURL(url), 60_000)
  }

  const load = async (chosen: File | undefined): Promise<void> => {
    if (!chosen) return
    setNote(null)
    try {
      if (chosen.size > 5_000_000) throw new Error('This file is too large to be a dictionary.')
      const { list: merged, news, changed, refused } = merge(list, fromCsv(await chosen.text()))
      if (news + changed > 0 && !(await s.update({ replacements: merged }))) return
      setNote(
        `Added ${news}, changed ${changed}.` +
          (refused > 0 ? ` Left out ${refused}: too long, or more than the dictionary can hold.` : '')
      )
    } catch (err) {
      s.notify(errorText(err))
    }
  }

  return (
    <div className="page">
      <header className="page-head">
        <h1>Dictionary</h1>
        <p>
          Fix words the model keeps getting wrong, such as names and product terms, or set up spoken shortcuts that
          expand into longer text.
        </p>
      </header>

      <section className="block">
        <h2>Replacements</h2>
        <form className="replace-form" onSubmit={(e) => void add(e)}>
          <label>
            When I say
            <input value={from} onChange={(e) => setFrom(e.target.value)} placeholder="my address" />
          </label>
          <label>
            Write
            <input value={to} onChange={(e) => setTo(e.target.value)} placeholder="221B Baker Street, London" />
          </label>
          <button type="submit" className="btn btn-primary" disabled={!from.trim()}>
            Add replacement
          </button>
        </form>

        {list.length === 0 ? (
          <p className="quiet">No replacements yet. Matching ignores capitalization and only replaces whole words.</p>
        ) : (
          <table className="table">
            <thead>
              <tr>
                <th scope="col">When I say</th>
                <th scope="col">Write</th>
                <th scope="col">
                  <span className="sr-only">Actions</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {list.map((r) => (
                <tr key={r.from}>
                  <td>{r.from}</td>
                  <td>{r.to || <span className="quiet">(nothing: the words are removed)</span>}</td>
                  <td className="cell-action">
                    <button
                      type="button"
                      className="btn btn-quiet"
                      onClick={() => void s.update({ replacements: list.filter((x) => x !== r) })}
                    >
                      Remove
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        <div className="file-actions">
          <button type="button" className="btn" onClick={() => file.current?.click()}>
            Add from a file
          </button>
          <input
            ref={file}
            type="file"
            accept=".csv,.tsv,.txt"
            hidden
            aria-label="Dictionary file"
            onChange={(e) => {
              void load(e.target.files?.[0])
              e.target.value = '' // so the same file can be chosen again
            }}
          />
          {list.length > 0 && (
            <button type="button" className="btn" onClick={save}>
              Save to a file
            </button>
          )}
          <span className="quiet" role="status">
            {note}
          </span>
        </div>
        <p className="quiet fine-print">
          The file is a table with two columns, what you say and what to write. Any spreadsheet can open it.
        </p>
      </section>

      <section className="block panel">
        <Toggle
          label="Spoken line breaks"
          hint="Say “new line” or “new paragraph” with a short pause around it to insert a break. In the middle of a sentence, as in “a new line of products”, the words are written."
          checked={s.settings.voice_commands}
          onChange={(v) => void s.update({ voice_commands: v })}
        />
        <Toggle
          label="Remove filler sounds"
          hint="Drops “um”, “uh” and “erm” from the text. “Um” stays where it is a word, as in Portuguese and German."
          checked={s.settings.remove_fillers}
          onChange={(v) => void s.update({ remove_fillers: v })}
        />
      </section>
    </div>
  )
}

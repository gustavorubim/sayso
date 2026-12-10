import { useEffect, useState } from 'react'
import type { ModelInfo } from '../../../shared/types'
import type { AppState } from '../App'
import { Field } from '../components'
import { bytes, errorText, languageName, money } from '../format'
import { SpendingSummary } from '../spending'

export function ModelsPage(s: AppState): React.JSX.Element {
  // A model picked in the dropdown before it is downloaded: it becomes active once it arrives.
  const [pending, setPending] = useState<string | null>(null)
  const active = s.models.find((m) => m.id === s.settings.model_id)
  const { update } = s

  useEffect(() => {
    if (!pending) return
    const model = s.models.find((m) => m.id === pending)
    if (model?.installed) {
      setPending(null)
      void update({ model_id: model.id })
    } else if (model && !model.downloading && !s.progress[pending]) {
      setPending(null) // cancelled or failed
    }
  }, [pending, s.models, s.progress, update])

  const download = async (id: string): Promise<void> => {
    try {
      await window.stt.call('download_model', { id })
      await s.refreshModels()
    } catch (err) {
      s.notify(errorText(err))
    }
  }

  const local = s.models.filter((m) => !m.cloud)
  const cloud = s.models.filter((m) => m.cloud)
  const hasKey = cloud.some((m) => m.installed)

  const choose = async (id: string): Promise<void> => {
    const model = s.models.find((m) => m.id === id)
    if (!model) return
    if (model.cloud && !model.installed) {
      s.notify('Add your OpenRouter API key under Rewrite to use cloud models.')
      return
    }
    if (model.installed) {
      setPending(null)
      await update({ model_id: id })
    } else {
      // Start the download before marking it pending, so the effect above sees it as downloading.
      if (!model.downloading) await download(id)
      setPending(id)
    }
  }

  const remove = async (model: ModelInfo): Promise<void> => {
    try {
      await window.stt.call('delete_model', { id: model.id })
      await s.refreshModels()
    } catch (err) {
      s.notify(errorText(err))
    }
  }

  const cancel = async (id: string): Promise<void> => {
    await window.stt.call('cancel_download', { id })
  }

  const selected = pending ?? s.settings.model_id ?? ''
  const languages = active ? [...(active.auto_language ? ['auto'] : []), ...active.language_choices] : []

  return (
    <div className="page">
      <header className="page-head">
        <h1>Speech models</h1>
        <p>
          Models on this computer are downloaded from Hugging Face once and work offline. Cloud models are more accurate
          and run through OpenRouter, with the key you added under Rewrite. You can switch at any time.
        </p>
      </header>

      <section className="block panel">
        <Field label="Model in use" hint="Choosing a model you don't have yet downloads it first.">
          <select value={selected} onChange={(e) => void choose(e.target.value)} aria-label="Model in use">
            {!selected && <option value="">Choose a model…</option>}
            <optgroup label="On this computer">
              {local.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.name}
                  {m.installed ? '' : ` — download ${bytes(m.size_bytes)}`}
                </option>
              ))}
            </optgroup>
            {cloud.length > 0 && (
              <optgroup label="In the cloud, through OpenRouter">
                {cloud.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.name} ({m.maker}){m.installed ? '' : ' — needs an OpenRouter key'}
                  </option>
                ))}
              </optgroup>
            )}
          </select>
        </Field>
        {active?.cloud && (
          <p className="quiet">
            Your recordings are sent to OpenRouter and on to {active.maker} to be written down, and each one is billed
            to your OpenRouter account. If the cloud cannot be reached, a model on this computer takes over, if you have
            downloaded one.
          </p>
        )}
        {active && languages.length > 1 && (
          <Field
            label="Spoken language"
            hint="Picking your language is a little faster and more accurate than detecting it."
          >
            <select
              value={languages.includes(s.settings.language) ? s.settings.language : languages[0]}
              onChange={(e) => void update({ language: e.target.value })}
              aria-label="Spoken language"
            >
              {languages.map((code) => (
                <option key={code} value={code}>
                  {languageName(code)}
                </option>
              ))}
            </select>
          </Field>
        )}
        {active && languages.length <= 1 && (
          <Field label="Spoken language">
            <span className="quiet">{active.languages}</span>
          </Field>
        )}
        {pending && <p className="quiet">This model becomes active as soon as its download finishes.</p>}
      </section>

      <section className="block">
        <h2>On this computer</h2>
        <ul className="models">
          {local.map((m) => {
            const p = s.progress[m.id]
            const busy = m.downloading || Boolean(p)
            const pct = p && p.total > 0 ? Math.min(100, (p.downloaded / p.total) * 100) : 0
            const isActive = m.id === s.settings.model_id && m.installed
            return (
              <li key={m.id} className={isActive ? 'model is-active' : 'model'}>
                <div className="model-main">
                  <h3>
                    {m.name}
                    {isActive && <span className="tag tag-on">In use</span>}
                    {m.recommended && !isActive && <span className="tag">Good first choice</span>}
                  </h3>
                  <p>{m.description}</p>
                  <p className="model-meta">
                    <span>{m.languages}</span>
                    <span>{bytes(m.size_bytes)}</span>
                    <button
                      type="button"
                      className="link"
                      onClick={() => window.stt.openExternal(`https://huggingface.co/${m.source}`)}
                    >
                      {m.source} on Hugging Face
                    </button>
                  </p>
                  {busy && (
                    <div className="progress" aria-label={`Downloading ${m.name}`}>
                      <div
                        className="progress-bar"
                        role="progressbar"
                        aria-valuemin={0}
                        aria-valuemax={100}
                        aria-valuenow={Math.round(pct)}
                      >
                        <i style={{ width: `${pct}%` }} />
                      </div>
                      <span>{p ? `${bytes(p.downloaded)} of ${bytes(p.total)}` : 'Starting…'}</span>
                    </div>
                  )}
                </div>
                <div className="model-actions">
                  {busy ? (
                    <button type="button" className="btn" onClick={() => void cancel(m.id)}>
                      Cancel
                    </button>
                  ) : m.installed ? (
                    <>
                      {!isActive && (
                        <button type="button" className="btn btn-primary" onClick={() => void choose(m.id)}>
                          Use
                        </button>
                      )}
                      <button type="button" className="btn btn-quiet" onClick={() => void remove(m)}>
                        Delete
                      </button>
                    </>
                  ) : (
                    <button type="button" className="btn" onClick={() => void download(m.id)}>
                      Download
                    </button>
                  )}
                </div>
              </li>
            )
          })}
        </ul>
      </section>
      <section className="block">
        <h2>In the cloud</h2>
        <p className="quiet">
          The most accurate models on OpenRouter, best first, by their word error rate on the Artificial Analysis
          speech-to-text leaderboard. Prices are per hour of speech; what each recording actually cost is counted below.
        </p>
        <ul className="models">
          {cloud.map((m) => {
            const isActive = m.id === s.settings.model_id && m.installed
            return (
              <li key={m.id} className={isActive ? 'model is-active' : 'model'}>
                <div className="model-main">
                  <h3>
                    {m.name}
                    {isActive && <span className="tag tag-on">In use</span>}
                    {m.recommended && !isActive && <span className="tag">Most accurate</span>}
                  </h3>
                  <p>{m.description}</p>
                  <p className="model-meta">
                    <span>{m.maker}</span>
                    {m.error_rate !== null && <span>{m.error_rate.toFixed(2)}% of words wrong</span>}
                    {m.dollars_per_hour !== null && <span>About {money(m.dollars_per_hour)} an hour</span>}
                    <button
                      type="button"
                      className="link"
                      onClick={() => window.stt.openExternal(`https://openrouter.ai/${m.source}`)}
                    >
                      {m.source} on OpenRouter
                    </button>
                  </p>
                </div>
                <div className="model-actions">
                  {!m.installed ? (
                    <button type="button" className="btn" onClick={() => s.go('rewrite')}>
                      Add key
                    </button>
                  ) : (
                    !isActive && (
                      <button
                        type="button"
                        className="btn btn-primary"
                        aria-label={`Use ${m.name}`}
                        onClick={() => void choose(m.id)}
                      >
                        Use
                      </button>
                    )
                  )}
                </div>
              </li>
            )
          })}
        </ul>
      </section>

      <section className="block">
        <h2>What the cloud has cost</h2>
        <SpendingSummary hasKey={hasKey} />
      </section>
    </div>
  )
}

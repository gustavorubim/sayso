import { useCallback, useEffect, useState } from 'react'
import type { AccountUsage, Spending } from '../../shared/types'
import { errorText, minutes, money, spentSince } from './format'

/** What the cloud has cost: this session, today, this week and this month, plus the account. */
export function SpendingSummary({ hasKey }: { hasKey: boolean }): React.JSX.Element {
  const [spending, setSpending] = useState<Spending | null>(null)
  const [account, setAccount] = useState<AccountUsage | null>(null)
  const [accountError, setAccountError] = useState<string | null>(null)
  const [checking, setChecking] = useState(false)

  const load = useCallback(() => {
    window.stt
      .call('get_spending')
      .then(setSpending)
      .catch(() => setSpending(null))
  }, [])

  useEffect(() => {
    load()
    return window.stt.on('spending-changed', load)
  }, [load])

  const checkAccount = async (): Promise<void> => {
    setChecking(true)
    setAccountError(null)
    try {
      setAccount(await window.stt.call('get_account_usage'))
    } catch (err) {
      setAccount(null)
      setAccountError(errorText(err))
    } finally {
      setChecking(false)
    }
  }

  if (!spending) return <p className="quiet">Loading what the cloud has cost…</p>
  const { today, week, month } = spentSince(spending.hours)
  const session = {
    cost: spending.session.transcribe + spending.session.rewrite,
    seconds: spending.session.seconds
  }
  const rewriting = spending.hours.reduce((sum, h) => sum + h.rewrite, 0)

  return (
    <div className="spending">
      <dl className="spend" aria-label="Cloud spending">
        {(
          [
            ['Since Sayso started', session],
            ['Today', today],
            ['This week', week],
            ['This month', month]
          ] as const
        ).map(([label, spent]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>
              <strong>{money(spent.cost)}</strong>
              <span>{minutes(spent.seconds)} of speech</span>
            </dd>
          </div>
        ))}
      </dl>
      <p className="quiet fine-print">
        As OpenRouter reported each request, for cloud speech models
        {rewriting > 0 ? ' and rewriting' : ''}. Weeks start on Monday.
      </p>
      {hasKey && (
        <div className="row account-usage">
          <span className="row-text">
            <span className="row-label">Your OpenRouter account</span>
            <span className="row-hint">
              {account
                ? `Today ${money(account.daily)}, this week ${money(account.weekly)}, this month ${money(account.monthly)}` +
                  (account.limit_remaining === null ? '' : `, ${money(account.limit_remaining)} left of your limit`) +
                  '. Every app using this key counts, by UTC days.'
                : (accountError ?? 'What the key has spent in every app that uses it.')}
            </span>
          </span>
          <span className="row-control">
            <button type="button" className="btn" disabled={checking} onClick={() => void checkAccount()}>
              {checking ? 'Checking…' : account ? 'Check again' : 'Check'}
            </button>
          </span>
        </div>
      )}
    </div>
  )
}

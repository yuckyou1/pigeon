import { useState, type ReactNode } from 'react'
import { call, message } from '../data'
import { useQuery } from '../studio/hooks'
import type { Choice, Options, Preferences } from './model'

export const useOperationsPreferences = () => useQuery(() => call<Preferences>('ops_preferences'), [])
export const useOperationsOptions = () => useQuery(() => call<Options>('ops_filter_options'), [])

export function useAction() {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  async function run(action: () => Promise<void>) {
    setBusy(true)
    setError('')
    try { await action() }
    catch (failure) { if (failure !== 'cancelled') setError(message(failure)) }
    finally { setBusy(false) }
  }
  return { busy, error, run, setError }
}

export function ChoiceField({ label, choices, value, onChange, empty, disabled = false }: {
  label: string; choices: Choice[]; value: number | null; onChange: (id: number | null) => void
  empty: string; disabled?: boolean
}) {
  return <label>{label}<select value={value ?? ''} disabled={disabled} onChange={(e) => onChange(Number(e.target.value) || null)}>
    <option value="">{empty}</option>
    {choices.map((item) => <option key={item.id} value={item.id}>{item.name}</option>)}
  </select></label>
}

export function OpsPanel({ title, children, action }: { title: string; children: ReactNode; action?: ReactNode }) {
  return <section className="panel ops-panel" aria-label={title}>
    <div className="panel-heading ops-heading"><h2>{title}</h2>{action}</div>
    <div className="ops-content">{children}</div>
  </section>
}

export function PageNav({ offset, size, total, onChange }: {
  offset: number; size: number; total: number; onChange: (offset: number) => void
}) {
  return <div className="ops-footer">
    <span>{total ? (offset + 1) + '–' + Math.min(offset + size, total) + ' of ' + total.toLocaleString() : '0 results'}</span>
    <button className="data-button" type="button" disabled={offset === 0} onClick={() => onChange(Math.max(0, offset - size))}>Previous</button>
    <button className="data-button" type="button" disabled={offset + size >= total} onClick={() => onChange(offset + size)}>Next</button>
  </div>
}

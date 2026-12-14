import { useCallback, useState } from 'react'
import { Search } from 'lucide-react'
import { call, message } from '../data'
import { dateTime } from '../studio/model'
import { readable, useLive, type ActivityEvent } from './model'

export function Activity() {
  const [search, setSearch] = useState('')
  const [category, setCategory] = useState('')
  const [cursors, setCursors] = useState<(number | null)[]>([null])
  const [exporting, setExporting] = useState(false)
  const [notice, setNotice] = useState('')
  const [error, setError] = useState('')
  const before = cursors.at(-1) ?? null
  const read = useCallback(() => call<ActivityEvent[]>('operational_events',
    { before, category: category || null, search }), [before, category, search])
  const events = useLive([before, category, search].join(':'), read, 2000)
  const rows = events.value ?? []
  async function exportDiagnostics() {
    setExporting(true); setError(''); setNotice('')
    try {
      await call('operational_export')
      setNotice('Sanitized diagnostics saved.')
    } catch (failure) { if (failure !== 'cancelled') setError(message(failure)) }
    finally { setExporting(false) }
  }
  return <div className="studio-workspace">
    <div className="data-toolbar">
      <label className="data-search data-grow"><Search size={15} aria-hidden="true" />
        <input aria-label="Search operational activity" value={search} onChange={(e) => { setSearch(e.target.value); setCursors([null]) }}
          placeholder="Search by event, severity, or job ID" /></label>
      <select aria-label="Activity category" value={category} onChange={(e) => { setCategory(e.target.value); setCursors([null]) }}>
        <option value="">All categories</option>
        {['campaign', 'job', 'account', 'dispatch', 'recovery'].map((item) => <option value={item} key={item}>{readable(item)}</option>)}
      </select>
      <button type="button" className="data-button" disabled={exporting} onClick={() => void exportDiagnostics()}>Export sanitized diagnostics</button>
    </div>
    {(error || events.error) && <p className="studio-error" role="alert">{error || events.error}</p>}
    {notice && <p role="status">{notice}</p>}
    <div className="studio-table-scroll panel">
      <table className="data-table"><thead><tr><th>Time</th><th>Severity</th><th>Category</th><th>Event</th><th>Reference</th></tr></thead><tbody>
        {rows.slice(0, 50).map((item) => <tr key={item.id}><td>{dateTime(item.occurredAtMs)}</td>
          <td className={item.severity === 'error' ? 'studio-error' : item.severity === 'warning' ? 'studio-warning' : ''}>{readable(item.severity)}</td>
          <td>{readable(item.category)}</td><td>{readable(item.code)} {item.smtpCode ?? ''}</td>
          <td>{item.jobId ? 'Job ' + item.jobId : item.executionId ? 'Execution ' + item.executionId :
            item.campaignId ? 'Campaign ' + item.campaignId : item.accountId ? 'Account ' + item.accountId : '—'}</td></tr>)}
        {events.value?.length === 0 && <tr><td colSpan={5}>No matching events.</td></tr>}
      </tbody></table>
    </div>
    {(before || rows.length > 50) && <div className="studio-inline">
      <button className="data-button" disabled={!before} type="button" onClick={() => setCursors(cursors.slice(0, -1))}>Newer events</button>
      <button className="data-button" disabled={rows.length <= 50} type="button"
        onClick={() => { const last = rows[49]; if (last) setCursors([...cursors, last.id]) }}>Older events</button>
    </div>}
  </div>
}

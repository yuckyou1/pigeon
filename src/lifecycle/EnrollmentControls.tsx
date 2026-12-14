import { useState } from 'react'
import { call, message } from '../data'
import { readable } from '../delivery/model'
import { dateTime } from '../studio/model'
import { useQuery } from '../studio/hooks'
import { enrollmentActive, type Enrollment, type SequenceEvent } from './model'

type Action = 'pause' | 'resume' | 'skip' | 'reschedule' | 'stop'
const labels: Record<Action, string> = {
  pause: 'Pause enrollment', resume: 'Resume enrollment', stop: 'Stop enrollment',
  skip: 'Skip step', reschedule: 'Reschedule step',
}

export function EnrollmentControls({ entry, updated, showTimeline = false }: {
  entry: Enrollment; updated: () => void; showTimeline?: boolean
}) {
  const [decision, setDecision] = useState<Action>()
  const [when, setWhen] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const [pages, setPages] = useState<(number | null)[]>([null])
  const before = pages.at(-1)
  const timeline = useQuery(() => showTimeline ? call<SequenceEvent[]>('sequence_timeline', { enrollmentId: entry.id, before })
    : Promise.resolve([]), [entry.id, entry.revision, before, showTimeline])
  const active = enrollmentActive(entry)
  const paused = ['paused', 'review_required'].includes(entry.state)
  async function run(action: Action) {
    setBusy(true); setError('')
    try {
      const atMs = action === 'reschedule' ? Date.parse(when) : null
      if (atMs !== null && !Number.isFinite(atMs)) { setError('Choose a valid local date and time.'); return }
      await call('sequence_change', { input: { id: entry.id, expected: entry.revision, action, atMs, confirmed: true } })
      setDecision(undefined); updated(); timeline.refresh()
    } catch (failure) { setError(message(failure)) } finally { setBusy(false) }
  }
  return <div className="lifecycle-stack">
    <div><strong>{readable(entry.state)}</strong><p className="data-muted">{readable(entry.reason)}</p>
      {entry.dueMs !== null && <p className="data-muted">Next step {dateTime(entry.dueMs)}</p>}</div>
    {active && <div className="studio-actions">
      {(!paused || entry.reason !== 'previous_submission_uncertain') && <button type="button" className="data-button" disabled={busy}
        onClick={() => setDecision(paused ? 'resume' : 'pause')}>{labels[paused ? 'resume' : 'pause']}</button>}
      {entry.ordinal > 0 && entry.state !== 'review_required' && <>
        <button className="data-button" type="button" disabled={busy} onClick={() => setDecision('skip')}>Skip step</button>
        <button className="data-button" type="button" disabled={busy} onClick={() => setDecision('reschedule')}>Reschedule step</button>
      </>}
      <button className="data-button" type="button" disabled={busy} onClick={() => setDecision('stop')}>Stop enrollment</button>
    </div>}
    {decision && <div className="lifecycle-confirm studio-fields">
      {decision === 'stop' && <p>Stop pending follow-ups for {entry.email}.</p>}
      {decision === 'reschedule' && <label>New local date and time<input type="datetime-local" value={when} onChange={(event) => setWhen(event.target.value)} /></label>}
      <div className="studio-actions"><button type="button" className="data-button" disabled={busy} onClick={() => setDecision(undefined)}>Back</button>
        <button type="button" className={decision === 'stop' ? 'data-button data-danger' : 'data-button data-primary'} disabled={busy}
          onClick={() => void run(decision)}>Confirm {labels[decision].toLowerCase()}</button></div>
    </div>}
    {(error || timeline.error) && <p className="studio-error" role="alert">{error || timeline.error}</p>}
    {showTimeline && <section aria-label="Enrollment timeline">
      <ol className="lifecycle-timeline">{timeline.value?.slice(0, 50).map((event) => <li key={event.id}>
        <strong>{readable(event.code)}</strong><time>{dateTime(event.occurredMs)}</time>
      </li>)}</ol>
      {(pages.length > 1 || (timeline.value?.length ?? 0) > 50) && <div className="studio-actions">
        <button className="data-button" type="button" disabled={pages.length === 1} onClick={() => setPages(pages.slice(0, -1))}>Newer events</button>
        <button className="data-button" type="button" disabled={(timeline.value?.length ?? 0) <= 50}
          onClick={() => setPages([...pages, timeline.value?.[49]?.id ?? null])}>Older events</button>
      </div>}
    </section>}
  </div>
}

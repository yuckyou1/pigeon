import { useCallback, useEffect, useRef, useState } from 'react'
import { ListChecks, Search } from 'lucide-react'
import { call, message } from '../data'
import { dateTime } from '../studio/model'
import { readable, useLive, type Attempt, type Execution, type Job, type Launch, type Metrics } from './model'
import { useQuery } from '../studio/hooks'
import type { LifecycleMetrics, Sequence, SequenceApproval } from '../lifecycle/model'
import { LeadDialog } from '../operations/LeadDialog'
import { pageLink, routeQuery } from '../routes'

const states = ['queued', 'scheduled', 'sending', 'retry_wait', 'accepted', 'bounced', 'failed', 'uncertain', 'suppressed', 'cancelled']
const weekdays = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday']

export function Delivery({ campaignId, revisionId, archived }: { campaignId: number; revisionId: number; archived: boolean }) {
  const [selected, setSelected] = useState<number | null>(() => Number(routeQuery().get('execution')) || null)
  const [jobId, setJobId] = useState(() => Number(routeQuery().get('job')) || 0)
  const jump = useQuery(() => jobId ? call<Job & { executionState: string }>('ops_delivery_job', { campaignId, jobId }) : Promise.resolve(undefined), [campaignId, jobId])
  const [offset, setOffset] = useState(0)
  const [review, setReview] = useState<Launch>()
  const [error, setError] = useState('')
  const [loading, setLoading] = useState(false)
  const reviewButton = useRef<HTMLButtonElement>(null)
  const list = useCallback(() => call<Execution[]>('delivery_executions', { campaignId, offset }), [campaignId, offset])
  const { value, error: requestError, refresh } = useLive(campaignId + ':' + offset, list, 1800)
  const records = value ?? []
  const execution = records.find((record) => record.id === selected) ??
    records.find((record) => record.revisionId === revisionId) ?? records[0]

  async function openReview() {
    setError(''); setLoading(true)
    try { setReview(await call<Launch>('delivery_launch_preview', { campaignId, revisionId })) }
    catch (failure) { setError(message(failure)) }
    finally { setLoading(false) }
  }
  return <div className="studio-workspace" aria-label="Campaign delivery">
    <div className="studio-bar">
      <div><h2>Campaign delivery</h2><p className="data-muted">Pigeon submits one email per recipient while it’s open, awake and online. Accepted means the sending server received the submission.</p></div>
      <button ref={reviewButton} className="data-button data-primary" type="button" disabled={loading || archived}
        onClick={() => void openReview()}>Review launch</button>
    </div>
    {(error || requestError || jump.error) && <p className="studio-error" role="alert">{error || requestError || jump.error}</p>}
    {jump.value && <Attempts key={jump.value.id + ':' + jump.value.state} job={jump.value} campaignId={campaignId}
      cancelled={jump.value.executionState === 'cancelled'} onClose={() => setJobId(0)} refresh={() => { refresh(); jump.refresh() }} />}
    {review && <LaunchReview key={review.digest} review={review} onClose={() => { setReview(undefined); reviewButton.current?.focus() }}
      onLaunch={(id) => { setReview(undefined); setOffset(0); setSelected(id); refresh() }} />}
    {records.length > 0 ? <>
      <CampaignLifecycle campaignId={campaignId} />
      <div className="studio-fields studio-inline">
        <label>Execution history<select value={execution?.id ?? ''} onChange={(event) => setSelected(Number(event.target.value))}>
          {records.map((item) => <option key={item.id} value={item.id}>
            Revision {item.revisionNumber} · Execution {item.sequence} · {item.status} · {dateTime(item.createdAtMs)}
          </option>)}
        </select></label>
        {(offset > 0 || records.length === 20) && <>
          <button type="button" className="data-button" disabled={offset === 0} onClick={() => setOffset(Math.max(0, offset - 20))}>Newer executions</button>
          <button type="button" className="data-button" disabled={records.length < 20} onClick={() => setOffset(offset + 20)}>Older executions</button>
        </>}
      </div>
      {execution && <Monitor key={execution.id} execution={execution} campaignId={campaignId} refresh={refresh} />}
    </> : <div className="studio-empty panel"><ListChecks size={22} aria-hidden="true" />
      <h2>No executions yet</h2><p>Review the prepared revision to create a delivery queue.</p></div>}
  </div>
}

function LaunchReview({ review, onClose, onLaunch }: { review: Launch; onClose: () => void; onLaunch: (id: number) => void }) {
  const confirmation = useRef<HTMLElement>(null)
  useEffect(() => { confirmation.current?.focus() }, [])
  const [key] = useState(() => crypto.randomUUID())
  const [accepted, setAccepted] = useState(false)
  const [repeat, setRepeat] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [version, setVersion] = useState<number | null>(null)
  const [approved, setApproved] = useState(false)
  const options = useQuery(() => call<Sequence[]>('sequences_list', { archived: false, before: null }), [])
  const sequence = useQuery(() => version ? call<SequenceApproval>('sequence_review', {
    campaignId: review.campaignId, revisionId: review.revisionId, versionId: version,
  }) : Promise.resolve(null), [review.campaignId, review.revisionId, version])
  const previous = review.previousExecution !== null
  const open = review.previousState === 'active' || review.previousState === 'paused'
  const { schedule, rate } = review.policy
  async function launch() {
    setBusy(true); setError('')
    try {
      const input = {
        campaignId: review.campaignId, revisionId: review.revisionId, confirmationKey: key, digest: review.digest,
        previousExecution: review.previousExecution, eligible: review.eligible, responsibleUse: accepted, confirmRepeat: repeat,
      }
      const id = sequence.value && approved
        ? await call<number>('delivery_launch_sequence', { input, approval: { versionId: sequence.value.versionId, digest: sequence.value.digest, confirmed: true } })
        : await call<number>('delivery_launch', { input })
      onLaunch(id)
    } catch (failure) {
      setError(failure === 'preview_required' ? 'Launch inputs changed. Close this review and open it again.' : message(failure))
    } finally { setBusy(false) }
  }
  return <section ref={confirmation} tabIndex={-1} className="panel studio-pane delivery-review" aria-label="Launch confirmation">
    <div className="studio-pane-heading"><h2>Launch prepared revision {review.revisionNumber}</h2>
      <button className="data-button" type="button" disabled={busy} onClick={onClose}>Close review</button></div>
    <dl className="delivery-review-data">
      <div><dt>Sender</dt><dd>{review.senderName} &lt;{review.senderEmail}&gt;</dd></div>
      <div><dt>Recipients</dt><dd>{review.eligible} eligible · {review.excluded} excluded
        {review.newlySuppressed > 0 && ' · ' + review.newlySuppressed + ' suppressed since preparation'}</dd></div>
      <div><dt>Limits</dt><dd>{rate.daily} per day · {rate.hourly} per hour · {rate.intervalSeconds}s interval</dd></div>
      <div><dt>Window</dt><dd>{schedule.days.map((day) => weekdays[day - 1]).join(', ')} · {schedule.opens}–{schedule.closes} {schedule.timezone}</dd></div>
      <div><dt>Earliest submission</dt><dd>{dateTime(review.earliestMs)} · Account day resets in {review.accountTimezone}</dd></div>
      <div><dt>Estimated duration</dt><dd>{review.estimatedCalendarDays} calendar day{review.estimatedCalendarDays === 1 ? '' : 's'} under the current limits</dd></div>
      <div><dt>Attachments</dt><dd>{review.attachments.map((item) => item.displayName).join(', ') || 'None'}</dd></div>
    </dl>
    {open && <p className="studio-warning">This revision already has an active execution. Resolve or cancel it before launching another.</p>}
    {previous && !open && <><p className="studio-warning">{review.possibleOverlap} recipients may overlap previous submissions.</p>
      <label className="studio-check"><input type="checkbox" checked={repeat} onChange={(event) => setRepeat(event.target.checked)} />
        I reviewed the overlap and authorize another execution of this revision.</label></>}
    <div className="studio-fields">
      <label>Follow-up sequence<select value={version ?? ''} onChange={(event) => {
        setVersion(Number(event.target.value) || null); setApproved(false)
      }}>
        <option value="">Initial message only</option>
        {options.value?.filter((item) => item.latestVersion !== null).map((item) =>
          <option key={item.id} value={item.latestVersion!}>{item.name} · version {item.version}</option>)}
      </select></label>
      {sequence.value && <><p className="data-muted">{sequence.value.steps.length} follow-up step(s) after SMTP acceptance.
        Fresh inbox coverage is required. Replies, opt-outs and permanent bounces stop eligible follow-ups.</p>
        <label className="studio-check"><input type="checkbox" checked={approved} onChange={(event) => setApproved(event.target.checked)} />
          Enable automated follow-ups for {sequence.value.name} version {sequence.value.version}.</label></>}
      {sequence.error && <p className="studio-error" role="alert">Review the follow-up templates, variables and attachments for this campaign.</p>}
    </div>
    <label className="studio-check"><input type="checkbox" checked={accepted} onChange={(event) => setAccepted(event.target.checked)} />
      I have permission to contact this audience and have reviewed suppression and provider rules.</label>
    {error && <p className="studio-error" role="alert">{error}</p>}
    <button className="data-button data-primary studio-fit" type="button"
      disabled={busy || open || !review.eligible || !accepted || (previous && !repeat) || Boolean(version && (!sequence.value || !approved))} onClick={() => void launch()}>
      {busy ? 'Creating queue…' : 'Launch execution'}
    </button>
  </section>
}

function CampaignLifecycle({ campaignId }: { campaignId: number }) {
  const loader = useCallback(() => call<LifecycleMetrics>('campaign_lifecycle_metrics', { campaignId }), [campaignId])
  const { value, error } = useLive(String(campaignId), loader, 4500)
  if (error) return <p className="studio-error" role="alert">{error}</p>
  if (!value) return null
  const metrics: [keyof LifecycleMetrics, string][] = [
    ['initialAccepted', 'Initial accepted'], ['followUpsAccepted', 'Follow-ups accepted'], ['uniqueContacted', 'Unique contacted'],
    ['humanReplies', 'Unique human replies'], ['automaticReplies', 'Automatic replies'], ['bounces', 'Confirmed bounces'],
    ['optOuts', 'Opt-outs'], ['active', 'Ongoing enrollments'], ['stopped', 'Stopped enrollments'], ['upcoming', 'Upcoming follow-ups'],
  ]
  return <section className="studio-workspace" aria-label="Campaign outreach outcomes">
    <dl className="studio-counts">{metrics.map(([key, label]) => <div key={key}><dt>{label}</dt><dd>{value[key].toLocaleString()}</dd></div>)}</dl>
    {value.uniqueContacted > 0 && <p className="data-muted">Human reply rate {(100 * value.humanReplies / value.uniqueContacted).toFixed(1)}%
      {' '}({value.humanReplies} unique respondents out of {value.uniqueContacted} contacted addresses).</p>}
  </section>
}

const metricsLabels: [keyof Metrics, string][] = [
  ['total', 'Prepared eligible'], ['queued', 'Queued'], ['scheduled', 'Scheduled'], ['sending', 'Sending'],
  ['retryWait', 'Retry waiting'], ['accepted', 'SMTP accepted'], ['failed', 'Failed'], ['uncertain', 'Uncertain'],
  ['suppressed', 'Suppressed'], ['cancelled', 'Cancelled'], ['bounced', 'Bounced'],
]

function Monitor({ execution, campaignId, refresh }: { execution: Execution; campaignId: number; refresh: () => void }) {
  const [confirmCancel, setConfirmCancel] = useState(false)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const [search, setSearch] = useState('')
  const [state, setState] = useState('')
  const [positions, setPositions] = useState([0])
  const [selected, setSelected] = useState<Job>()
  const after = positions.at(-1) ?? 0
  const list = useCallback(() => call<Job[]>('delivery_jobs', { input: {
    executionId: execution.id, afterId: after, search, state: state || null,
  } }), [execution.id, after, search, state])
  const rows = useLive(execution.id + ':' + after + ':' + search + ':' + state, list, 1700)
  const actor = rows.value?.find((row) => row.id === selected?.id) ?? selected
  async function change(action: 'pause' | 'resume' | 'cancel' | 'account') {
    setBusy(true); setError('')
    try {
      if (action === 'account') await call('delivery_account_pause', { accountId: execution.accountId, paused: !execution.accountPaused })
      else await call('delivery_execution_action', { id: execution.id, expected: execution.state, action })
      setConfirmCancel(false); refresh(); rows.refresh()
    } catch (failure) { setError(message(failure)) }
    finally { setBusy(false) }
  }
  return <section className="studio-workspace" aria-label="Execution monitor">
    <div className="studio-bar">
      <div><h2>Execution {execution.sequence} · {execution.status}</h2>
        <p className="data-muted">Account health · {readable(execution.accountHealth)}{execution.globalSuspended && ' · Global dispatch suspended'}</p></div>
      <div className="studio-actions">
        <button className="data-button" disabled={busy} type="button" onClick={() => void change('account')}>{execution.accountPaused ? 'Resume account' : 'Pause account'}</button>
        {execution.state === 'active' && <button className="data-button" disabled={busy} type="button" onClick={() => void change('pause')}>Pause campaign</button>}
        {execution.state === 'paused' && <button className="data-button" disabled={busy} type="button" onClick={() => void change('resume')}>Resume campaign</button>}
        {['active', 'paused'].includes(execution.state) && <button className="data-button" type="button" disabled={busy}
          onClick={() => setConfirmCancel(!confirmCancel)}>Cancel campaign</button>}
      </div>
    </div>
    {confirmCancel && <div className="studio-inline" role="group" aria-label="Confirm campaign cancellation">
      <p>Cancel pending jobs. A submission already authorized may still be accepted by SMTP.</p>
      <button type="button" className="data-button data-danger" disabled={busy} onClick={() => void change('cancel')}>Confirm cancellation</button>
    </div>}
    {(error || rows.error) && <p className="studio-error" role="alert">{error || rows.error}</p>}
    <dl className="studio-counts">{metricsLabels.map(([key, name]) =>
      <div key={key}><dt>{name}</dt><dd>{execution.metrics[key].toLocaleString()}</dd></div>)}</dl>
    <p className="data-muted">Next eligible submission {execution.nextEligibleMs ? dateTime(execution.nextEligibleMs) : '—'} ·
      Last SMTP acceptance {execution.lastAcceptedMs ? dateTime(execution.lastAcceptedMs) : '—'}</p>
    <div className="data-toolbar">
      <label className="data-search data-grow"><Search size={14} aria-hidden="true" />
        <input aria-label="Search recipient emails" value={search} onChange={(e) => { setSearch(e.target.value); setPositions([0]); setSelected(undefined) }} placeholder="Search recipient emails" /></label>
      <select aria-label="Filter delivery state" value={state} onChange={(e) => { setState(e.target.value); setPositions([0]); setSelected(undefined) }}>
        <option value="">All states</option>{states.map((item) => <option key={item} value={item}>{readable(item)}</option>)}</select>
    </div>
    <div className="studio-table-scroll panel"><table className="data-table"><thead><tr>
      <th>Recipient</th><th>State</th><th>Attempts</th><th>Reason</th></tr></thead><tbody>
      {(rows.value ?? []).slice(0, 50).map((row) => <tr key={row.id}><td>
        <button className="data-link" type="button" onClick={() => setSelected(row)}>{row.email}</button></td>
        <td>{readable(row.state)}</td><td>{row.attemptCount}</td><td>{readable(row.reason)} {row.smtpCode ?? ''}</td></tr>)}
      {rows.value?.length === 0 && <tr><td colSpan={4}>No matching jobs.</td></tr>}
    </tbody></table></div>
    {(after > 0 || (rows.value?.length ?? 0) > 50) && <div className="studio-inline">
      <button type="button" className="data-button" disabled={!after} onClick={() => { setPositions(positions.slice(0, -1)); setSelected(undefined) }}>Previous recipients</button>
      <button type="button" className="data-button" disabled={(rows.value?.length ?? 0) <= 50}
        onClick={() => { const last = rows.value?.[49]; if (last) setPositions([...positions, last.id]); setSelected(undefined) }}>Next recipients</button>
    </div>}
    {actor && <Attempts key={actor.id + ':' + actor.state} job={actor} campaignId={campaignId} cancelled={execution.state === 'cancelled'} onClose={() => setSelected(undefined)}
      refresh={() => { refresh(); rows.refresh() }} />}
  </section>
}

type Decision = 'confirm_accepted' | 'cancel' | 'retry' | 'resend_uncertain'
const decisions: Record<Decision, string> = {
  confirm_accepted: 'Record external acceptance', cancel: 'Close without resending', retry: 'Retry failed job', resend_uncertain: 'Authorize resend',
}

function Attempts({ job, campaignId, cancelled, onClose, refresh }: { job: Job; campaignId: number; cancelled: boolean; onClose: () => void; refresh: () => void }) {
  const [creatingLead, setCreatingLead] = useState(false)
  const [action, setAction] = useState<Decision>()
  const [before, setBefore] = useState<number>()
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const history = useCallback(() => call<Attempt[]>('delivery_attempts', { jobId: job.id, before }), [job.id, before])
  const { value, error: requestError } = useLive(job.id + ':' + before, history, 2200)
  const available: Decision[] = job.state === 'uncertain' ? ['confirm_accepted', 'cancel']
    : job.state === 'failed' ? ['cancel'] : []
  if (!cancelled && job.state === 'uncertain') available.push('resend_uncertain')
  if (!cancelled && job.state === 'failed') available.unshift('retry')

  async function resolve() {
    if (!action) return
    setError(''); setBusy(true)
    try { await call('delivery_resolve', { jobId: job.id, expected: job.state, action, confirmed: true }); refresh(); onClose() }
    catch (failure) { setError(message(failure)) }
    finally { setBusy(false) }
  }
  return <section className="panel studio-pane" aria-label="Recipient attempt history">
    <div className="studio-pane-heading"><h3>Attempt history · {job.email}</h3>
      <div className="studio-actions">
        <button className="data-button" type="button" onClick={() => setCreatingLead(true)}>Create lead</button>
        <button className="data-button" type="button" onClick={onClose}>Close attempt history</button>
      </div></div>
    <p className="data-muted">Message ID <code>{job.messageId}</code></p>
    {(error || requestError) && <p className="studio-error" role="alert">{error || requestError}</p>}
    {value?.length === 0 && <p className="data-muted">This job has no attempts.</p>}
    {(value ?? []).slice(0, 50).map((attempt) => <div className="delivery-attempt" key={attempt.id}>
      <strong>Attempt {attempt.generation} · {readable(attempt.outcome || 'in_progress')}</strong>
      <span>{dateTime(attempt.startedAtMs)} · {readable(attempt.reason)} {attempt.smtpCode ?? ''}</span>
      {attempt.submissionAtMs && <span>Submission authorized {dateTime(attempt.submissionAtMs)}</span>}
      {attempt.providerQueueId && <span>Provider queue ID {attempt.providerQueueId}</span>}
    </div>)}
    <div className="studio-inline">
      {(value?.length ?? 0) > 50 && <button className="data-button" type="button"
        onClick={() => setBefore(value?.[49]?.id)}>Older attempts</button>}
      {before && <button className="data-button" type="button" onClick={() => setBefore(undefined)}>Latest attempts</button>}
    </div>
    <div className="studio-inline">{available.map((option) => <button type="button" className="data-button" key={option}
      onClick={() => setAction(option)}>{decisions[option]}</button>)}</div>
    {action && <div className="delivery-attempt">
      <p className={action === 'resend_uncertain' ? 'studio-warning' : 'data-muted'}>
        {action === 'resend_uncertain' ? 'The original message may already have been accepted. Resending can create a duplicate.' :
          action === 'confirm_accepted' ? 'Use this only after verifying acceptance in external SMTP records.' :
            action === 'retry' ? 'Review and correct the failure before authorizing another attempt.' : 'Close this job without another submission.'}
      </p>
      <button className="data-button" type="button" disabled={busy} onClick={() => void resolve()}>Confirm {decisions[action].toLowerCase()}</button>
    </div>}
    {creatingLead && <LeadDialog origin={{ campaignId, email: job.email }} onClose={() => setCreatingLead(false)}
      onSaved={(result) => { window.location.hash = pageLink('leads', { id: result.lead.id }) }} />}
  </section>
}

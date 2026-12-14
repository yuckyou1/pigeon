import { useCallback, useState } from 'react'
import { Inbox as InboxIcon, RefreshCw, Search, ShieldCheck } from 'lucide-react'
import { call, message } from '../data'
import { readable, useLive } from '../delivery/model'
import { useQuery } from '../studio/hooks'
import { dateTime, type Account, type CampaignSummary } from '../studio/model'
import { EnrollmentControls } from './EnrollmentControls'
import { LeadDialog } from '../operations/LeadDialog'
import { pageLink, routeQuery } from '../routes'
import { kindLabel, messageKinds, reviewNeeded, type Candidate, type Enrollment, type MessageDetail, type MessageSummary, type SyncStatus } from './model'

const failures: Record<string, string> = {
  account_changed: 'Account settings changed. Refresh to verify the current mailbox.',
  inbox_authentication_failed: 'The mailbox rejected the credentials. Update them in Email Accounts.',
  inbox_tls_failed: 'Mailbox TLS verification failed. Check the hostname and security mode.',
  inbox_timed_out: 'The mailbox timed out. Follow-ups stay on hold until a refresh succeeds.',
  inbox_unreachable: 'The mailbox is unavailable. Check the connection and refresh.',
  inbox_snapshot_incomplete: 'Pigeon could not complete this mailbox snapshot. Refresh to continue.',
  inbox_backfill_pending: 'More mailbox history remains to be checked. Refresh to continue.',
  mailbox_coverage_changed: 'Mailbox coverage changed. Review the source mailbox before restoring follow-ups.',
  inbox_limits_exceeded: 'The mailbox returned a response beyond the supported limits.',
  operator_cancelled: 'Refresh cancelled.',
}

export function Inbox() {
  const accounts = useQuery(() => call<{ accounts: Account[] }>('accounts_list'), [])
  const [selected, setSelected] = useState(() => Number(routeQuery().get('account')) || undefined)
  const [jump, setJump] = useState(() => Number(routeQuery().get('message')) || undefined)
  const account = accounts.value?.accounts.find((item) => item.id === selected) ?? accounts.value?.accounts[0]
  return <div className="studio-workspace">
    {accounts.error && <p className="studio-error" role="alert">{accounts.error}</p>}
    {accounts.value && !account && <div className="studio-empty panel"><InboxIcon aria-hidden="true" size={24} />
      <h2>Connect an inbox</h2><p>Add an IMAP account to review replies and delivery notices.</p>
      <a className="data-button data-primary" href="#/email-accounts">Email Accounts</a></div>}
    {account && <Mailbox key={account.id} account={account} jump={jump} accounts={accounts.value?.accounts ?? []}
      select={(id) => { setJump(undefined); setSelected(id) }} />}
  </div>
}

function Mailbox({ account, accounts, select, jump }: { account: Account; accounts: Account[]; select: (id: number) => void; jump?: number }) {
  const [search, setSearch] = useState('')
  const [campaign, setCampaign] = useState<number | null>(null)
  const [kind, setKind] = useState('')
  const [pages, setPages] = useState<(number | null)[]>([null])
  const [selectedMessage, setSelectedMessage] = useState<number | undefined>(jump)
  const [syncing, setSyncing] = useState(false)
  const [error, setError] = useState('')
  const accountId = account.id
  const before = pages.at(-1)
  const statusReader = useCallback(() => call<SyncStatus>('inbox_status', { accountId }), [accountId])
  const health = useLive(String(accountId), statusReader, 1800)
  const listReader = useCallback(() => call<MessageSummary[]>('inbox_messages', {
    input: { accountId, before, search, campaignId: campaign, classification: kind || null },
  }), [accountId, before, search, campaign, kind])
  const list = useLive(JSON.stringify([accountId, before, search, campaign, kind]), listReader, 3500)
  const campaigns = useQuery(() => call<CampaignSummary[]>('campaigns_list', { search: '', archived: false, offset: 0 }), [])
  const jumpMessage = useQuery(() => jump && jump === selectedMessage
    ? call<MessageDetail>('inbox_detail', { accountId, messageId: jump }) : Promise.resolve(undefined), [accountId, jump, selectedMessage])
  const selected = list.value?.find((row) => row.id === selectedMessage) ?? jumpMessage.value?.summary ?? (!selectedMessage ? list.value?.[0] : undefined)
  const busy = syncing || health.value?.state === 'syncing'
  function resetPage() { setPages([null]); setSelectedMessage(undefined) }
  async function sync(command: string) {
    setError('')
    if (command === 'inbox_refresh') setSyncing(true)
    try {
      await call(command, { accountId, ...(command === 'inbox_acknowledge_coverage' ? { confirmed: true } : {}) })
      health.refresh(); list.refresh()
    } catch (failure) { setError(message(failure)) }
    finally { if (command === 'inbox_refresh') setSyncing(false) }
  }
  return <>
    <div className="panel lifecycle-mail-toolbar">
      <div className="studio-fields lifecycle-toolbar-fields">
        <label>Account<select value={account.id} onChange={(e) => select(Number(e.target.value))}>
          {accounts.map((item) => <option key={item.id} value={item.id}>{item.displayName} · {item.senderEmail}</option>)}
        </select></label>
        <div className="lifecycle-sync-state"><span><ShieldCheck size={15} aria-hidden="true" /> {readable(health.value?.state ?? 'checking')}</span>
          <span className="data-muted">{health.value?.lastSuccessMs ? 'Last synced ' + dateTime(health.value.lastSuccessMs) : 'Inbox freshness pending'}</span></div>
        <div className="studio-actions">
          <button type="button" className="data-button data-primary" disabled={busy} onClick={() => void sync('inbox_refresh')}>
            <RefreshCw size={15} aria-hidden="true" />{busy ? 'Synchronizing…' : 'Refresh inbox'}</button>
          {busy && <button type="button" className="data-button" onClick={() => void sync('inbox_cancel_sync')}>Cancel refresh</button>}
        </div>
      </div>
      {health.value?.failure && <p className="data-muted">{failures[health.value.failure] ?? readable(health.value.failure)}</p>}
      {health.value?.state === 'coverage_review' && <details className="studio-disclosure"><summary>Review changed mailbox coverage</summary>
        <p>Check the source mailbox for replies and opt-outs that the new snapshot may have missed. Review affected enrollments individually.</p>
        <button type="button" className="data-button" onClick={() => void sync('inbox_acknowledge_coverage')}>Acknowledge coverage change</button>
      </details>}
      {health.value && <MailboxSettings key={health.value.revision} accountId={accountId} initial={health.value} onSave={health.refresh} />}
    </div>
    {(error || health.error || list.error || jumpMessage.error) && <p className="studio-error" role="alert">{error || health.error || list.error || jumpMessage.error}</p>}
    <div className="data-toolbar">
      <label className="data-search data-grow"><Search size={15} aria-hidden="true" />
        <input aria-label="Search conversations" placeholder="Search subject or sender" value={search}
          onChange={(e) => { setSearch(e.target.value); resetPage() }} /></label>
      <select aria-label="Filter by campaign" value={campaign ?? ''} onChange={(e) => { setCampaign(Number(e.target.value) || null); resetPage() }}>
        <option value="">All campaigns</option>{campaigns.value?.map((item) => <option key={item.id} value={item.id}>{item.name}</option>)}
      </select>
      <select aria-label="Filter message classification" value={kind} onChange={(e) => { setKind(e.target.value); resetPage() }}>
        <option value="">All messages</option><option value="review">Review required</option>
        {messageKinds.map(([value, label]) => <option key={value} value={value}>{label}</option>)}
      </select>
    </div>
    <div className="panel lifecycle-inbox">
      <aside className="lifecycle-conversations" aria-label="Conversation list">
        {list.value?.slice(0, 50).map((row) => <button type="button" key={row.id}
          aria-pressed={row.id === selected?.id} className="lifecycle-conversation" onClick={() => setSelectedMessage(row.id)}>
          <span className="lifecycle-line"><strong>{row.sender ?? 'Unknown sender'}</strong>
            {reviewNeeded(row) && <span className="lifecycle-review-dot" title="Needs review"><span className="sr-only">Needs review</span></span>}</span>
          <span className="lifecycle-subject">{row.subject || 'No subject'}</span>
          <span className="lifecycle-line data-muted"><span>{kindLabel(row.classification)}</span><time>{dateTime(row.receivedMs)}</time></span>
        </button>)}
        {list.value?.length === 0 && <p className="lifecycle-empty data-muted">No conversations match this view.</p>}
        {(pages.length > 1 || (list.value?.length ?? 0) > 50) && <div className="lifecycle-empty studio-actions">
          <button className="data-button" type="button" disabled={pages.length === 1}
            onClick={() => { setPages(pages.slice(0, -1)); setSelectedMessage(undefined) }}>Newer</button>
          <button className="data-button" type="button" disabled={(list.value?.length ?? 0) <= 50}
            onClick={() => { setPages([...pages, list.value?.[49]?.id ?? null]); setSelectedMessage(undefined) }}>Older</button>
        </div>}
      </aside>
      {selected ? <Conversation key={selected.id} accountId={accountId} selected={selected} changed={list.refresh} />
        : <div className="lifecycle-empty lifecycle-reader"><h2>Read messages here</h2><p>Refresh the inbox to check for replies and delivery notices.</p></div>}
    </div>
  </>
}

function MailboxSettings({ initial, accountId, onSave }: { initial: SyncStatus; accountId: number; onSave: () => void }) {
  const [inbound, setInbound] = useState(initial.folders.filter((folder) => !folder.sent && folder.name !== 'INBOX').map((folder) => folder.name).join(', '))
  const [sent, setSent] = useState(initial.folders.filter((folder) => folder.sent).map((folder) => folder.name).join(', '))
  const [days, setDays] = useState(initial.historyDays)
  const [poll, setPoll] = useState(initial.pollMinutes)
  const [error, setError] = useState('')
  async function save() {
    setError('')
    const folders = [{ name: 'INBOX', sent: false }, ...inbound.split(',').map((name) => ({ name: name.trim(), sent: false })),
      ...sent.split(',').map((name) => ({ name: name.trim(), sent: true }))].filter((folder) => folder.name)
    try { await call('inbox_configure', { input: { accountId, expected: initial.revision, historyDays: days, pollMinutes: poll, folders } }); onSave() }
    catch (failure) { setError(message(failure)) }
  }
  return <details className="studio-disclosure"><summary>Mailbox scope and polling</summary>
    <p className="data-muted">Pigeon reads INBOX and the folders listed below. Selected message content is stored on this device.</p>
    <div className="studio-fields lifecycle-settings">
      <label>Additional incoming folders<input value={inbound} onChange={(e) => setInbound(e.target.value)} placeholder="Folder names separated by commas" /></label>
      <label>Sent folders<input value={sent} onChange={(e) => setSent(e.target.value)} placeholder="Folder names separated by commas" /></label>
      <label>History in days<input type="number" min={7} max={365} value={days} onChange={(e) => setDays(Number(e.target.value))} /></label>
      <label>Polling interval in minutes<input type="number" min={0} max={120} value={poll} onChange={(e) => setPoll(Number(e.target.value))} /></label>
    </div>
    <p className="data-muted">Use 0 for manual refresh or 2–120 minutes for background polling.</p>
    <button type="button" className="data-button" onClick={() => void save()}>Save mailbox settings</button>
    {error && <p className="studio-error" role="alert">{error}</p>}
  </details>
}

function SafeBody({ html, plain, title }: { html: string; plain: string; title: string }) {
  const [mode, setMode] = useState<'plain' | 'html'>(plain || !html ? 'plain' : 'html')
  const blocked = html.replaceAll('<a href=', '<a data-preview-href=')
  return <div className="lifecycle-body">
    {html && <div className="studio-segmented" role="group" aria-label="Message format">
      <button type="button" aria-pressed={mode === 'plain'} onClick={() => setMode('plain')}>Plain text</button>
      <button type="button" aria-pressed={mode === 'html'} onClick={() => setMode('html')}>HTML</button>
    </div>}
    {mode === 'html' && html
      ? <iframe title={title + ' HTML'} sandbox="" referrerPolicy="no-referrer"
        srcDoc={'<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src \'none\'; base-uri \'none\'; form-action \'none\'"><body>' + blocked + '</body>'} />
      : <pre>{plain || 'No readable plain-text content.'}</pre>}
  </div>
}

function Conversation({ accountId, selected, changed }: { accountId: number; selected: MessageSummary; changed: () => void }) {
  const [messageId, setMessageId] = useState(selected.id)
  const detail = useQuery(() => call<MessageDetail>('inbox_detail', { accountId, messageId }), [accountId, messageId])
  const item = detail.value
  const rootJob = item?.outgoing[0]?.jobId
  const sequence = useQuery(() => rootJob ? call<Enrollment[]>('sequence_enrollments', {
    input: { sequenceId: null, initialJobId: rootJob, search: '', after: null },
  }) : Promise.resolve([]), [rootJob])
  const [review, setReview] = useState(false)
  const [suppress, setSuppress] = useState(false)
  const [lead, setLead] = useState(false)
  const [error, setError] = useState('')
  const changedHere = () => { detail.refresh(); sequence.refresh(); changed() }
  async function doSuppress(email: string) {
    setError('')
    try { await call('inbox_record_opt_out', { email, confirmed: true }); setSuppress(false); changedHere() }
    catch (failure) { setError(message(failure)) }
  }
  return <>
    <article className="lifecycle-reader" aria-label="Conversation message">
      <header><h2>{item?.summary.subject || selected.subject || 'No subject'}</h2>
        {item && <><p className="data-muted">{item.payload.senderName} {item.payload.sender && '<' + item.payload.sender + '>'}</p>
          <div className="lifecycle-line"><span>{kindLabel(item.summary.classification)}</span><time>{dateTime(item.summary.receivedMs)}</time></div></>}
      </header>
      {detail.error && <p className="studio-error" role="alert">{detail.error}</p>}
      {item && <>
        <SafeBody key={item.summary.id} html={item.payload.html} plain={item.payload.plain} title="Incoming message" />
        {item.payload.attachmentCount > 0 && <p className="data-muted">{item.payload.attachmentCount} attachment(s) on the provider.</p>}
        {(item.outgoing.length > 0 || item.incoming.length > 1) && <section className="lifecycle-thread" aria-label="Conversation history">
          <h3>Conversation history</h3>
          {item.outgoing.map((outgoing) => <details key={outgoing.jobId}><summary>
            <strong>{outgoing.subject || 'Outgoing message'}</strong>
            <span>Local outgoing · {readable(outgoing.state)} · {dateTime(outgoing.acceptedMs ?? outgoing.createdMs)}</span>
          </summary><p className="data-muted">From {outgoing.sender ?? 'Recorded sender'} to {outgoing.to}</p>
            <SafeBody html={outgoing.html} plain={outgoing.plain} title={'Outgoing message ' + outgoing.jobId} /></details>)}
          {item.incoming.filter((row) => row.id !== messageId).map((row) => <button type="button" className="lifecycle-history" key={row.id}
            onClick={() => { setMessageId(row.id); setReview(false) }}><strong>{row.subject || 'No subject'}</strong>
            <span>{kindLabel(row.classification)} · {dateTime(row.receivedMs)}</span></button>)}
        </section>}
      </>}
    </article>
    <aside className="lifecycle-inspector" aria-label="Conversation context">
      {item && <>
        <h3>Contact and campaign</h3>
        <dl className="lifecycle-context"><dt>Contact</dt><dd>{item.contactName || item.contactEmail || 'Unassociated'}</dd>
          <dt>Campaign</dt><dd>{item.summary.campaignName ?? 'Unassociated'}</dd>
          <dt>Evidence</dt><dd>{readable(item.summary.reason)}</dd></dl>
        {item.suppressed && <p className="lifecycle-alert">Address suppressed</p>}
        {item.contactEmail && !item.suppressed && (suppress
          ? <div className="lifecycle-confirm"><p>Suppress {item.contactEmail} across this workspace.</p><div className="studio-actions">
            <button type="button" className="data-button" onClick={() => setSuppress(false)}>Back</button>
            <button type="button" className="data-button data-danger" onClick={() => void doSuppress(item.contactEmail!)}>Confirm opt-out</button>
          </div></div>
          : <button type="button" className="data-button" onClick={() => setSuppress(true)}>Record opt-out</button>)}
        {item.summary.origin === 'inbound' && <button type="button" className="data-button" onClick={() => setReview(!review)}>
          {review ? 'Close review' : 'Review association'}</button>}
        {item.summary.conversationId && item.outgoing[0] && <button type="button" className="data-button" onClick={() => setLead(true)}>Create lead</button>}
        {lead && item.summary.conversationId && <LeadDialog origin={{ conversationId: item.summary.conversationId, email: item.outgoing[0]?.to }}
          onClose={() => setLead(false)} onSaved={(result) => { window.location.hash = pageLink('leads', { id: result.lead.id }) }} />}
        {review && <ReviewForm key={item.summary.id} accountId={accountId} item={item} saved={() => { setReview(false); changedHere() }} />}
        {sequence.value?.[0] && <section aria-label="Conversation enrollment"><h3>Sequence enrollment</h3>
          <EnrollmentControls key={sequence.value[0].id} entry={sequence.value[0]} updated={changedHere} /></section>}
        {error && <p className="studio-error" role="alert">{error}</p>}
      </>}
    </aside>
  </>
}

function ReviewForm({ accountId, item, saved }: { accountId: number; item: MessageDetail; saved: () => void }) {
  const [search, setSearch] = useState('')
  const [job, setJob] = useState<number | null>(item.candidates[0]?.jobId ?? null)
  const [kind, setKind] = useState('human_reply')
  const [error, setError] = useState('')
  const options = useQuery(() => call<Candidate[]>('inbox_candidates', { accountId, search, before: null }), [accountId, search], 160)
  const candidates = [...new Map([...item.candidates, ...(options.value ?? [])].map((row) => [row.jobId, row])).values()]
  async function apply() {
    setError('')
    try {
      await call('inbox_review', { input: { accountId, messageId: item.summary.id, jobId: kind === 'unrelated' ? null : job,
        expected: item.summary.classification, classification: kind, confirmed: true } })
      saved()
    } catch (failure) { setError(message(failure)) }
  }
  return <div className="studio-fields lifecycle-confirm">
    <label>Classification<select value={kind} onChange={(e) => setKind(e.target.value)}>
      {['human_reply', 'automatic_reply', 'out_of_office', 'opt_out', 'unrelated'].map((value) =>
        <option key={value} value={value}>{kindLabel(value)}</option>)}</select></label>
    {kind !== 'unrelated' && <><label>Find outgoing message<input value={search} onChange={(e) => setSearch(e.target.value)} /></label>
      <label>Associate with<select value={job ?? ''} onChange={(e) => setJob(Number(e.target.value) || null)}>
        <option value="">Choose a matching message</option>{candidates.map((candidate) => <option key={candidate.jobId}
          value={candidate.jobId}>{candidate.email} · {candidate.campaign}</option>)}</select></label></>}
    <button type="button" className="data-button data-primary" disabled={kind !== 'unrelated' && !job}
      onClick={() => void apply()}>Save review decision</button>
    {(error || options.error) && <p className="studio-error" role="alert">{error || options.error}</p>}
  </div>
}

import { useCallback, useState } from 'react'
import { ChevronDown, ChevronUp, ListTree, Plus } from 'lucide-react'
import { call, message } from '../data'
import { readable, useLive } from '../delivery/model'
import { Preview } from '../studio/Composer'
import { useQuery } from '../studio/hooks'
import { dateTime, type Account, type Campaign, type CampaignSummary, type Mode, type Signature, type TemplateSummary } from '../studio/model'
import { EnrollmentControls } from './EnrollmentControls'
import { useOperationsPreferences } from '../operations/Common'
import { newSequence, type Definition, type Enrollment, type JourneyStep, type Sequence, type SequenceDraft, type Step } from './model'

export function Sequences() {
  const [selected, select] = useState<number | 'new'>()
  const [archived, setArchived] = useState(false)
  const [pages, setPages] = useState<(number | null)[]>([null])
  const before = pages.at(-1)
  const load = useCallback(() => call<Sequence[]>('sequences_list', { archived, before }), [archived, before])
  const catalogue = useLive(JSON.stringify([archived, before]), load, 4000)
  const detail = useQuery(() => typeof selected === 'number' ? call<Definition>('sequence_detail', { id: selected })
    : Promise.resolve(undefined), [selected])
  const records = catalogue.value ?? []
  return <div className="studio-workspace">
    <div className="studio-bar"><p className="data-muted">Build reusable follow-ups and review enrolled recipients.</p>
      <div className="studio-actions"><select aria-label="Sequence library status" value={archived ? 'archived' : 'current'}
        onChange={(e) => { setArchived(e.target.value === 'archived'); setPages([null]); select(undefined) }}>
        <option value="current">Current sequences</option><option value="archived">Archived sequences</option></select>
        <button className="data-button data-primary" type="button" onClick={() => select('new')}><Plus size={15} aria-hidden="true" />New sequence</button>
      </div></div>
    {(catalogue.error || detail.error) && <p className="studio-error" role="alert">{catalogue.error || detail.error}</p>}
    {selected === 'new' || detail.value
      ? <Builder key={selected} initial={detail.value} onBack={() => select(undefined)} refreshed={(id) => {
        select(id); catalogue.refresh(); detail.refresh()
      }} />
      : records.length > 0 ? <div className="studio-table-scroll panel">
        <table className="data-table"><thead><tr><th>Sequence</th><th>Version</th><th>Enrolled</th><th>Ongoing</th></tr></thead>
          <tbody>{records.slice(0, 50).map((row) => <tr key={row.id}>
            <td><button className="data-link" type="button" onClick={() => select(row.id)}>{row.name}</button></td>
            <td>{row.version ? 'Published ' + row.version : 'Draft'}</td><td>{row.enrolled}</td><td>{row.active}</td>
          </tr>)}</tbody></table>
      </div> : catalogue.value && <div className="studio-empty panel"><ListTree size={23} aria-hidden="true" />
        <h2>{archived ? 'No archived sequences' : 'No sequences yet'}</h2>
        <p>Choose a published email template for each follow-up and set its delay.</p></div>}
    {(pages.length > 1 || records.length > 50) && selected === undefined && <div className="studio-actions">
      <button className="data-button" type="button" disabled={pages.length === 1} onClick={() => setPages(pages.slice(0, -1))}>Newer sequences</button>
      <button className="data-button" type="button" disabled={records.length <= 50}
        onClick={() => setPages([...pages, records[49]?.id ?? null])}>Older sequences</button>
    </div>}
  </div>
}

function Builder({ initial, onBack, refreshed }: { initial?: Definition; onBack: () => void; refreshed: (id: number) => void }) {
  const defaults = useOperationsPreferences().value
  const [entry, setEntry] = useState(initial)
  const [draft, edit] = useState<SequenceDraft>(initial?.draft ?? newSequence())
  const [tab, setTab] = useState<'editor' | 'enrollments'>('editor')
  const [busy, setBusy] = useState(false)
  const [notice, setNotice] = useState('')
  const [error, setError] = useState('')
  const templates = useQuery(() => call<TemplateSummary[]>('templates_list', { search: '', archived: false, offset: 0 }), [])
  const signatures = useQuery(() => call<Signature[]>('signatures_list'), [])
  const accounts = useQuery(() => call<{ accounts: Account[] }>('accounts_list'), [])
  const templateVersions = templates.value?.filter((template) => template.latestVersionId != null) ?? []
  const valid = draft.name.trim().length > 0 && draft.steps.every((step) => step.templateVersionId > 0 && step.days >= 1 && step.days <= 30
    && (step.signatureMode !== 'override' || step.signatureId))
  const readonly = entry?.archived ?? false
  function changeStep(index: number, values: Partial<Step>) {
    edit({ ...draft, steps: draft.steps.map((step, i) => i === index ? { ...step, ...values } : step) })
  }
  function move(index: number, offset: number) {
    const steps = [...draft.steps]
    const first = steps[index]
    const second = steps[index + offset]
    if (!first || !second) return
    steps[index] = second; steps[index + offset] = first
    edit({ ...draft, steps })
  }
  async function save(operation: 'save' | 'publish' | 'archive' | 'duplicate') {
    setBusy(true); setError(''); setNotice('')
    try {
      if (operation === 'archive' && entry) {
        await call('sequence_archive', { id: entry.id, expected: entry.revision, archived: !entry.archived })
        const updated = await call<Definition>('sequence_detail', { id: entry.id })
        setEntry(updated); refreshed(updated.id); setNotice(updated.archived ? 'Sequence archived.' : 'Sequence restored.')
        return
      }
      const duplicate = operation === 'duplicate'
      const updated = entry && draft === entry.draft && !duplicate ? entry : await call<Definition>('sequence_save', {
        id: duplicate ? null : entry?.id ?? null, expected: duplicate ? null : entry?.revision ?? null,
        draft: duplicate ? { ...draft, name: (draft.name + ' copy').slice(0, 100) } : draft,
      })
      let record = updated
      if (operation === 'publish') {
        await call<number>('sequence_publish', { id: updated.id, expected: updated.revision })
        record = await call<Definition>('sequence_detail', { id: updated.id })
      }
      setEntry(record); edit(record.draft); refreshed(record.id)
      setNotice(operation === 'publish' ? 'Sequence version published.' : 'Sequence draft saved.')
    } catch (failure) { setError(message(failure)) } finally { setBusy(false) }
  }
  return <section className="studio-workspace" aria-label="Sequence workspace">
    <div className="studio-bar"><div className="studio-inline">
      <button type="button" className="data-button" onClick={onBack}>Sequence library</button><h2>{entry ? entry.draft.name : 'New sequence'}</h2>
    </div><div className="studio-actions">
      {entry && <><button type="button" className="data-button" disabled={busy} onClick={() => void save('duplicate')}>Duplicate</button>
        <button type="button" className="data-button" disabled={busy} onClick={() => void save('archive')}>{readonly ? 'Restore' : 'Archive'}</button></>}
      <button type="button" className="data-button" disabled={!valid || busy || readonly} onClick={() => void save('save')}>Save draft</button>
      <button type="button" className="data-button data-primary" disabled={!valid || busy || readonly} onClick={() => void save('publish')}>Publish version</button>
    </div></div>
    {entry && <div className="studio-segmented" role="group" aria-label="Sequence view">
      <button type="button" aria-pressed={tab === 'editor'} onClick={() => setTab('editor')}>Editor</button>
      <button type="button" aria-pressed={tab === 'enrollments'} onClick={() => setTab('enrollments')}>Enrollments</button>
    </div>}
    {notice && <p className="data-muted" role="status">{notice}</p>}
    {(error || templates.error) && <p className="studio-error" role="alert">{error || templates.error}</p>}
    {tab === 'enrollments' && entry ? <EnrollmentTable sequenceId={entry.id} /> : <>
      <div className="lifecycle-builder-grid">
        <div className="panel studio-pane studio-fields">
          <label>Sequence name<input value={draft.name} disabled={readonly} onChange={(event) => edit({ ...draft, name: event.target.value })} /></label>
          <label>Description<textarea rows={2} disabled={readonly} value={draft.description} onChange={(event) => edit({ ...draft, description: event.target.value })} /></label>
          <label>Opt-out instruction on follow-ups<input disabled={readonly} value={draft.optOutInstruction}
            onChange={(event) => edit({ ...draft, optOutInstruction: event.target.value })} /></label>
          {entry?.versions.length ? <p className="data-muted">Published version {entry.versions[0]?.version}. Existing enrollments keep their approved version.</p> : null}
        </div>
        <section className="panel studio-pane" aria-label="Sequence steps">
          <div className="studio-bar"><h3>Message steps</h3><a className="data-link" href="#/templates">Edit email templates</a></div>
          <ol className="lifecycle-steps">
            <li><span className="lifecycle-step-index">1</span><div><strong>Initial campaign message</strong>
              <p className="data-muted">The prepared campaign sets the audience, timezone and sending window.</p></div></li>
            {draft.steps.map((step, index) => <li key={index}><span className="lifecycle-step-index">{index + 2}</span>
              <div className="studio-fields lifecycle-step-body">
                <div className="studio-bar"><strong>Follow-up {index + 1}</strong><div className="studio-actions">
                  <button className="data-button" aria-label={'Move follow-up ' + (index + 1) + ' up'} type="button" disabled={readonly || index === 0}
                    onClick={() => move(index, -1)}><ChevronUp size={15} /></button>
                  <button className="data-button" aria-label={'Move follow-up ' + (index + 1) + ' down'} type="button" disabled={readonly || index === draft.steps.length - 1}
                    onClick={() => move(index, 1)}><ChevronDown size={15} /></button>
                  <button className="data-button" type="button" disabled={readonly}
                    onClick={() => edit({ ...draft, steps: draft.steps.filter((_, i) => i !== index) })}>Remove</button>
                </div></div>
                <label>Published email template<select disabled={readonly} value={step.templateVersionId || ''}
                  onChange={(e) => changeStep(index, { templateVersionId: Number(e.target.value) })}>
                  <option value="">Choose a template</option>
                  {step.templateVersionId > 0 && !templateVersions.some((template) => template.latestVersionId === step.templateVersionId)
                    && <option value={step.templateVersionId}>Saved template version {step.templateVersionId}</option>}
                  {templateVersions.map((template) => <option key={template.id} value={template.latestVersionId!}>{template.name} · version {template.latestVersion}</option>)}
                </select></label>
                <label>Follow-up signature<select disabled={readonly} value={step.signatureMode ?? 'inherit'}
                  onChange={(event) => changeStep(index, { signatureMode: event.target.value as Mode, signatureId: null })}>
                  <option value="inherit">Use template or campaign signature</option><option value="none">No signature</option>
                  <option value="override">Choose a signature</option>
                </select></label>
                {step.signatureMode === 'override' && <label>Sender signature<select disabled={readonly} value={step.signatureId ?? ''}
                  onChange={(event) => changeStep(index, { signatureId: Number(event.target.value) || null })}>
                  <option value="">Choose a signature</option>{(signatures.value ?? []).map((signature) => <option key={signature.id} value={signature.id ?? ''}>
                    {signature.name} · {accounts.value?.accounts.find((account) => account.id === signature.accountId)?.displayName ?? 'Sender'}</option>)}
                </select></label>}
                <div className="lifecycle-delay">
                  <label>Delay after acceptance<input type="number" min={1} max={30} disabled={readonly} value={step.days}
                    onChange={(e) => changeStep(index, { days: Number(e.target.value) })} /></label>
                  <label>Count<select value={step.unit} disabled={readonly}
                    onChange={(e) => changeStep(index, { unit: e.target.value as Step['unit'] })}>
                    <option value="business">Business days</option><option value="calendar">Calendar days</option>
                  </select></label>
                </div>
                <label className="studio-check"><input type="checkbox" disabled={readonly} checked={step.useAttachments}
                  onChange={(e) => changeStep(index, { useAttachments: e.target.checked })} />Include template attachments</label>
              </div></li>)}
          </ol>
          <button type="button" className="data-button" disabled={readonly || draft.steps.length >= 3}
            onClick={() => edit({ ...draft, steps: [...draft.steps, { templateVersionId: 0, days: defaults?.sequenceDays ?? 4, unit: defaults?.sequenceUnit ?? 'business', useAttachments: false }] })}>
            <Plus size={15} aria-hidden="true" /> Add follow-up</button>
          <p className="data-muted">Human replies, verified opt-outs and permanent bounces stop follow-ups. Ambiguous replies and out-of-office messages require review.</p>
        </section>
      </div>
      <Journey draft={draft} valid={valid} />
    </>}
  </section>
}

function Journey({ draft, valid }: { draft: SequenceDraft; valid: boolean }) {
  const [id, setId] = useState<number>()
  const [position, setPosition] = useState(1)
  const [preview, setPreview] = useState<JourneyStep[]>()
  const [active, setActive] = useState(0)
  const [error, setError] = useState('')
  const campaigns = useQuery(() => call<CampaignSummary[]>('campaigns_list', { search: '', archived: false, offset: 0 }), [])
  const campaign = useQuery(() => id ? call<Campaign>('campaign_detail', { id }) : Promise.resolve(null), [id])
  const revision = campaign.value?.revisions[0]?.id
  const step = preview?.[active]
  async function check() {
    setError('')
    try {
      const steps = await call<JourneyStep[]>('sequence_journey', { campaignId: id, revisionId: revision, position: position - 1, draft })
      setPreview(steps); setActive(0)
    } catch (failure) { setError(message(failure)); setPreview(undefined) }
  }
  return <section className="panel studio-pane studio-fields" aria-label="Preview recipient journey">
    <h3>Preview recipient journey</h3>
    <div className="studio-inline">
      <label>Prepared campaign<select value={id ?? ''} onChange={(e) => { setId(Number(e.target.value) || undefined); setPreview(undefined) }}>
        <option value="">Choose a campaign</option>{campaigns.value?.filter((item) => item.preparedCount > 0).map((item) =>
          <option key={item.id} value={item.id}>{item.name}</option>)}</select></label>
      <label>Recipient position<input type="number" min={1} max={50000} value={position} onChange={(e) => { setPosition(Number(e.target.value)); setPreview(undefined) }} /></label>
      <button type="button" className="data-button" disabled={!id || !revision || position < 1 || !valid} onClick={() => void check()}>Validate and preview steps</button>
    </div>
    {(error || campaign.error) && <p className="studio-error" role="alert">{error || campaign.error}</p>}
    {step && <><div className="studio-segmented" role="group" aria-label="Journey steps">{preview?.map((item, index) =>
      <button type="button" key={item.ordinal} aria-pressed={active === index} onClick={() => setActive(index)}>
        {index ? 'Follow-up ' + index : 'Initial message'}</button>)}</div>
      {step.ordinal > 0 && <p className="data-muted">{step.days} {step.unit} day(s) after the previous acceptance, subject to the campaign’s sending window.</p>}
      <Preview key={step.ordinal} rendered={step.content} label="Journey message preview" />
      {step.attachments.length > 0 && <p className="data-muted">Attachments {step.attachments.map((item) => item.displayName).join(', ')}</p>}</>}
  </section>
}

function EnrollmentTable({ sequenceId }: { sequenceId: number }) {
  const [after, setAfter] = useState([0])
  const [search, setSearch] = useState('')
  const [selected, setSelected] = useState<number>()
  const cursor = after.at(-1)
  const load = useCallback(() => call<Enrollment[]>('sequence_enrollments', {
    input: { sequenceId, after: cursor, search, initialJobId: null },
  }), [sequenceId, cursor, search])
  const list = useLive(JSON.stringify([sequenceId, cursor, search]), load, 2000)
  const entry = list.value?.find((row) => row.id === selected)
  const countReader = useCallback(() => call<Record<string, number>>('sequence_counts', { sequenceId }), [sequenceId])
  const counts = useLive(String(sequenceId), countReader, 3000)
  const names = ['pending_initial', 'active', 'waiting', 'follow_up_due', 'paused', 'review_required', 'replied', 'bounced', 'opted_out', 'completed', 'cancelled']
  return <section className="studio-workspace" aria-label="Sequence enrollments">
    {counts.value && <dl className="studio-counts">{names.map((state) =>
      <div key={state}><dt>{readable(state)}</dt><dd>{counts.value?.[state] ?? 0}</dd></div>)}</dl>}
    <div className="data-toolbar"><label className="data-search data-grow"><input aria-label="Search enrolled recipients" value={search}
      onChange={(event) => { setSearch(event.target.value); setAfter([0]); setSelected(undefined) }} placeholder="Search enrolled recipients" /></label></div>
    {list.error && <p className="studio-error" role="alert">{list.error}</p>}
    <div className="studio-table-scroll panel"><table className="data-table"><thead><tr>
      <th>Recipient</th><th>Campaign</th><th>State</th><th>Next follow-up</th><th>Reason</th>
    </tr></thead><tbody>{list.value?.slice(0, 50).map((row) => <tr key={row.id}>
      <td><button type="button" className="data-link" onClick={() => setSelected(row.id)}>{row.email}</button></td>
      <td>{row.campaignName}</td><td>{readable(row.state)}</td><td>{row.dueMs ? dateTime(row.dueMs) : '—'}</td><td>{readable(row.reason)}</td>
    </tr>)}
    {list.value?.length === 0 && <tr><td colSpan={5}>No matching enrollments.</td></tr>}</tbody></table></div>
    {(after.length > 1 || (list.value?.length ?? 0) > 50) && <div className="studio-actions">
      <button className="data-button" type="button" disabled={after.length === 1} onClick={() => setAfter(after.slice(0, -1))}>Previous recipients</button>
      <button className="data-button" type="button" disabled={(list.value?.length ?? 0) <= 50}
        onClick={() => setAfter([...after, list.value?.[49]?.id ?? 0])}>Next recipients</button>
    </div>}
    {entry && <section className="panel studio-pane"><h3>{entry.email}</h3>
      <EnrollmentControls entry={entry} updated={list.refresh} key={entry.id} showTimeline /></section>}
  </section>
}

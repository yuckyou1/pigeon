import { useState } from 'react'
import { ArrowLeft, CalendarClock, ChevronLeft, ChevronRight, ListChecks, Plus } from 'lucide-react'
import { call, message } from '../data'
import { emptyCatalog, type Catalog, type Label } from '../contacts-model'
import { Delivery } from '../delivery/Delivery'
import { useOperationsPreferences } from '../operations/Common'
import { pageLink, routeQuery } from '../routes'
import { Composer, ContactPicker, IssueList, Preview } from './Composer'
import { inlineDigests, reconcileInlineImages } from './emailContent'
import { commandList, useDraft, useQuery } from './hooks'
import { Attachments, DeleteConfirmation, LibraryToolbar, Pager } from './Shared'
import { dateTime, defaultRate, describeIssue, displayBytes, newCampaign, saveCampaign, toTags,
  type Account, type Action, type Asset, type Audience, type AudiencePage, type Campaign, type CampaignSummary, type Content,
  type Counts, type Draft, type MessagePreview, type Mode, type Prepared, type Rate, type Recipient, type Signature,
  type TemplateRecord, type TemplateSummary, type TemplateVersion, type Validation, type Variable } from './model'

const steps = ['Details', 'Audience', 'Content', 'Sending settings', 'Preview and validate', 'Prepare']

export function Campaigns() {
  const [active, setActive] = useState<Campaign>()
  const [search, setSearch] = useState('')
  const [archived, setArchived] = useState(false)
  const [offset, setOffset] = useState(0)
  const [working, setWorking] = useState(false)
  const [error, setError] = useState('')
  const [linkedId, setLinkedId] = useState(() => Number(routeQuery().get('id')) || undefined)
  const jump = useQuery(() => linkedId ? call<Campaign>('campaign_detail', { id: linkedId }) : Promise.resolve(undefined), [linkedId])
  const settings = useOperationsPreferences()
  const list = useQuery(() => commandList<CampaignSummary>('campaigns_list', search, archived, offset), [search, archived, offset], 130)
  const rows = list.value ?? []
  async function open(id?: number) {
    setWorking(true); setError('')
    try {
      const draft = newCampaign()
      const defaults = settings.value
      if (defaults?.timezone) {
        draft.content.schedule.timezone = defaults.timezone
        draft.content.schedule.rate = { daily: defaults.sendingDaily, hourly: defaults.sendingHourly, intervalSeconds: defaults.sendingInterval }
      }
      setActive(id ? await call<Campaign>('campaign_detail', { id }) : await saveCampaign(draft))
    }
    catch (failure) { setError(message(failure)) }
    finally { setWorking(false) }
  }
  const current = active ?? jump.value
  if (current) return <CampaignEditor key={current.id} initial={current} onOpen={setActive}
    onClose={() => { setActive(undefined); setLinkedId(undefined); list.refresh(); if (linkedId) window.location.hash = pageLink('campaigns') }} />
  return <div className="studio-workspace">
    <LibraryToolbar label="campaigns" search={search} archived={archived} setSearch={(v) => { setSearch(v); setOffset(0) }}
      setArchived={(v) => { setArchived(v); setOffset(0) }}>
      <button type="button" className="data-button data-primary" disabled={working} onClick={() => void open()}><Plus size={15} /> New campaign</button>
    </LibraryToolbar>
    {(error || list.error || jump.error) && <p role="alert" className="studio-error">{error || list.error || jump.error}</p>}
    {rows.length ? <div className="panel studio-table-scroll"><table className="data-table">
      <thead><tr><th>Campaign</th><th>Status</th><th>Progress</th><th>Updated</th></tr></thead>
      <tbody>{rows.map((row) => <tr key={row.id}>
        <td><button className="data-link" type="button" onClick={() => void open(row.id)}>{row.name}</button></td>
        <td><span className={'studio-state ' + (row.state === 'Prepared' || row.state === 'Ready for preparation' ? 'studio-ready' : '')}>{row.state}</span></td>
        <td>{row.state === 'Prepared' ? row.preparedCount + ' prepared' : steps[row.step - 1]}</td><td>{dateTime(row.updatedAtMs)}</td>
      </tr>)}</tbody>
    </table></div> : <div className="studio-empty panel">
      <ListChecks size={23} aria-hidden="true" /><h2>{search || archived ? 'No matching campaigns' : 'Prepare a campaign'}</h2>
      <p>{search || archived ? 'Change the search or status to see more campaigns.' : 'Select a sender and audience, then validate and freeze the messages for review.'}</p>
    </div>}
    {(offset > 0 || rows.length === 100) && <Pager label="Campaign pages" pageSize={100} offset={offset} more={rows.length === 100} setOffset={setOffset} />}
  </div>
}

function CampaignEditor({ initial, onClose, onOpen }: { initial: Campaign; onClose: () => void; onOpen: (record: Campaign) => void }) {
  const session = useDraft<Draft, Campaign>(initial, saveCampaign)
  const { draft, record } = session
  const [error, setError] = useState('')
  const [working, setWorking] = useState(false)
  const [assetCache, setAssetCache] = useState<Asset[]>([])
  const deliveryLink = routeQuery().get('view') === 'delivery'
  const [historyId, setHistoryId] = useState<number | null>(initial.editable && !deliveryLink ? null : initial.revisions[0]?.id ?? null)
  const [deliveryOpen, setDeliveryOpen] = useState(deliveryLink)
  const [tagText, setTagText] = useState(initial.draft.content.tags.join(', '))
  const [position, setPosition] = useState(0)
  const [deliberate, setDeliberate] = useState(false)
  const variables = useQuery(() => call<Variable[]>('studio_variables'), [])
  const accounts = useQuery(() => call<{ accounts: Account[] }>('accounts_list'), [])
  const signatures = useQuery(() => call<Signature[]>('signatures_list'), [])
  const catalog = useQuery(() => call<Catalog>('contact_catalog'), [])
  const chosenAccount = accounts.value?.accounts.find((account) => account.id === draft.content.accountId)
  const readOnly = record.archived || !record.editable
  const step = draft.step
  const draftDirty = session.status !== 'Draft saved'
  const validation = draftDirty ? null : record.validation
  const updateContent = (partial: Partial<Content>) => session.edit({ ...draft, content: { ...draft.content, ...partial } })

  async function validate(stepOverride?: number) {
    setWorking(true); setError(''); setDeliberate(false)
    if (stepOverride !== undefined && stepOverride !== draft.step) session.edit({ ...draft, step: stepOverride })
    try {
      const saved = await session.save()
      const results = await call<Validation>('campaign_validate', { id: saved.id, expected: saved.revision })
      session.adopt({ ...saved, validation: results })
      setPosition(0)
    } catch (failure) { setError(message(failure)) }
    finally { setWorking(false) }
  }

  function go(next: number) {
    if (next === 6 && validation?.ready) { void validate(6); return }
    setError(''); setDeliberate(false); setPosition(0)
    session.edit({ ...draft, step: next })
  }

  async function perform(action: Action | 'close' | 'prepare' | 'new_revision') {
    setWorking(true); setError('')
    try {
      const saved = await session.save()
      if (action === 'close') { onClose(); return }
      if (action === 'new_revision') {
        session.adopt(await call<Campaign>('campaign_new_draft', { id: saved.id, expected: saved.revision }))
        setHistoryId(null); setDeliberate(false)
        setDeliveryOpen(false)
      } else if (action === 'prepare') {
        if (!saved.validation?.ready || !deliberate) return
        const result = await call<Prepared>('campaign_finalize', { id: saved.id, expected: saved.revision, digest: saved.validation.digest })
        session.adopt(await call<Campaign>('campaign_detail', { id: saved.id }))
        setHistoryId(result.id); setPosition(0); setDeliberate(false)
      } else {
        const next = await call<Campaign | null>('campaign_action', { id: saved.id, expected: saved.revision, action })
        if (next) onOpen(next)
        else onClose()
      }
    } catch (failure) {
      setError(failure === 'preview_required' ? 'Campaign inputs changed. Run validation again before preparing.' : message(failure))
      setDeliberate(false)
    } finally { setWorking(false) }
  }

  const history = record.revisions.find((entry) => entry.id === historyId)
  return <div className="studio-workspace">
    <div className="studio-bar">
      <button className="data-button" type="button" disabled={working} onClick={() => void perform('close')}><ArrowLeft size={14} /> Campaign library</button>
      <span className="studio-save data-muted" role="status">{record.archived ? 'Archived' : readOnly ? 'Prepared' : session.status}</span>
      <div className="studio-actions">
        <button className="data-button" type="button" disabled={working} onClick={() => void perform('duplicate')}>Duplicate</button>
        <button className="data-button" type="button" disabled={working}
          onClick={() => void perform(record.archived ? 'unarchive' : 'archive')}>{record.archived ? 'Unarchive' : 'Archive'}</button>
        {!record.revisions.length && <DeleteConfirmation noun="draft" onDelete={() => { if (!working) void perform('delete') }} />}
        {!record.archived && !record.editable && <button className="data-button data-primary" type="button" disabled={working}
          onClick={() => void perform('new_revision')}>Create new draft revision</button>}
      </div>
    </div>
    {(error || session.error) && <p className="studio-error" role="alert">{error || session.error}</p>}
    {!!record.revisions.length && <div className="studio-bar studio-fields">
      <strong>{record.draft.name}</strong>
      <label>Revision history<select value={historyId ?? ''} onChange={(event) => { setHistoryId(Number(event.target.value) || null); setPosition(0) }}>
        <option value="">{record.editable ? 'Current draft' : 'Choose prepared revision'}</option>
        {record.revisions.map((entry) => <option key={entry.id} value={entry.id}>Revision {entry.version} · {dateTime(entry.preparedAtMs)}</option>)}
      </select></label>
      {history && <div className="studio-segmented" role="group" aria-label="Prepared revision section">
        <button type="button" aria-pressed={!deliveryOpen} onClick={() => setDeliveryOpen(false)}>Prepared content</button>
        <button type="button" aria-pressed={deliveryOpen} onClick={() => setDeliveryOpen(true)}>Delivery</button>
        <a className="data-link" href={pageLink('overview', { view: 'analytics', campaign: record.id })}>Campaign analytics</a>
      </div>}
    </div>}
    {history ? (deliveryOpen ? <Delivery key={history.id} campaignId={record.id} revisionId={history.id} archived={record.archived} />
      : <PreparedPanel key={history.id} id={record.id} revisionId={history.id} />)
      : record.editable ? <>
        <nav aria-label="Campaign steps"><ol className="studio-steps">
          {steps.map((label, index) => <li key={label}><button type="button" disabled={readOnly || working}
            aria-current={step === index + 1 ? 'step' : undefined} onClick={() => go(index + 1)}>
            <span>{index + 1}</span>{label}</button></li>)}
        </ol></nav>
        <fieldset className="studio-step-panel panel" disabled={readOnly || working}>
          <legend>{steps[step - 1]}</legend>
          {step === 1 && <div className="studio-fields studio-detail-form">
            <label>Campaign name<input value={draft.name} maxLength={128} onChange={(e) => session.edit({ ...draft, name: e.target.value })} /></label>
            <label>Internal description<textarea rows={3} value={draft.content.description} maxLength={4096}
              onChange={(e) => updateContent({ description: e.target.value })} /></label>
            <label>Internal tags<input value={tagText} maxLength={360} placeholder="Separate with commas" onChange={(e) => {
              setTagText(e.target.value); updateContent({ tags: toTags(e.target.value) })
            }} /></label>
            <label>Sender account<select value={draft.content.accountId ?? ''} onChange={(e) =>
              updateContent({ accountId: Number(e.target.value) || null, signatureMode: 'inherit', signatureId: null })}>
              <option value="">Choose a sender</option>
              {accounts.value?.accounts.map((account) => <option key={account.id} value={account.id}>{account.displayName} · {account.senderEmail}</option>)}
            </select></label>
            {!accounts.value?.accounts.length && <p className="data-muted">Configure a sender in <a className="data-link" href="#/email-accounts">Email Accounts</a>.</p>}
            {chosenAccount && <div className="studio-account-note">
              <strong>{chosenAccount.senderName || chosenAccount.displayName} &lt;{chosenAccount.senderEmail}&gt;</strong>
              <span>Connection status · {chosenAccount.smtp.health}. {chosenAccount.smtp.lastVerifiedAtMs
                ? 'Last successful test ' + dateTime(chosenAccount.smtp.lastVerifiedAtMs) + '.'
                : 'No successful connection test recorded.'}</span>
            </div>}
            <label>Reply-to<select value={draft.content.replyMode} onChange={(e) => updateContent({ replyMode: e.target.value as Mode })}>
              <option value="inherit">Use account settings</option><option value="none">Omit reply-to</option>
              <option value="override">Use a campaign reply address</option>
            </select></label>
            {draft.content.replyMode === 'override' && <label>Reply-to address<input value={draft.content.replyTo}
              onChange={(e) => updateContent({ replyTo: e.target.value })} maxLength={254} /></label>}
          </div>}
          {step === 2 && <AudienceStep input={draft.audience} catalog={catalog.value ?? emptyCatalog}
            onChange={(audience) => session.edit({ ...draft, audience })} />}
          {step === 3 && <ContentStep draft={draft} assets={[...record.assets, ...assetCache]} variables={variables.value ?? []}
            signatures={(signatures.value ?? []).filter((item) => item.accountId === draft.content.accountId)}
            onChange={session.edit} onAssets={setAssetCache} />}
          {step === 4 && <ScheduleStep content={draft.content} onChange={updateContent} />}
          {step === 5 && <div className="studio-workspace">
            <div className="studio-bar"><button className="data-button data-primary" type="button" onClick={() => void validate()}>
              {working ? 'Validating…' : 'Run validation'}</button>
              <span className="data-muted">Checks every selected recipient and managed attachment.</span></div>
            {validation && <ValidationPanel trial={validation} />}
            <div className="studio-split">
              <section className="studio-pane panel">
                {validation ? <ValidationRecipients id={record.id} revision={record.revision} onPick={setPosition} />
                  : <p className="data-muted">Run preflight to inspect eligible and excluded recipients.</p>}
              </section>
              {validation && validation.counts.unique > 0 && <RecipientPreview id={record.id} position={position} setPosition={setPosition}
                variables={variables.value ?? []} references={draft.attachments} />}
            </div>
          </div>}
          {step === 6 && <div className="studio-workspace">
            {validation ? <ValidationPanel trial={validation} /> : <p className="data-muted">Run preflight before preparing the current revision.</p>}
            <div className="studio-inline"><button className="data-button" type="button" onClick={() => void validate()}>Run validation</button>
              <span className="data-muted">Preparation freezes the content and audience locally.</span></div>
            <label className="studio-check"><input type="checkbox" disabled={!validation?.ready} checked={deliberate}
              onChange={(e) => setDeliberate(e.target.checked)} /> Confirm this audience and message revision</label>
            <button className="data-button data-primary studio-fit" type="button" disabled={!validation?.ready || !deliberate}
              onClick={() => void perform('prepare')}>{working ? 'Preparing…' : 'Prepare campaign'}</button>
          </div>}
        </fieldset>
        <div className="studio-bar">
          <button className="data-button" type="button" disabled={step === 1 || working || readOnly} onClick={() => go(step - 1)}><ChevronLeft size={14} /> Previous step</button>
          {step < 6 && <button className="data-button" type="button" disabled={working || readOnly} onClick={() => go(step + 1)}>
            {step === 5 ? 'Review preparation' : 'Next step'} <ChevronRight size={14} /></button>}
        </div>
      </> : <p className="data-muted">Choose a revision to inspect the prepared campaign.</p>}
  </div>
}

function CountsView({ counts }: { counts: Counts }) {
  return <dl className="studio-counts">
    {([['Selections', counts.selected], ['Unique', counts.unique], ['Duplicates', counts.duplicates], ['Suppressed', counts.suppressed],
      ['Invalid', counts.invalid], ['Excluded', counts.excluded], ['Eligible', counts.eligible]] as const).map(([label, value]) =>
      <div key={label}><dt>{label}</dt><dd>{value.toLocaleString()}</dd></div>)}
  </dl>
}

function Checklist({ label, options, selected, onChange }: { label: string; options: Label[]; selected: number[]; onChange: (values: number[]) => void }) {
  return <fieldset className="studio-checklist"><legend>{label}</legend>
    {!options.length && <p className="data-muted">No {label.toLowerCase()} in Contacts.</p>}
    {options.map((item) => <label className="studio-check" key={item.id}><input type="checkbox" checked={selected.includes(item.id)}
      onChange={(e) => onChange(e.target.checked ? [...selected, item.id] : selected.filter((id) => id !== item.id))} />
      <span>{item.label}</span><span className="data-muted">({item.count})</span></label>)}
    {selected.filter((id) => !options.some((row) => row.id === id)).map((id) => <button type="button" className="data-button"
      key={id} onClick={() => onChange(selected.filter((value) => value !== id))}>Remove unavailable selection #{id}</button>)}
  </fieldset>
}

function AudienceStep({ input, catalog, onChange }: { input: Audience; catalog: Catalog; onChange: (values: Audience) => void }) {
  const [contact, setContact] = useState<number | null>(null)
  const [offset, setOffset] = useState(0)
  const page = useQuery(() => call<AudiencePage>('campaign_audience', { input, offset }), [input, offset], 250)
  function update(values: Partial<Audience>) { onChange({ ...input, ...values }); setOffset(0) }
  const recipients = page.value?.recipients ?? []
  function toggle(id: number) {
    update({ exclusions: input.exclusions.includes(id) ? input.exclusions.filter((value) => value !== id) : [...input.exclusions, id] })
  }
  return <div className="studio-workspace">
    <div className="studio-audience-grid">
      <Checklist label="Contact lists" options={catalog.lists} selected={input.lists} onChange={(lists) => update({ lists })} />
      <Checklist label="Tags" options={catalog.tags} selected={input.tags} onChange={(tags) => update({ tags })} />
      <div className="studio-fields">
        <label>Contact filter<input value={input.search} maxLength={128} placeholder="Name, email, organization or job title"
          onChange={(e) => update({ search: e.target.value })} /></label>
        <label>Organization contains<input value={input.organization} maxLength={128} onChange={(e) => update({ organization: e.target.value })} /></label>
        <label>Location contains<input value={input.location} maxLength={128} onChange={(e) => update({ location: e.target.value })} /></label>
      </div>
    </div>
    <ContactPicker label="Individual contact" value={contact} onChange={setContact} />
    <div className="studio-inline">
      <button type="button" className="data-button" disabled={contact === null || input.contacts.includes(contact)}
        onClick={() => { if (contact !== null) update({ contacts: [...input.contacts, contact] }) }}>Add contact</button>
      <button type="button" className="data-button" disabled={contact === null}
        onClick={() => { if (contact !== null) toggle(contact) }}>
        {contact !== null && input.exclusions.includes(contact) ? 'Remove exclusion' : 'Exclude contact'}</button>
      <span className="data-muted">{input.contacts.length} individual selections · {input.exclusions.length} exclusions</span>
    </div>
    {input.contacts.length > 0 && <details className="studio-disclosure"><summary>Manage individual selections</summary>
      {input.contacts.slice(0, 50).map((id) => <div className="studio-history" key={id}>
        <span>{recipients.find((r) => r.contactId === id)?.email ?? 'Contact #' + id}</span>
        <button className="data-button" type="button" onClick={() => update({ contacts: input.contacts.filter((value) => value !== id) })}>Remove selection</button>
      </div>)}
    </details>}
    {input.exclusions.length > 0 && <details className="studio-disclosure"><summary>Manage exclusions</summary>
      {input.exclusions.slice(0, 50).map((id) => <div className="studio-history" key={id}>
        <span>{recipients.find((r) => r.contactId === id)?.email ?? 'Contact #' + id}</span>
        <button className="data-button" type="button" onClick={() => toggle(id)}>Remove exclusion</button>
      </div>)}
    </details>}
    {page.error && <p className="studio-error" role="alert">{page.error}</p>}
    {page.value && <><CountsView counts={page.value.counts} /><IssueList items={page.value.issues} />
      <RecipientRows recipients={recipients} onExclude={toggle} />
      {page.value.counts.unique > 50 && <Pager label="Audience pages" offset={offset} pageSize={50}
        more={offset + 50 < page.value.counts.unique} setOffset={setOffset} />}
    </>}
  </div>
}

function ContentStep({ draft, assets, variables, signatures, onChange, onAssets }: {
  draft: Draft; assets: Asset[]; variables: Variable[]; signatures: Signature[]
  onChange: (draft: Draft) => void; onAssets: (assets: Asset[]) => void
}) {
  const [templateId, setTemplateId] = useState('')
  const [versionId, setVersionId] = useState('')
  const [error, setError] = useState('')
  const [loading, setLoading] = useState(false)
  const library = useQuery(() => commandList<TemplateSummary>('templates_list', '', false, 0), [])
  const template = useQuery(() => templateId ? call<TemplateRecord>('template_detail', { id: Number(templateId) }) : Promise.resolve(undefined), [templateId])
  async function selectVersion() {
    if (!versionId) return
    setLoading(true); setError('')
    try {
      const version = await call<TemplateVersion>('template_version', { id: Number(versionId) })
      onAssets(version.assets)
      onChange({ ...draft, templateVersionId: version.id, attachments: version.attachments,
        content: { ...draft.content, source: version.source, signatureMode: 'inherit', signatureId: null } })
    } catch (failure) { setError(message(failure)) }
    finally { setLoading(false) }
  }
  return <div className="studio-split">
    <div className="studio-fields studio-pane">
      <Composer source={draft.content.source} variables={variables} attachmentCount={draft.attachments.length}
        onChange={(source, image, asset) => {
          const known = [...assets, ...(asset ? [asset] : [])]
          if (asset) onAssets(known)
          const attachments = reconcileInlineImages(draft.content.source.body.rich, source.body.rich, draft.attachments, known, image)
          onChange({ ...draft, attachments, content: { ...draft.content, source } })
        }} />
    </div>
    <aside className="studio-pane studio-fields" aria-label="Campaign content settings">
      <h3>Reusable template</h3>
      <label>Template<select value={templateId} onChange={(e) => { setTemplateId(e.target.value); setVersionId('') }}>
        <option value="">Choose a template</option>
        {(library.value ?? []).filter((item) => item.latestVersion).map((item) => <option key={item.id} value={item.id}>{item.name}</option>)}
      </select></label>
      <label>Template version<select value={versionId} onChange={(e) => setVersionId(e.target.value)}>
        <option value="">Choose a version</option>
        {template.value?.id === Number(templateId) && template.value?.versions.map((version) =>
          <option key={version.id} value={version.id}>Version {version.version}</option>)}
      </select></label>
      <div className="studio-inline"><button className="data-button" type="button" disabled={!versionId || loading}
        onClick={() => void selectVersion()}>Use template version</button>
        {draft.templateVersionId !== null && <button className="data-button" type="button"
          onClick={() => onChange({ ...draft, templateVersionId: null })}>Detach template reference</button>}</div>
      {draft.templateVersionId !== null && <p className="data-muted">This draft contains a copied template version.</p>}
      {!draft.templateVersionId && <p className="data-muted">Compose here or start with a saved template version.</p>}
      <label>Signature setting<select value={draft.content.signatureMode} onChange={(e) => onChange({ ...draft,
        content: { ...draft.content, signatureMode: e.target.value as Mode, signatureId: null },
      })}><option value="inherit">Use template or account default</option><option value="none">No signature</option>
        <option value="override">Choose a campaign signature</option></select></label>
      {draft.content.signatureMode === 'override' && <label>Campaign signature<select value={draft.content.signatureId ?? ''}
        onChange={(e) => onChange({ ...draft, content: { ...draft.content, signatureId: Number(e.target.value) || null } })}>
        <option value="">Choose a signature</option>{signatures.map((item) => <option key={item.id} value={item.id ?? ''}>{item.name}</option>)}
      </select></label>}
      <Attachments entries={draft.attachments} assets={assets} inlineImages={inlineDigests(draft.content.source.body.rich)} onChange={(attachments, items) => {
        onAssets(items); onChange({ ...draft, attachments })
      }} />
      {(error || template.error || library.error) && <p className="studio-error" role="alert">{error || template.error || library.error}</p>}
    </aside>
  </div>
}

const weekdays = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']

function RateFields({ rate, onChange, scope }: { rate: Rate; onChange: (rate: Rate) => void; scope: string }) {
  return <div className="studio-fields studio-rate-grid">
    <label>{scope} daily limit<input type="number" value={rate.daily} min="1" max="1000"
      onChange={(e) => onChange({ ...rate, daily: e.target.valueAsNumber || 0 })} /></label>
    <label>{scope} hourly limit<input type="number" value={rate.hourly} min="1" max="1000"
      onChange={(e) => onChange({ ...rate, hourly: e.target.valueAsNumber || 0 })} /></label>
    <label>{scope} minimum interval (seconds)<input type="number" value={rate.intervalSeconds} min="15" max="86400"
      onChange={(e) => onChange({ ...rate, intervalSeconds: e.target.valueAsNumber || 0 })} /></label>
  </div>
}

function AccountLimits({ id }: { id: number }) {
  const result = useQuery(() => call<Rate>('campaign_account_rate', { accountId: id }), [id])
  return <details className="studio-disclosure"><summary>Sender account limits</summary>
    {result.value && <AccountLimitForm key={id} id={id} initial={result.value} />}
    {result.error && <p className="studio-error" role="alert">{result.error}</p>}
  </details>
}

function AccountLimitForm({ id, initial }: { id: number; initial: Rate }) {
  const [rate, setRate] = useState(initial)
  const [note, setNote] = useState('')
  const [error, setError] = useState('')
  const [pending, setPending] = useState(false)
  async function save() {
    setPending(true); setNote(''); setError('')
    try { await call('campaign_account_rate', { accountId: id, input: rate }); setNote('Account limits saved.') }
    catch (failure) { setError(message(failure)) }
    finally { setPending(false) }
  }
  return <div className="studio-workspace"><RateFields scope="Account" rate={rate} onChange={setRate} />
    <button type="button" className="data-button studio-fit" disabled={pending} onClick={() => void save()}>Save account limits</button>
    {note && <p className="data-muted" role="status">{note}</p>}{error && <p className="studio-error" role="alert">{error}</p>}</div>
}

function ScheduleStep({ content, onChange }: { content: Content; onChange: (content: Partial<Content>) => void }) {
  const config = content.schedule
  const update = (values: Partial<Content['schedule']>) => onChange({ schedule: { ...config, ...values } })
  return <div className="studio-workspace">
    <p className="data-muted">These limits control how many individual emails Pigeon can submit and how far apart they go. Provider limits can be stricter. When Windows sleeps or Pigeon closes, submission pauses.</p>
    <RateFields scope="Campaign" rate={config.rate ?? defaultRate} onChange={(rate) => update({ rate })} />
    <fieldset className="studio-weekdays"><legend>Allowed days</legend>
      {weekdays.map((day, index) => <label key={day} className="studio-check">
        <input type="checkbox" checked={config.days.includes(index + 1)} onChange={(e) => update({
          days: e.target.checked ? [...config.days, index + 1] : config.days.filter((value) => value !== index + 1),
        })} />{day}</label>)}
    </fieldset>
    <div className="studio-fields studio-rate-grid">
      <label>Business hours start<input type="time" value={config.opens} onChange={(e) => update({ opens: e.target.value })} /></label>
      <label>Business hours end<input type="time" value={config.closes} onChange={(e) => update({ closes: e.target.value })} /></label>
      <label>Campaign timezone<input value={config.timezone} maxLength={128} placeholder="Asia/Kathmandu"
        onChange={(e) => update({ timezone: e.target.value })} /></label>
      <label>Scheduled start (optional)<input type="datetime-local" value={config.startLocal}
        onChange={(e) => update({ startLocal: e.target.value })} /></label>
    </div>
    {content.accountId !== null && <AccountLimits key={content.accountId} id={content.accountId} />}
  </div>
}

function RecipientRows({ recipients, onPick, onExclude }: {
  recipients: Recipient[]; onPick?: (position: number) => void; onExclude?: (id: number) => void
}) {
  if (!recipients.length) return <p className="data-muted">No recipients in this view.</p>
  return <div className="studio-table-scroll"><table className="data-table">
    <thead><tr><th>Recipient</th><th>Eligibility</th>{onExclude && <th>Selection</th>}</tr></thead>
    <tbody>{recipients.map((item) => <tr key={item.position}>
      <td>{onPick ? <button type="button" className="data-link" onClick={() => onPick(item.position)}>{item.email}</button> : item.email}
        {item.organization && <small className="studio-table-meta">{item.organization}</small>}</td>
      <td>{item.eligible ? 'Eligible' : item.reasons.map((issue) => describeIssue(issue)).join(', ')}
        {item.selections > 1 && <small className="studio-table-meta">Selected {item.selections} times</small>}
        {item.messageIssues.length > 0 && <IssueList items={item.messageIssues} />}</td>
      {onExclude && <td><button className="data-button" type="button" onClick={() => onExclude(item.contactId)}>
        {item.reasons.some((reason) => reason.code === 'explicit_exclusion') ? 'Undo exclusion' : 'Exclude'}</button></td>}
    </tr>)}</tbody>
  </table></div>
}

function ValidationPanel({ trial }: { trial: Validation }) {
  return <section className="studio-validation" aria-label="Preflight results">
    <div className="studio-pane-heading"><h3>{trial.ready ? 'Ready for preparation' : 'Needs attention'}</h3>
      <span className="data-muted">Checked {dateTime(trial.validatedAtMs)}</span></div>
    <CountsView counts={trial.counts} />
    <IssueList items={trial.errors} /><IssueList items={trial.warnings} warning />
    {Object.entries(trial.recipientErrorCounts).length > 0 && <ul className="studio-issues studio-error">
      {Object.entries(trial.recipientErrorCounts).map(([code, count]) => <li key={code}>{describeIssue({ code })} ({count})</li>)}
    </ul>}
    <p className="data-muted">Largest estimated MIME message {displayBytes(trial.maximumMessageBytes)} · limit {displayBytes(trial.messageLimitBytes)}</p>
  </section>
}

function ValidationRecipients({ id, revision, onPick }: { id: number; revision: number; onPick: (position: number) => void }) {
  const [issuesOnly, setIssuesOnly] = useState(false)
  const [offset, setOffset] = useState(0)
  const page = useQuery(() => call<Recipient[]>('campaign_validation_page', { id, expected: revision, offset, issuesOnly }), [id, revision, offset, issuesOnly])
  return <div className="studio-workspace">
    <label className="studio-check"><input type="checkbox" checked={issuesOnly}
      onChange={(e) => { setIssuesOnly(e.target.checked); setOffset(0) }} /> Show recipients with issues</label>
    {page.error && <p role="alert" className="studio-error">{page.error}</p>}
    <RecipientRows recipients={page.value ?? []} onPick={onPick} />
    {(offset > 0 || page.value?.length === 50) && <Pager label="Validation pages" pageSize={50} offset={offset}
      more={page.value?.length === 50} setOffset={setOffset} />}
  </div>
}

function RecipientPreview({ id, revisionId, position, setPosition, variables, references }: {
  id: number; revisionId?: number; position: number; setPosition: (position: number) => void
  variables?: Variable[]; references: Draft['attachments']
}) {
  const preview = useQuery(() => call<MessagePreview>('campaign_preview', { id, position, revisionId }), [id, position, revisionId])
  const item = preview.value
  return <section className="studio-pane panel" aria-label="Campaign message">
    <div className="studio-bar">
      <button className="data-button" type="button" disabled={position <= 0} onClick={() => setPosition(position - 1)}>Previous recipient</button>
      <span className="data-muted">{item ? position + 1 + ' / ' + item.total : 'Recipient preview'}</span>
      <button className="data-button" type="button" disabled={!item || position + 1 >= item.total} onClick={() => setPosition(position + 1)}>Next recipient</button>
    </div>
    {item && <div className="studio-recipient-header">
      <p><strong>Eligibility</strong> {item.recipient.eligible ? 'Eligible' : item.recipient.reasons.map((issue) => describeIssue(issue)).join(', ')}</p>
    </div>}
    <Preview rendered={item?.rendered} error={preview.error} variables={variables} attachments={references} assets={item?.assets}
      envelope={item && { from: item.sender ? [item.sender.name, item.sender.email].filter(Boolean).join(' · ') : 'Choose a sender',
        to: item.recipient.email, replyTo: item.sender?.replyTo, signature: item.signature, estimatedBytes: item.recipient.estimatedBytes }} />
    {item && <IssueList items={item.recipient.messageIssues.filter((issue) => issue.code === 'message_too_large')} />}
  </section>
}

function PreparedPanel({ id, revisionId }: { id: number; revisionId: number }) {
  const result = useQuery(() => call<Prepared>('campaign_prepared', { id, revisionId }), [id, revisionId])
  const [position, setPosition] = useState(0)
  if (result.error) return <p role="alert" className="studio-error">{result.error}</p>
  if (!result.value) return <p role="status">Opening prepared revision…</p>
  const { frozen, validation, version, preparedAtMs } = result.value
  const schedule = frozen.draft.content.schedule
  return <div className="studio-split">
    <section className="studio-pane panel" aria-label="Prepared revision details">
      <div className="studio-pane-heading"><h2>Prepared revision {version}</h2><span className="data-muted">{dateTime(preparedAtMs)}</span></div>
      <p>{frozen.draft.content.description}</p>
      <ValidationPanel trial={validation} />
      <div className="studio-schedule-note"><CalendarClock size={17} aria-hidden="true" />
        <div><strong>{schedule.timezone} · {schedule.opens}–{schedule.closes}</strong>
          <p>{schedule.days.map((day) => weekdays[day - 1]).join(', ')}</p>
          <p>{frozen.effectiveRate.daily} per day · {frozen.effectiveRate.hourly} per hour · {frozen.effectiveRate.intervalSeconds}s minimum interval</p>
          {frozen.scheduledStartMs !== null && <p>Optional start {schedule.startLocal.replace('T', ' ')}</p>}
        </div></div>
    </section>
    <RecipientPreview id={id} revisionId={revisionId} position={position} setPosition={setPosition} references={frozen.draft.attachments} />
  </div>
}

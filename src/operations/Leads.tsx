import { useEffect, useState } from 'react'
import { ArrowLeft, Columns3, List, Plus, Search, SlidersHorizontal } from 'lucide-react'
import { call } from '../data'
import { DataDialog, InlineError } from '../DataDialog'
import { pageLink, routeQuery } from '../routes'
import { readable } from '../delivery/model'
import { useQuery } from '../studio/hooks'
import { AgendaEditor, MeetingEditor } from './Agenda'
import { ChoiceField, OpsPanel, PageNav, useAction, useOperationsOptions, useOperationsPreferences } from './Common'
import { LeadDialog } from './LeadDialog'
import { amount, currencies, leadQuery, stamp, type Column, type Lead, type LeadDetail,
  type LeadPage, type LeadQuery, type Meeting, type Money, type Preferences, type SavedView, type Stage, type Task } from './model'

const pageSize = 40
type RequestedMove = { leads: Lead[]; stage: Stage }

export function Leads() {
  const id = Number(routeQuery().get('id')) || null
  const settings = useOperationsPreferences()
  const options = useOperationsOptions()
  const stages = options.value?.stages ?? []
  const [layout, setLayout] = useState<Preferences['leadView']>()
  const [compact, setCompact] = useState<boolean>()
  const view = layout ?? settings.value?.leadView ?? 'board'
  const dense = compact ?? settings.value?.compactCards ?? true
  const [query, setQuery] = useState<LeadQuery>(leadQuery)
  const [selected, setSelected] = useState<number[]>([])
  const [bulkStage, setBulkStage] = useState<number | null>(null)
  const [dialog, setDialog] = useState<'new' | 'stages' | 'view'>()
  const [pending, setPending] = useState<RequestedMove>()
  const [notice, setNotice] = useState('')
  const [savedView, setSavedView] = useState<number | null>(null)
  const [dragging, setDragging] = useState<Lead>()
  const action = useAction()
  const queryKey = JSON.stringify(query)
  const data = useQuery<Column[] | LeadPage | null>(() => id ? Promise.resolve(null) : view === 'board'
    ? call<Column[]>('ops_board', { input: { ...query, offset: 0 } })
    : call<LeadPage>('ops_leads', { input: query }), [id, view, queryKey], 135)
  const detail = useQuery(() => id ? call<LeadDetail>('ops_lead_detail', { id }) : Promise.resolve(null), [id])
  const views = useQuery(() => call<SavedView[]>('ops_saved_views'), [])
  const table = data.value && !Array.isArray(data.value) ? data.value : undefined
  const board = Array.isArray(data.value) ? data.value : undefined

  function changeQuery(next: Partial<LeadQuery>) {
    setSelected([]); setQuery((old) => ({ ...old, offset: 0, ...next }))
  }
  function storeLayout(next: Partial<Preferences>) {
    const input = settings.value
    if (next.leadView) { setLayout(next.leadView); setSelected([]) }
    if (next.compactCards !== undefined) setCompact(next.compactCards)
    if (input) void action.run(async () => { await call('ops_save_preferences', { input: { ...input, leadView: view, compactCards: dense, ...next } }); settings.refresh() })
  }
  function move(records: Lead[], stage: Stage, confirmed = false) {
    const changed = records.filter((item) => item.stageId !== stage.id)
    if (!changed.length) return
    if (stage.code === 'do_not_contact' && !confirmed) { setPending({ leads: changed, stage }); return }
    return action.run(async () => {
      await call('ops_move_leads', { leads: changed.map(({ id, revision }) => ({ id, revision })), stageId: stage.id })
      setPending(undefined); setSelected([]); setNotice(changed.length === 1 ? 'Moved to ' + stage.name : changed.length + ' leads moved')
      data.refresh(); detail.refresh()
    })
  }
  const close = () => setDialog(undefined)
  const showLead = (lead: Lead) => pageLink('leads', { id: lead.id })

  useEffect(() => {
    function shortcut(event: KeyboardEvent) {
      if (event.altKey && event.key.toLowerCase() === 'n' && !id && !dialog && !pending) {
        event.preventDefault(); setDialog('new')
      }
    }
    window.addEventListener('keydown', shortcut)
    return () => window.removeEventListener('keydown', shortcut)
  }, [id, dialog, pending])

  const moveDialog = pending && <DataDialog title="Mark do not contact" onClose={() => setPending(undefined)}>
    <p>This adds {pending.leads.length === 1 ? pending.leads[0]?.email : pending.leads.length + ' addresses'} to the workspace suppression registry and stops eligible pending outreach. Moving a lead later leaves the suppression in place.</p>
    <InlineError error={action.error} />
    <div className="studio-actions"><button className="data-button" onClick={() => setPending(undefined)}>Cancel</button>
      <button className="data-button data-primary" disabled={action.busy} onClick={() => void move(pending.leads, pending.stage, true)}>Suppress and move</button></div>
  </DataDialog>

  if (id) return <div className="ops-stack">
    <a className="ops-back data-link" href={pageLink('leads')}><ArrowLeft size={15} /> Pipeline</a>
    <InlineError error={detail.error || action.error} />
    {detail.value && <LeadWorkspace result={detail.value} settings={settings.value} stages={stages} campaigns={options.value?.campaigns ?? []}
      change={(stage) => void move([detail.value!.lead], stage)} refresh={detail.refresh} />}
    {moveDialog}
  </div>

  return <div className="ops-stack">
    <div className="ops-toolbar">
      <div className="studio-tabs ops-tabs" role="group" aria-label="Pipeline layout">
        <button type="button" aria-pressed={view === 'board'} onClick={() => storeLayout({ leadView: 'board' })}><Columns3 size={15} /> Board</button>
        <button type="button" aria-pressed={view === 'table'} onClick={() => storeLayout({ leadView: 'table' })}><List size={15} /> Table</button>
      </div>
      <button className="data-button" type="button" onClick={() => setDialog('stages')}><SlidersHorizontal size={15} /> Stages</button>
      <button className="data-button data-primary ops-end" type="button" title="Alt+N" onClick={() => setDialog('new')}><Plus size={16} /> New lead</button>
    </div>
    <div className="ops-filters studio-fields panel">
      <label>Find leads<span className="ops-search"><Search size={15} /><input value={query.search} maxLength={150}
        onChange={(e) => changeQuery({ search: e.target.value })} placeholder="Name, email, or opportunity" /></span></label>
      <ChoiceField label="Stage" choices={stages} value={query.stageId} onChange={(stageId) => changeQuery({ stageId })} empty="All stages" />
      <ChoiceField label="Campaign" choices={options.value?.campaigns ?? []} value={query.campaignId} onChange={(campaignId) => changeQuery({ campaignId })} empty="All campaigns" />
      <label>Lead status<select value={query.reviewRequired ? 'review' : query.suppressed === null ? '' : query.suppressed ? 'suppressed' : 'contactable'}
        onChange={(e) => changeQuery({ reviewRequired: e.target.value === 'review' ? true : null, suppressed: e.target.value === 'suppressed' ? true : e.target.value === 'contactable' ? false : null })}>
        <option value="">All leads</option><option value="review">Needs review</option><option value="suppressed">Suppressed</option><option value="contactable">Contactable</option>
      </select></label>
      <ChoiceField label="Saved view" choices={views.value ?? []} value={savedView} onChange={(value) => {
        setSavedView(value); changeQuery(views.value?.find((item) => item.id === value)?.query ?? leadQuery)
      }} empty="Choose a view" />
      <div className="studio-actions">
        <button className="data-button" type="button" onClick={() => setDialog('view')}>Save view</button>
        {savedView !== null && <button className="data-button" type="button" onClick={() => void action.run(async () => {
          await call('ops_delete_view', { id: savedView }); setSavedView(null); views.refresh()
        })}>Remove saved view</button>}
        {view === 'board' && <label className="studio-check"><input type="checkbox" checked={dense} onChange={(e) => storeLayout({ compactCards: e.target.checked })} /> Compact cards</label>}
      </div>
    </div>
    <InlineError error={action.error || data.error || options.error} />
    <span className="sr-only" aria-live="polite">{notice}</span>
    {board && <div className="ops-board" aria-label="Lead pipeline board" tabIndex={0}>
      {board.map(({ stage, rows, total, values }) => <section key={stage.id} className="ops-lane" aria-label={stage.name}
        onDragOver={(event) => { if (dragging) { event.preventDefault(); event.dataTransfer.dropEffect = 'move' } }}
        onDrop={(event) => { event.preventDefault(); if (dragging) void move([dragging], stage); setDragging(undefined) }}>
        <header><h2>{stage.name}</h2><span>{total.toLocaleString()}</span></header>
        {values.length > 0 && <p className="ops-lane-money" title="Estimated value">{values.map((item) => amount(item.minor, item.currency)).join(' · ')}</p>}
        {rows.length === 0 && <p className="ops-lane-empty data-muted">No leads</p>}
        {rows.map((lead) => <article className="ops-card" key={lead.id} draggable
          onDragStart={(event) => { event.dataTransfer.effectAllowed = 'move'; event.dataTransfer.setData('text/plain', String(lead.id)); setDragging(lead) }}
          onDragEnd={() => setDragging(undefined)}>
          <a className="data-link" href={showLead(lead)}>{lead.title}</a>
          <p>{lead.organization || lead.contact || lead.email}</p>
          {lead.reviewRequired && <span className="ops-flag">Review</span>}
          {lead.suppressed && <span className="ops-flag">Suppressed</span>}
          {!dense && <><p className="data-muted">{lead.email}</p><p className="data-muted">{lead.campaign ?? 'Manual opportunity'}</p>
            <p className="data-muted">{lead.nextAction ?? 'No open task'} · {lead.minor !== null && lead.currency ? amount(lead.minor, lead.currency) : 'No estimate'}</p></>}
          <StagePicker lead={lead} stages={stages} busy={action.busy} change={(next) => void move([lead], next)} />
        </article>)}
        {total > rows.length && <button className="data-button" type="button" onClick={() => { changeQuery({ stageId: stage.id }); storeLayout({ leadView: 'table' }) }}>View all {total.toLocaleString()}</button>}
      </section>)}
    </div>}
    {table && <div className="panel">
      {selected.length > 0 && <div className="ops-bulk studio-fields">
        <strong>{selected.length} selected</strong><ChoiceField label="Move selected to" choices={stages} value={bulkStage} onChange={setBulkStage} empty="Choose stage" />
        <button className="data-button" type="button" disabled={!bulkStage || action.busy} onClick={() => {
          const stage = stages.find((candidate) => candidate.id === bulkStage)
          if (stage) void move(table.rows.filter((row) => selected.includes(row.id)), stage)
        }}>Move selected</button>
      </div>}
      <div className="ops-table-scroll"><table className="ops-table">
        <thead><tr><th><input type="checkbox" aria-label="Select visible leads" disabled={!table.rows.length}
          checked={table.rows.length > 0 && table.rows.every((row) => selected.includes(row.id))}
          onChange={(e) => setSelected(e.target.checked ? table.rows.map((row) => row.id) : [])} /></th><th>Opportunity</th>
          {tableColumns.map(([key, label]) => <th key={key} aria-sort={query.sort === key ? ['updated', 'interaction', 'value'].includes(key) ? 'descending' : 'ascending' : 'none'}>
            <button type="button" className="ops-sort" onClick={() => changeQuery({ sort: key })}>{label}{query.sort === key ? ['updated', 'interaction', 'value'].includes(key) ? ' ↓' : ' ↑' : ''}</button>
          </th>)}</tr></thead>
        <tbody>{table.rows.map((row) => <tr key={row.id}>
          <td><input type="checkbox" aria-label={'Select ' + row.title} checked={selected.includes(row.id)}
            onChange={(e) => setSelected((all) => e.target.checked ? [...all, row.id] : all.filter((item) => item !== row.id))} /></td>
          <td><a className="data-link" href={showLead(row)}>{row.title}</a>{row.suppressed && <small className="ops-flag">Suppressed</small>}{row.reviewRequired && <small className="ops-flag">Review</small>}</td>
          <td>{row.organization || '—'}</td><td>{row.contact || '—'}</td><td>{row.email}</td>
          <td><StagePicker lead={row} stages={stages} busy={action.busy} change={(stage) => void move([row], stage)} /></td>
          <td>{row.campaign ?? '—'}</td><td>{stamp(row.lastInteractionMs, settings.value)}</td>
          <td>{row.nextAction ?? '—'}{row.nextActionMs && <small className="data-muted">{stamp(row.nextActionMs, settings.value)}</small>}</td>
          <td>{row.minor !== null && row.currency ? amount(row.minor, row.currency) : '—'}</td><td>{row.currency ?? '—'}</td><td>{stamp(row.updatedMs, settings.value)}</td>
        </tr>)}</tbody>
      </table></div>
      {!table.total && <p className="ops-empty">No leads match these filters.</p>}
      <PageNav offset={query.offset} size={pageSize} total={table.total} onChange={(offset) => changeQuery({ offset })} />
    </div>}
    {dialog === 'new' && <LeadDialog onClose={close} onSaved={(result) => { close(); window.location.hash = showLead(result.lead) }} />}
    {dialog === 'stages' && <StagesDialog stages={stages} onClose={close} refresh={() => { options.refresh(); data.refresh() }} />}
    {dialog === 'view' && <SaveView query={query} onClose={close} saved={() => { views.refresh(); close() }} />}
    {moveDialog}
  </div>
}

const tableColumns = [
  ['organization', 'Organization'], ['contact', 'Contact'], ['email', 'Email'], ['stage', 'Stage'],
  ['campaign', 'Campaign'], ['interaction', 'Last interaction'], ['next_action', 'Next action'],
  ['value', 'Estimated value'], ['currency', 'Currency'], ['updated', 'Updated'],
] as const

function StagePicker({ lead, stages, busy, change }: { lead: Lead; stages: Stage[]; busy: boolean; change: (stage: Stage) => void }) {
  return <select aria-label={'Stage for ' + lead.title} disabled={busy} value={lead.stageId} onChange={(e) => {
    const stage = stages.find((item) => item.id === Number(e.target.value))
    if (stage) change(stage)
  }}>{stages.map((item) => <option key={item.id} value={item.id}>{item.name}</option>)}</select>
}

function SaveView({ query, onClose, saved }: { query: LeadQuery; onClose: () => void; saved: () => void }) {
  const [name, setName] = useState('')
  const action = useAction()
  return <DataDialog title="Save pipeline view" onClose={onClose}>
    <form className="ops-form" onSubmit={(event) => { event.preventDefault(); void action.run(async () => {
      await call('ops_save_view', { name, input: query }); saved()
    }) }}>
      <label>View name<input required maxLength={80} value={name} onChange={(e) => setName(e.target.value)} /></label>
      <InlineError error={action.error} /><button className="data-button data-primary" disabled={action.busy}>Save view</button>
    </form>
  </DataDialog>
}

function StagesDialog({ stages, onClose, refresh }: { stages: Stage[]; onClose: () => void; refresh: () => void }) {
  const [id, setId] = useState<number | null>(null)
  const [name, setName] = useState('')
  const [position, setPosition] = useState(120)
  const action = useAction()
  return <DataDialog title="Pipeline stages" onClose={onClose}>
    <form className="ops-form" onSubmit={(event) => { event.preventDefault(); void action.run(async () => {
      await call('ops_save_stage', { id, name, position }); refresh(); onClose()
    }) }}>
      <ChoiceField label="Stage" choices={stages.filter((stage) => stage.code !== 'do_not_contact')} value={id} empty="Add stage" onChange={(next) => {
        setId(next); const item = stages.find((stage) => stage.id === next); setName(item?.name ?? ''); setPosition(item?.position ?? 120)
      }} />
      <label>Stage name<input required maxLength={80} value={name} onChange={(e) => setName(e.target.value)} /></label>
      <label>Pipeline order<input type="number" min={1} max={1000} required value={position} onChange={(e) => setPosition(Number(e.target.value))} /></label>
      <p className="data-muted">Do not contact is a protected safety stage.</p>
      <InlineError error={action.error} /><button className="data-button data-primary" disabled={action.busy}>Save stage</button>
    </form>
  </DataDialog>
}

function LeadWorkspace({ result, settings, stages, campaigns, change, refresh }: {
  result: LeadDetail; settings?: Preferences; stages: Stage[]; campaigns: { id: number; name: string }[]
  change: (stage: Stage) => void; refresh: () => void
}) {
  const { lead } = result
  const [editing, setEditing] = useState(false)
  const [task, setTask] = useState<Task | 'new'>()
  const [meeting, setMeeting] = useState<Meeting | 'new'>()
  const [note, setNote] = useState('')
  const [campaign, setCampaign] = useState<number | null>(null)
  const action = useAction()
  const update = () => { refresh(); setEditing(false); setTask(undefined); setMeeting(undefined) }
  return <>
    <div className="ops-profile panel">
      <div><h2>{lead.title}</h2><p>{[lead.organization, lead.contact, lead.email].filter(Boolean).join(' · ')}</p>
        {lead.suppressed && <span className="ops-flag">Suppressed address</span>}{lead.reviewRequired && <span className="ops-flag">Reply review required</span>}</div>
      <div className="studio-actions">
        <StagePicker lead={lead} stages={stages} busy={action.busy} change={change} />
        <button type="button" className="data-button" onClick={() => setEditing(true)}>Edit opportunity</button>
      </div>
    </div>
    <InlineError error={action.error} />
    <div className="ops-columns">
      <div className="ops-stack">
        <OpsPanel title="Notes">
          <form className="ops-form" onSubmit={(event) => { event.preventDefault(); void action.run(async () => {
            await call('ops_add_note', { id: lead.id, body: note }); setNote(''); refresh()
          }) }}>
            <label>New note<textarea rows={3} required maxLength={5000} value={note} onChange={(e) => setNote(e.target.value)} /></label>
            <button className="data-button" disabled={action.busy}>Add note</button>
          </form>
          {result.notes.map((item) => <div key={item.id} className="ops-entry"><time className="data-muted">{stamp(item.at, settings)}</time><p className="ops-note">{item.body}</p></div>)}
        </OpsPanel>
        <OpsPanel title="Tasks" action={<button className="data-button" type="button" onClick={() => setTask('new')}>New task</button>}>
          {!result.tasks.length && <p className="data-muted">No tasks scheduled.</p>}
          {result.tasks.map((item) => <div className="ops-entry ops-row" key={item.id}>
            <div><strong>{item.title}</strong><small>{item.dueDate} {item.dueTime} · {readable(item.status)}</small></div>
            <button className="data-button" onClick={() => setTask(item)}>Edit task</button>
          </div>)}
        </OpsPanel>
        <OpsPanel title="Meetings" action={<button className="data-button" type="button" onClick={() => setMeeting('new')}>Schedule meeting</button>}>
          {!result.meetings.length && <p className="data-muted">No meetings recorded.</p>}
          {result.meetings.map((item) => <div className="ops-entry ops-row" key={item.id}>
            <div><strong>{item.title}</strong><small>{item.date} {item.time} · {item.timezone} · {readable(item.status)}</small>{item.location && <small>{item.location}</small>}</div>
            <div className="studio-actions"><button className="data-button" onClick={() => setMeeting(item)}>Edit</button>
              <button className="data-button" disabled={action.busy} onClick={() => void action.run(async () => { await call('ops_export_meeting', { id: item.id }) })}>Export ICS</button></div>
          </div>)}
        </OpsPanel>
      </div>
      <div className="ops-stack">
        <OpsPanel title="Opportunity values">
          {(['estimated', 'confirmed', 'received'] as const).map((kind) => {
            const value = result.values.find((item) => item.kind === kind)
            return <MoneyField key={kind + ':' + value?.minor + ':' + value?.currency} lead={lead.id} kind={kind}
              saved={value} defaultCurrency={settings?.currency ?? 'NPR'} refresh={refresh} />
          })}
        </OpsPanel>
        <OpsPanel title="Outreach and attribution">
          <p>Last interaction <span className="data-muted">{stamp(lead.lastInteractionMs, settings)}</span></p>
          {result.campaigns.map((item) => <div className="ops-row ops-entry" key={item.id}>
            <a className="data-link" href={pageLink('campaigns', { id: item.id, view: 'delivery' })}>{item.name}</a><span className="data-muted">{readable(item.source)}</span>
          </div>)}
          {result.conversations.map((item) => <div className="ops-entry" key={item.id}>
            <a className="data-link" href={pageLink('inbox', { account: item.accountId, message: item.messageId })}>Open conversation {item.id}</a>
          </div>)}
          {result.enrollments.map((item) => <p className="ops-entry" key={item.id}>Sequence {readable(item.state)} · {readable(item.reason)}</p>)}
          <form className="ops-form ops-entry" onSubmit={(event) => { event.preventDefault(); void action.run(async () => {
            await call('ops_link_lead', { id: lead.id, campaignId: campaign }); setCampaign(null); refresh()
          }) }}>
            <ChoiceField label="Attribute to campaign" choices={campaigns.filter((item) => !result.campaigns.some((linked) => linked.id === item.id))}
              value={campaign} onChange={setCampaign} empty="Choose campaign" />
            <button className="data-button" disabled={action.busy || !campaign}>Link campaign</button>
          </form>
        </OpsPanel>
        <OpsPanel title="Stage history">
          {result.history.map((item, index) => <div className="ops-entry ops-row" key={index}>
            <span>{item.from ? item.from + ' → ' : ''}{item.to}{item.source === 'confirmed_reply' ? ' · Confirmed reply' : ''}</span><time className="data-muted">{stamp(item.at, settings)}</time>
          </div>)}
        </OpsPanel>
        <OpsPanel title="Activity">
          {result.activity.map((item, index) => <div className="ops-entry ops-row" key={index}><span>{readable(item.kind)}</span><time className="data-muted">{stamp(item.at, settings)}</time></div>)}
        </OpsPanel>
      </div>
    </div>
    {editing && <LeadDialog edit={lead} onClose={() => setEditing(false)} onSaved={update} />}
    {task && <AgendaEditor leadId={lead.id} initial={task === 'new' ? undefined : task} timezone={settings?.timezone ?? 'UTC'} onClose={() => setTask(undefined)} onSave={update} />}
    {meeting && <MeetingEditor leadId={lead.id} initial={meeting === 'new' ? undefined : meeting} timezone={settings?.timezone ?? 'UTC'} onClose={() => setMeeting(undefined)} onSave={update} />}
  </>
}

const valueLabels = { estimated: 'Estimated opportunity', confirmed: 'Confirmed contract', received: 'Revenue received' }

function MoneyField({ lead, kind, saved, defaultCurrency, refresh }: {
  lead: number; kind: Money['kind']; saved?: Money; defaultCurrency: Money['currency']; refresh: () => void
}) {
  const [quantity, setQuantity] = useState(saved ? (saved.minor / 100).toFixed(2) : '')
  const [currency, setCurrency] = useState(saved?.currency ?? defaultCurrency)
  const action = useAction()
  return <form className="ops-value studio-fields" onSubmit={(event) => {
    event.preventDefault(); void action.run(async () => { await call('ops_set_value', { id: lead, kind, currency, amount: quantity.trim() || null }); refresh() })
  }}>
    <label>{valueLabels[kind]}<input inputMode="decimal" maxLength={14} value={quantity} placeholder="0.00" onChange={(e) => setQuantity(e.target.value)} /></label>
    <label>Currency<select value={currency} onChange={(e) => setCurrency(e.target.value as Money['currency'])}>{currencies.map((code) => <option key={code}>{code}</option>)}</select></label>
    <button className="data-button" disabled={action.busy}>Save</button><InlineError error={action.error} />
  </form>
}

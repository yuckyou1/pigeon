import { useEffect, useRef, useState } from 'react'
import { ArrowDown, ArrowUp, ChevronLeft, ChevronRight, ContactRound, Plus, Search, SlidersHorizontal, X } from 'lucide-react'
import { call, message } from './data'
import { contactTitle, emptyCatalog, readableDate, type Catalog, type Contact, type ContactPage, type ContactRow } from './contacts-model'
import { AssignContacts, ContactEditor, ManageCatalog } from './ContactForms'
import { DataDialog, InlineError } from './DataDialog'
import { ImportWizard } from './ImportWizard'
import { Suppression } from './Suppression'
import { pageLink, routeQuery } from './routes'
import { LeadDialog } from './operations/LeadDialog'
import { AgendaEditor } from './operations/Agenda'
import { useOperationsPreferences } from './operations/Common'

const columns = [
  ['email', 'Email', 'email'], ['organization', 'Organization', 'organization'], ['jobTitle', 'Job title', ''],
  ['phone', 'Phone', ''], ['location', 'Location', ''], ['updatedAtMs', 'Updated', 'updated'],
] as const
type Key = (typeof columns)[number][0]
const pageSize = 50

export function Contacts() {
  const [catalog, setCatalog] = useState<Catalog>(emptyCatalog)
  const [page, setPage] = useState<ContactPage | null>(null)
  const [offset, setOffset] = useState(0)
  const [search, setSearch] = useState('')
  const [list, setList] = useState('')
  const [tag, setTag] = useState('')
  const [suppressed, setSuppressed] = useState('')
  const [sort, setSort] = useState({ key: 'name', descending: false })
  const [visible, setVisible] = useState<Key[]>(['email', 'organization', 'jobTitle', 'updatedAtMs'])
  const [selected, setSelected] = useState<number[]>([])
  const [details, setDetails] = useState<Contact>()
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState('')
  const [dialog, setDialog] = useState<'new' | 'edit' | 'catalog' | 'assign' | 'delete' | 'import' | 'suppression' | 'lead' | 'task' | undefined>(
    () => routeQuery().get('setup') === 'import' ? 'import' : undefined,
  )
  const settings = useOperationsPreferences()
  const [version, setVersion] = useState(0)
  const detailHeading = useRef<HTMLHeadingElement>(null)
  const detailRequest = useRef(0)
  const detailId = details?.id
  useEffect(() => {
    const id = Number(routeQuery().get('id'))
    if (!id) return
    let active = true
    void call<Contact>('contact_detail', { id }).then((result) => { if (active) setDetails(result) }, (cause) => { if (active) setError(message(cause)) })
    return () => { active = false }
  }, [])

  useEffect(() => {
    let live = true
    void call<Catalog>('contact_catalog').then((result) => { if (live) setCatalog(result) }, (cause) => { if (live) setError(message(cause)) })
    return () => { live = false }
  }, [])
  useEffect(() => {
    let live = true
    const delay = window.setTimeout(() => {
      setLoading(true)
      void call<ContactPage>('contacts_list', { input: { search, listId: Number(list) || null, tagId: Number(tag) || null,
        suppressed: !suppressed ? null : suppressed === 'yes', sort: sort.key, descending: sort.descending, offset, limit: pageSize,
      } }).then((result) => {
        if (!live) return
        if (offset && !result.rows.length && result.total) setOffset(Math.floor((result.total - 1) / pageSize) * pageSize)
        setPage(result)
      }, (cause) => { if (live) setError(message(cause)) }).finally(() => { if (live) setLoading(false) })
    }, 120)
    return () => { live = false; window.clearTimeout(delay) }
  }, [search, list, tag, suppressed, sort, offset, version])
  useEffect(() => { if (detailId) detailHeading.current?.focus() }, [detailId])

  const activeColumns = columns.filter(([key]) => visible.includes(key))
  const rows = page?.rows ?? []
  function resetPage() { setSelected([]); setOffset(0); setError('') }
  function closeDetail() { detailRequest.current += 1; setDetails(undefined) }
  function changeSort(key: string) { resetPage(); setSort({ key, descending: sort.key === key && !sort.descending }) }
  async function reload() {
    setVersion((current) => current + 1)
    const updated = await call<Catalog>('contact_catalog')
    setCatalog(updated)
    if (list && !updated.lists.some((item) => item.id === Number(list))) { setList(''); resetPage() }
    if (tag && !updated.tags.some((item) => item.id === Number(tag))) { setTag(''); resetPage() }
    if (detailId) await openDetail(detailId)
  }
  async function refresh() { try { await reload() } catch (cause) { setError(message(cause)) } }
  async function openDetail(id: number) {
    const request = ++detailRequest.current
    try { const result = await call<Contact>('contact_detail', { id }); if (request === detailRequest.current) setDetails(result) }
    catch (cause) { if (request === detailRequest.current) setError(message(cause)) }
  }
  async function remove() {
    if (!details) return
    try {
      await call('contact_delete', { id: details.id, revision: details.revision })
      setSelected((ids) => ids.filter((id) => id !== details.id))
      closeDetail(); setDialog(undefined); setVersion((value) => value + 1)
      setCatalog(await call<Catalog>('contact_catalog'))
    } catch (cause) { setError(message(cause)); setDialog(undefined) }
  }
  function display(row: ContactRow, key: Key) { return key === 'updatedAtMs' ? readableDate(row[key]) : row[key] || '—' }
  function toggle(id: number) { setSelected((items) => items.includes(id) ? items.filter((item) => item !== id) : [...items, id]) }
  function sortArrow(key: string) { return sort.key === key && (sort.descending ? <ArrowDown size={12} /> : <ArrowUp size={12} />) }

  return <section className="contacts-workspace" aria-label="Contact workspace">
    <div className="data-toolbar contacts-top">
      <p className="data-muted data-grow">Manage your recipients, lists and contact preferences.</p>
      <button className="data-button" type="button" onClick={() => setDialog('catalog')}>Manage</button>
      <button className="data-button" type="button" onClick={() => setDialog('suppression')}>Do not contact</button>
      <button className="data-button" type="button" onClick={() => setDialog('import')}>Import contacts</button>
      <button className="data-button data-primary" type="button" onClick={() => setDialog('new')}><Plus size={16} />New contact</button>
    </div>
    <div className="data-toolbar contact-filters">
      <label className="data-search data-grow"><Search size={16} aria-hidden="true" /><input type="search" aria-label="Search contacts" placeholder="Search contacts…" value={search} onChange={(event) => { setSearch(event.target.value); resetPage() }} /></label>
      <select aria-label="Filter by list" value={list} onChange={(event) => { setList(event.target.value); resetPage() }}><option value="">All lists</option>{catalog.lists.map((item) => <option key={item.id} value={item.id}>{item.label}</option>)}</select>
      <select aria-label="Filter by tag" value={tag} onChange={(event) => { setTag(event.target.value); resetPage() }}><option value="">All tags</option>{catalog.tags.map((item) => <option key={item.id} value={item.id}>{item.label}</option>)}</select>
      <select aria-label="Filter by suppression" value={suppressed} onChange={(event) => { setSuppressed(event.target.value); resetPage() }}><option value="">All contact statuses</option><option value="yes">Suppressed</option><option value="no">Not suppressed</option></select>
      <details className="data-menu"><summary className="data-button"><SlidersHorizontal size={15} />Columns</summary><div className="data-checks">
        {columns.map(([key, label]) => <label key={key}><input type="checkbox" checked={visible.includes(key)} onChange={() => setVisible((items) => items.includes(key) ? items.filter((item) => item !== key) : [...items, key])} />{label}</label>)}
      </div></details>
    </div>
    <InlineError error={error} />
    <div className={details ? 'contact-split' : undefined}>
      <div className="panel data-grid-panel">
        {selected.length > 0 && <div className="data-toolbar data-selection"><strong>{selected.length} selected</strong><button type="button" className="data-button" onClick={() => setDialog('assign')}>Assign lists or tags</button><button type="button" className="data-button" onClick={() => setSelected([])}>Clear</button></div>}
        <div className="data-table-scroll" aria-busy={loading}>
          <table className="data-table"><thead><tr><th scope="col" className="data-select-cell"><input type="checkbox" aria-label="Select contacts on this page" disabled={!rows.length}
            checked={rows.length > 0 && rows.every((row) => selected.includes(row.id))} onChange={(event) => setSelected(event.target.checked ? rows.map((row) => row.id) : [])} /></th>
            <th scope="col" aria-sort={sort.key === 'name' ? (sort.descending ? 'descending' : 'ascending') : 'none'}><button type="button" onClick={() => changeSort('name')}>Name{sortArrow('name')}</button></th>
            {activeColumns.map(([key, label, sortKey]) => <th key={key} scope="col" aria-sort={sortKey && sort.key === sortKey ? (sort.descending ? 'descending' : 'ascending') : undefined}>{sortKey ? <button type="button" onClick={() => changeSort(sortKey)}>{label}{sortArrow(sortKey)}</button> : label}</th>)}
          </tr></thead><tbody>
            {rows.map((row) => <tr key={row.id} className={selected.includes(row.id) ? 'row-selected' : undefined}>
              <td className="data-select-cell"><input type="checkbox" aria-label={'Select ' + contactTitle(row)} checked={selected.includes(row.id)} onChange={() => toggle(row.id)} /></td>
              <td><button type="button" className="data-link" onClick={() => { void openDetail(row.id) }}>{contactTitle(row)}</button>{row.suppressed && <span className="data-status data-warning">Suppressed</span>}</td>
              {activeColumns.map(([key]) => <td key={key}>{display(row, key)}</td>)}
            </tr>)}
            {!rows.length && <tr><td colSpan={activeColumns.length + 2}><div className="empty-state">
              <span className="empty-icon"><ContactRound size={21} /></span>
              <h2>{loading ? 'Loading contacts…' : error ? 'Contacts unavailable' : search || list || tag || suppressed ? 'No matching contacts' : 'No contacts yet'}</h2>
              {!loading && !error && <p>{search || list || tag || suppressed ? 'Clear filters or try a different search.' : 'Create a contact to start organizing your recipients.'}</p>}
            </div></td></tr>}
          </tbody></table>
        </div>
        <div className="data-pagination"><span>{page?.total ? (offset + 1) + '–' + (offset + rows.length) + ' of ' + page.total.toLocaleString() : '0 contacts'}</span>
          <div><button className="icon-button" type="button" disabled={loading || offset === 0} aria-label="Previous page" onClick={() => { setSelected([]); setOffset(Math.max(0, offset - pageSize)) }}><ChevronLeft size={17} /></button>
            <button className="icon-button" type="button" disabled={loading || offset + pageSize >= (page?.total ?? 0)} aria-label="Next page" onClick={() => { setSelected([]); setOffset(offset + pageSize) }}><ChevronRight size={17} /></button></div></div>
      </div>
      {details && <aside className="panel contact-detail" aria-labelledby="contact-detail-title">
        <header className="panel-heading"><h2 id="contact-detail-title" className="data-grow" ref={detailHeading} tabIndex={-1}>{contactTitle(details)}</h2>
          <button className="icon-button" type="button" aria-label="Close contact details" onClick={closeDetail}><X size={16} /></button></header>
        <div className="contact-detail-content">
          <p className="contact-address">{details.email}</p>
          {details.suppressed && <p className="data-warning">Do not contact</p>}
          <dl className="contact-facts">{([['Organization', details.organization], ['Job title', details.jobTitle], ['Phone', details.phone], ['Location', details.location], ['Website', details.website], ['Created', readableDate(details.createdAtMs)]]).filter(([, value]) => value).map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}</dl>
          {details.notes && <p className="contact-notes">{details.notes}</p>}
          {details.values.length > 0 && <dl className="contact-facts">{details.values.map((value) => <div key={value.fieldId}><dt>{catalog.fields.find((entry) => entry.id === value.fieldId)?.label}</dt><dd>{value.value}</dd></div>)}</dl>}
          <div className="contact-chips">{catalog.lists.filter((item) => details.listIds.includes(item.id)).map((item) => <span key={'l' + item.id}>{item.label}</span>)}{catalog.tags.filter((item) => details.tagIds.includes(item.id)).map((item) => <span key={'t' + item.id}>{item.label}</span>)}</div>
          <div className="data-toolbar"><button className="data-button" type="button" onClick={() => setDialog('edit')}>Edit contact</button><button type="button" className="data-button data-danger" onClick={() => setDialog('delete')}>Delete contact</button></div>
          <div className="data-toolbar"><button className="data-button" type="button" onClick={() => setDialog('lead')}>Create lead</button>
            <button className="data-button" type="button" onClick={() => setDialog('task')}>New task</button></div>
          <h3>Activity</h3><ul className="contact-history">{details.events.map((activity, index) => <li key={activity.occurredAtMs + '-' + index}><span>{activity.kind.replaceAll('_', ' ')}</span><time>{readableDate(activity.occurredAtMs)}</time></li>)}</ul>
        </div>
      </aside>}
    </div>
    {(dialog === 'new' || dialog === 'edit') && <ContactEditor catalog={catalog} contact={dialog === 'edit' ? details : undefined} close={() => setDialog(undefined)}
      saved={(contact) => { detailRequest.current += 1; setDetails(contact); setDialog(undefined); setVersion((value) => value + 1) }} />}
    {dialog === 'catalog' && <ManageCatalog catalog={catalog} changed={reload} close={() => setDialog(undefined)} />}
    {dialog === 'import' && <ImportWizard catalog={catalog} refresh={reload} close={() => setDialog(undefined)} />}
    {dialog === 'lead' && details && <LeadDialog origin={{ contactId: details.id, email: details.email }} onClose={() => setDialog(undefined)}
      onSaved={(result) => { window.location.hash = pageLink('leads', { id: result.lead.id }) }} />}
    {dialog === 'task' && details && <AgendaEditor contactId={details.id} timezone={settings.value?.timezone ?? 'UTC'} onClose={() => setDialog(undefined)}
      onSave={() => { window.location.hash = pageLink('overview', { view: 'tasks' }) }} />}
    {dialog === 'suppression' && <Suppression close={() => setDialog(undefined)} changed={reload} />}
    {dialog === 'assign' && <AssignContacts catalog={catalog} ids={selected} close={() => setDialog(undefined)} saved={() => { setDialog(undefined); setSelected([]); void refresh() }} />}
    {dialog === 'delete' && details && <DataDialog title="Delete contact?" onClose={() => setDialog(undefined)}>
      <p>{contactTitle(details)} will be removed from this workspace. Any suppression entry will remain.</p>
      <div className="data-actions"><button className="data-button" type="button" onClick={() => setDialog(undefined)}>Cancel</button><button className="data-button data-danger" type="button" onClick={() => { void remove() }}>Confirm delete</button></div>
    </DataDialog>}
  </section>
}

import { useEffect, useState, type FormEvent } from 'react'
import { DataDialog, InlineError } from './DataDialog'
import { call, message } from './data'
import { readableDate } from './contacts-model'

type Entry = { email: string; reason: string; source: 'manual' | 'import'; addedAtMs: number; contactId?: number }
type SuppressionPage = { rows: Entry[]; total: number }
type Summary = { added: number; duplicates: number; invalid: number }
const limit = 25

export function Suppression({ close, changed }: { close: () => void; changed: () => Promise<void> }) {
  const [page, setPage] = useState<SuppressionPage>()
  const [search, setSearch] = useState('')
  const [source, setSource] = useState('')
  const [offset, setOffset] = useState(0)
  const [revision, setRevision] = useState(0)
  const [busy, setBusy] = useState('')
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')
  const [removing, setRemoving] = useState<Entry>()

  useEffect(() => {
    let live = true
    const debounce = window.setTimeout(() => {
      void call<SuppressionPage>('suppression_list', { input: { search, source: source || null, offset, limit } })
        .then((result) => {
          if (!live) return
          if (offset && !result.rows.length) setOffset(Math.max(0, offset - limit))
          setPage(result)
        }, (cause) => { if (live) setError(message(cause)) })
    }, 120)
    return () => { live = false; window.clearTimeout(debounce) }
  }, [search, source, offset, revision])

  async function run(label: string, operation: () => Promise<string>, mutate: boolean) {
    setBusy(label); setError(''); setNotice('')
    try {
      setNotice(await operation())
      if (mutate) { setRevision((value) => value + 1); await changed() }
    } catch (cause) { if (cause !== 'cancelled') setError(message(cause)) }
    finally { setBusy('') }
  }

  function add(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const element = event.currentTarget
    const values = new FormData(element)
    void run('Adding suppression…', async () => {
      const created = await call<boolean>('suppression_add', { email: values.get('email'), reason: values.get('reason') })
      if (created) element.reset()
      return created ? 'Address added to Do not contact.' : 'That address is already suppressed.'
    }, true)
  }

  return <DataDialog title="Do not contact" wide onClose={() => { if (!busy) close() }}>
    <p className="data-muted">Pigeon skips these addresses during contact import. Entries stay in this registry when a contact is deleted.</p>
    <form className="data-toolbar import-section" onSubmit={add}>
      <label className="data-grow">Email address<input name="email" inputMode="email" required maxLength={254} /></label>
      <label className="data-grow">Reason<input name="reason" required maxLength={512} /></label>
      <button className="data-button data-primary" disabled={!!busy}>Add suppression</button>
    </form>
    <div className="data-toolbar import-section">
      <label className="data-grow">Search registry<input type="search" value={search} onChange={(event) => { setSearch(event.target.value); setOffset(0) }} /></label>
      <label>Source<select value={source} onChange={(event) => { setSource(event.target.value); setOffset(0) }}><option value="">All sources</option><option value="manual">Manual</option><option value="import">CSV import</option></select></label>
      <button className="data-button" disabled={!!busy} title="Use a CSV with email and optional reason columns" onClick={() => { void run('Importing suppression list…', async () => {
        const result = await call<Summary>('suppression_import')
        return result.added + ' added, ' + result.duplicates + ' already suppressed, ' + result.invalid + ' invalid.'
      }, true) }}>Import CSV</button>
      <button className="data-button" disabled={!!busy} onClick={() => { void run('Saving registry…', async () => {
        await call('suppression_export'); return 'Suppression registry exported.'
      }, false) }}>Export CSV</button>
    </div>
    <InlineError error={error} />
    {(busy || notice) && <p className="import-progress" role="status">{busy || notice}</p>}
    {removing && <div className="data-confirm"><p>Remove the suppression for <strong>{removing.email}</strong>? The address will become eligible for future imports.</p>
      <button type="button" className="data-button" onClick={() => setRemoving(undefined)}>Cancel</button>{' '}
      <button type="button" className="data-button data-danger" disabled={!!busy} onClick={() => {
        setRemoving(undefined); void run('Removing suppression…', async () => {
          await call('suppression_remove', { email: removing.email, confirmed: true }); return 'Suppression removed.'
        }, true)
      }}>Confirm removal</button></div>}
    <div className="data-table-scroll import-scroll">
      <table className="data-table"><thead><tr><th scope="col">Email</th><th scope="col">Reason</th><th scope="col">Source</th><th scope="col">Added</th><th scope="col">Action</th></tr></thead>
        <tbody>{page?.rows.map((item) => <tr key={item.email}>
          <td>{item.email}{item.contactId && <small className="data-status">Contact in workspace</small>}</td><td>{item.reason}</td>
          <td>{item.source === 'manual' ? 'Manual' : 'CSV import'}</td><td>{readableDate(item.addedAtMs)}</td>
          <td><button className="data-button" disabled={!!busy} aria-label={'Remove suppression for ' + item.email} onClick={() => setRemoving(item)}>Remove</button></td>
        </tr>)}
        {!page?.rows.length && <tr><td colSpan={5}>{page ? 'No matching suppression entries.' : 'Loading suppression entries…'}</td></tr>}</tbody>
      </table>
    </div>
    <div className="data-pagination"><span>{page?.total ?? 0} entries</span><div>
      <button className="data-button" disabled={!offset || !!busy} onClick={() => setOffset(Math.max(0, offset - limit))}>Previous</button>
      <button className="data-button" disabled={offset + limit >= (page?.total ?? 0) || !!busy} onClick={() => setOffset(offset + limit)}>Next</button>
    </div></div>
    <div className="data-actions"><button type="button" className="data-button" disabled={!!busy} onClick={close}>Done</button></div>
  </DataDialog>
}

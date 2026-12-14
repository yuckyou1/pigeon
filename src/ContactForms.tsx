import { useState, type FormEvent } from 'react'
import { DataDialog, InlineError } from './DataDialog'
import { call, message } from './data'
import { fields, fieldTypes, type Catalog, type Contact, type CatalogKind } from './contacts-model'

export function ContactEditor({ contact, catalog, close, saved }: {
  contact?: Contact; catalog: Catalog; close: () => void; saved: (contact: Contact) => void
}) {
  const [pending, setPending] = useState(false)
  const [error, setError] = useState('')
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const form = new FormData(event.currentTarget)
    setPending(true)
    setError('')
    try {
      saved(await call<Contact>('contact_save', { input: {
        id: contact?.id, revision: contact?.revision, email: form.get('email'), notes: form.get('notes'),
        ...Object.fromEntries(fields.map(([key]) => [key, form.get(key)])),
        values: catalog.fields.map((field) => ({ fieldId: field.id, value: form.get('field-' + field.id) })),
      } }))
    } catch (cause) { setError(message(cause)) } finally { setPending(false) }
  }
  return <DataDialog title={contact ? 'Edit contact' : 'New contact'} onClose={() => { if (!pending) close() }}>
    <form onSubmit={(event) => { void submit(event) }}>
      <fieldset disabled={pending} className="data-fields">
        <label className="data-full">Email address<input autoFocus required name="email" inputMode="email" maxLength={254} defaultValue={contact?.email} /></label>
        {fields.map(([key, label]) => <label key={key}>{label}<input name={key} maxLength={1024} defaultValue={contact?.[key]} /></label>)}
        <label className="data-full">Notes<textarea name="notes" rows={3} maxLength={8192} defaultValue={contact?.notes} /></label>
        {catalog.fields.length > 0 && <h3 className="data-full">Custom fields</h3>}
        {catalog.fields.map((field) => {
          const value = contact?.values.find((entry) => entry.fieldId === field.id)?.value ?? ''
          return <label key={field.id}>{field.label}{field.fieldType === 'boolean'
            ? <select name={'field-' + field.id} defaultValue={value}><option value="">Unset</option><option value="true">Yes</option><option value="false">No</option></select>
            : <input name={'field-' + field.id} type={field.fieldType} step={field.fieldType === 'number' ? 'any' : undefined} maxLength={2048} defaultValue={value} />}</label>
        })}
      </fieldset>
      <InlineError error={error} />
      <div className="data-actions"><button type="button" className="data-button" disabled={pending} onClick={close}>Cancel</button><button className="data-button data-primary" disabled={pending}>{pending ? 'Saving…' : 'Save contact'}</button></div>
    </form>
  </DataDialog>
}

export function ManageCatalog({ catalog, close, changed }: { catalog: Catalog; close: () => void; changed: () => Promise<void> }) {
  const [kind, setKind] = useState<CatalogKind>('list')
  const [editing, setEditing] = useState<{ id: number; label: string }>()
  const [deleting, setDeleting] = useState<{ id: number; label: string }>()
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const items = kind === 'list' ? catalog.lists : kind === 'tag' ? catalog.tags : catalog.fields
  const singular = kind === 'field' ? 'custom field' : kind
  async function save(form: HTMLFormElement) {
    const values = new FormData(form)
    setBusy(true); setError('')
    try {
      await call('catalog_save', { input: { kind, id: editing?.id, label: values.get('label'), fieldType: values.get('fieldType') } })
      form.reset(); setEditing(undefined); await changed()
    } catch (cause) { setError(message(cause)) } finally { setBusy(false) }
  }
  async function remove() {
    if (!deleting) return
    setBusy(true); setError('')
    try {
      await call('catalog_delete', { kind, id: deleting.id })
      setDeleting(undefined)
      if (editing?.id === deleting.id) setEditing(undefined)
      await changed()
    } catch (cause) { setError(message(cause)) } finally { setBusy(false) }
  }
  return <DataDialog title="Manage lists, tags and fields" onClose={() => { if (!busy) close() }}>
    <div className="data-tabs" aria-label="Contact categories">
      {([['list', 'Lists'], ['tag', 'Tags'], ['field', 'Custom fields']] as const).map(([value, label]) => <button key={value} type="button" aria-pressed={kind === value} disabled={busy} onClick={() => { setKind(value); setEditing(undefined); setDeleting(undefined); setError('') }}>{label}</button>)}
    </div>
    <form key={kind + '-' + (editing?.id ?? 'new')} className="data-toolbar" onSubmit={(event) => { event.preventDefault(); void save(event.currentTarget) }}>
      <label className="data-grow">{editing ? 'New label' : 'New ' + singular}<input required name="label" maxLength={128} defaultValue={editing?.label} /></label>
      {kind === 'field' && !editing && <label>Type<select name="fieldType">{fieldTypes.map((type) => <option key={type}>{type}</option>)}</select></label>}
      <button className="data-button data-primary" disabled={busy}>{editing ? 'Save label' : 'Create ' + singular}</button>
      {editing && <button type="button" className="data-button" onClick={() => setEditing(undefined)}>Cancel rename</button>}
    </form>
    <InlineError error={error} />
    {deleting && <div className="data-confirm"><p>Delete <strong>{deleting.label}</strong>? {kind === 'field' ? 'Its saved values will be removed.' : 'Its contacts will be kept.'}</p>
      <button type="button" className="data-button" onClick={() => setDeleting(undefined)}>Cancel</button> <button type="button" className="data-button data-danger" disabled={busy} onClick={() => { void remove() }}>Confirm delete</button></div>}
    <ul className="data-list">{items.map((item) => <li key={item.id}><div className="data-grow"><strong>{item.label}</strong>
      <small>{'fieldKey' in item ? item.fieldType + ' · ' + item.fieldKey : item.count + (item.count === 1 ? ' contact' : ' contacts')}</small></div>
      <button type="button" className="data-button" disabled={busy} aria-label={'Rename ' + item.label} onClick={() => setEditing(item)}>Rename</button>
      <button type="button" className="data-button" disabled={busy} aria-label={'Delete ' + item.label} onClick={() => setDeleting(item)}>Delete</button></li>)}</ul>
    {items.length === 0 && <p className="data-muted">No {kind === 'field' ? 'custom fields' : kind + 's'} yet.</p>}
  </DataDialog>
}

export function AssignContacts({ catalog, ids, close, saved }: { catalog: Catalog; ids: number[]; close: () => void; saved: () => void }) {
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const form = new FormData(event.currentTarget)
    const listId = Number(form.get('listId')) || null
    const tagIds = form.getAll('tagIds').map(Number)
    if (!listId && !tagIds.length) { setError('Choose a list or at least one tag.'); return }
    setBusy(true)
    try { await call('contacts_assign', { ids, listId, tagIds }); saved() }
    catch (cause) { setError(message(cause)) } finally { setBusy(false) }
  }
  return <DataDialog title={'Assign ' + ids.length + (ids.length === 1 ? ' contact' : ' contacts')} onClose={() => { if (!busy) close() }}>
    <form onSubmit={(event) => { void submit(event) }}>
      <label className="data-block">Add to list<select name="listId"><option value="">Choose a list</option>{catalog.lists.map((list) => <option key={list.id} value={list.id}>{list.label}</option>)}</select></label>
      <fieldset className="data-checks"><legend>Add tags</legend>{catalog.tags.map((tag) => <label key={tag.id}><input type="checkbox" name="tagIds" value={tag.id} />{tag.label}</label>)}{!catalog.tags.length && <p className="data-muted">Create tags in Manage first.</p>}</fieldset>
      <InlineError error={error} /><div className="data-actions"><button className="data-button data-primary" disabled={busy || (!catalog.lists.length && !catalog.tags.length)}>Assign contacts</button></div>
    </form>
  </DataDialog>
}

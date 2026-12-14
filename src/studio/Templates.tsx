import { useState } from 'react'
import { ArrowLeft, FileText, Plus } from 'lucide-react'
import { call, message } from '../data'
import { pageLink } from '../routes'
import { Composer, ContactPicker, Preview } from './Composer'
import { inlineDigests, reconcileInlineImages } from './emailContent'
import { commandList, useDraft, useQuery } from './hooks'
import { AttachmentSettings, Attachments, DeleteConfirmation, LibraryToolbar, Pager } from './Shared'
import { StarterLibrary } from './StarterLibrary'
import { dateTime, newTemplate, saveTemplate, toTags, type Account, type Action, type Rendered,
  type Signature, type TemplateDraft, type TemplateRecord, type TemplateSummary, type TemplateVersion, type Variable } from './model'

export function Templates() {
  const [mode, setMode] = useState<'templates' | 'starters'>('templates')
  const [search, setSearch] = useState('')
  const [archived, setArchived] = useState(false)
  const [offset, setOffset] = useState(0)
  const [active, setActive] = useState<TemplateRecord>()
  const [error, setError] = useState('')
  const [working, setWorking] = useState(false)
  const library = useQuery(() => commandList<TemplateSummary>('templates_list', search, archived, offset), [search, archived, offset], 130)
  const variables = useQuery(() => call<Variable[]>('studio_variables'), [])
  const accounts = useQuery(() => call<{ accounts: Account[] }>('accounts_list'), [])
  const signatures = useQuery(() => call<Signature[]>('signatures_list'), [])
  const records = library.value ?? []
  async function open(id?: number, draft = newTemplate()) {
    setWorking(true); setError('')
    try { setActive(id ? await call<TemplateRecord>('template_detail', { id }) : await saveTemplate(draft)) }
    catch (failure) { setError(message(failure)) }
    finally { setWorking(false) }
  }
  if (active) return <TemplateEditor key={active.id} initial={active} accounts={accounts.value?.accounts ?? []} variables={variables.value ?? []}
    signatures={signatures.value ?? []} onClose={() => { setActive(undefined); library.refresh() }} onOpen={setActive} />
  return <div className="studio-workspace">
    <div className="studio-bar"><div role="group" aria-label="Template workspace" className="studio-segmented">
      <button type="button" aria-pressed={mode === 'templates'} onClick={() => setMode('templates')}>Templates</button>
      <button type="button" aria-pressed={mode === 'starters'} onClick={() => setMode('starters')}>Starter library</button>
    </div><a className="data-link" href={pageLink('settings', { view: 'signature-studio' })}>Signature Studio</a></div>
    {error && <p role="alert" className="studio-error">{error}</p>}
    {mode === 'templates' ? <>
      <LibraryToolbar label="templates" search={search} setSearch={(value) => { setSearch(value); setOffset(0) }}
        archived={archived} setArchived={(value) => { setArchived(value); setOffset(0) }}>
        <button className="data-button data-primary" type="button" disabled={working} onClick={() => void open()}>
          <Plus size={15} /> New template</button>
      </LibraryToolbar>
      {library.error && <p role="alert" className="studio-error">{library.error}</p>}
      {records.length > 0 ? <div className="studio-table-scroll panel"><table className="data-table">
        <thead><tr><th>Template</th><th>Category</th><th>Version</th><th>Updated</th></tr></thead>
        <tbody>{records.map((row) => <tr key={row.id}>
          <td><button className="data-link" type="button" onClick={() => void open(row.id)}>{row.name}</button>
            {row.tags.length > 0 && <small className="studio-table-meta">{row.tags.join(', ')}</small>}</td>
          <td>{row.category || '—'}</td><td>{row.latestVersion ? 'Version ' + row.latestVersion : 'Draft'}</td>
          <td>{dateTime(row.updatedAtMs)}</td>
        </tr>)}</tbody>
      </table></div> : <div className="studio-empty panel">
        <FileText size={22} aria-hidden="true" /><h2>{search || archived ? 'No matching templates' : 'Start your template library'}</h2>
        <p>{search || archived ? 'Change the search or status to see more templates.' : 'Compose reusable messages and save a version when the content is ready for campaigns.'}</p>
      </div>}
      {(offset > 0 || records.length === 100) && <Pager label="Templates pages" pageSize={100} offset={offset} more={records.length === 100} setOffset={setOffset} />}
      <AttachmentSettings />
    </> : <StarterLibrary disabled={working} onUse={(draft) => void open(undefined, draft)} />}
  </div>
}

function TemplateEditor({ initial, accounts, variables, signatures, onClose, onOpen }: {
  initial: TemplateRecord; accounts: Account[]; variables: Variable[]; signatures: Signature[]
  onClose: () => void; onOpen: (next: TemplateRecord) => void
}) {
  const session = useDraft<TemplateDraft, TemplateRecord>(initial, saveTemplate)
  const { draft, record } = session
  const [history, setHistory] = useState<TemplateVersion>()
  const [error, setError] = useState('')
  const [status, setStatus] = useState('')
  const [working, setWorking] = useState(false)
  const [contactId, setContactId] = useState<number | null>(null)
  const [sender, setSender] = useState<number | null>(null)
  const [assetCache, setAssetCache] = useState<TemplateRecord['assets']>([])
  const [tagText, setTagText] = useState(initial.draft.tags.join(', '))
  const display = history ?? draft
  const selectedSignature = signatures.find((item) => item.id === display.signatureId)
  const accountId = selectedSignature?.accountId ?? sender ?? accounts.find((item) => item.defaultSender)?.id ?? accounts[0]?.id ?? null
  const signature = display.noSignature ? undefined : selectedSignature ?? signatures.find((item) => item.accountId === accountId && item.isDefault)
  const preview = useQuery(() => call<Rendered>('studio_preview', {
    source: display.source, signature: signature?.body ?? null, contactId, accountId,
  }), [display.source, signature?.body, contactId, accountId], 250)
  const locked = Boolean(history || record.archived || working)
  const assets = history?.assets ?? [...record.assets, ...assetCache]
  async function perform(action: Action | 'version' | 'restore' | 'close') {
    setWorking(true); setError(''); setStatus('')
    try {
      const saved = await session.save()
      if (action === 'close') { onClose(); return }
      if (action === 'version' || action === 'restore') {
        const result = await call<TemplateRecord>('template_create_version', {
          id: saved.id, expected: saved.revision, restore: action === 'restore' ? history?.id : null,
        })
        session.adopt(result); setHistory(undefined); setStatus('Version ' + result.versions[0]?.version + ' saved.')
      } else {
        const result = await call<TemplateRecord | null>('template_action', { id: saved.id, expected: saved.revision, action })
        if (result) onOpen(result)
        else onClose()
      }
    } catch (failure) {
      setError(action === 'delete' && failure === 'conflict' ? 'A campaign references a version of this template. You can archive it.' : message(failure))
    } finally { setWorking(false) }
  }
  return <div className="studio-workspace">
    <div className="studio-bar">
      <button className="data-button" type="button" disabled={working} onClick={() => void perform('close')}><ArrowLeft size={14} /> Template library</button>
      <span className="studio-save data-muted" role="status">{status || (record.archived ? 'Archived' : session.status)}</span>
      <div className="studio-actions">
        <button className="data-button" disabled={working} type="button" onClick={() => void perform('duplicate')}>Duplicate</button>
        <button className="data-button" disabled={working} type="button" onClick={() => void perform(record.archived ? 'unarchive' : 'archive')}>
          {record.archived ? 'Unarchive' : 'Archive'}</button>
        <DeleteConfirmation noun="template" onDelete={() => { if (!working) void perform('delete') }} />
        {!record.archived && !history && <button className="data-button data-primary" type="button" disabled={working}
          onClick={() => void perform('version')}>Create version</button>}
      </div>
    </div>
    {(error || session.error) && <p role="alert" className="studio-error">{error || session.error}</p>}
    <div className="studio-fields studio-metadata panel">
      <label>Template name<input value={draft.name} maxLength={128} readOnly={locked} onChange={(e) => session.edit({ ...draft, name: e.target.value })} /></label>
      <label>Category<input value={draft.category} maxLength={80} readOnly={locked} onChange={(e) => session.edit({ ...draft, category: e.target.value })} /></label>
      <label>Tags<input value={tagText} maxLength={360} readOnly={locked} placeholder="Separate with commas" onChange={(e) => {
        setTagText(e.target.value); session.edit({ ...draft, tags: toTags(e.target.value) })
      }} /></label>
    </div>
    <div className="studio-split">
      <section className="studio-pane panel" aria-label="Compose template">
        <div className="studio-pane-heading"><h2>{history ? 'Version ' + history.version : 'Compose template'}</h2>
          {history && <button className="data-button" type="button" onClick={() => setHistory(undefined)}>Return to draft</button>}</div>
        <Composer source={display.source} variables={variables} readOnly={locked} attachmentCount={display.attachments.length}
          onChange={(source, image, asset) => {
            const known = [...assets, ...(asset ? [asset] : [])]
            if (asset) setAssetCache([...assetCache, asset])
            const attachments = reconcileInlineImages(draft.source.body.rich, source.body.rich, draft.attachments, known, image)
            session.edit({ ...draft, source, attachments })
          }} />
        <div className="studio-fields">
          <label>Sender signature<select value={display.noSignature ? 'none' : display.signatureId ?? ''} disabled={locked}
            onChange={(e) => session.edit({ ...draft, signatureId: Number(e.target.value) || null, noSignature: e.target.value === 'none' })}>
            <option value="">Use sender's default</option><option value="none">No signature</option>
            {signatures.map((item) => <option key={item.id} value={item.id ?? ''}>{item.name} · {accounts.find((a) => a.id === item.accountId)?.displayName ?? 'Sender'}</option>)}
          </select></label>
        </div>
        <Attachments entries={display.attachments} assets={assets} inlineImages={inlineDigests(display.source.body.rich)} onChange={locked ? undefined : (attachments, nextAssets) => {
          setAssetCache(nextAssets); session.edit({ ...draft, attachments })
        }} />
      </section>
      <aside className="studio-pane panel" aria-label="Template preview and version history">
        <ContactPicker label="Preview recipient" value={contactId} onChange={setContactId} navigate />
        {!selectedSignature && accounts.length > 0 && <label className="studio-fields">Preview sender<select value={accountId ?? ''}
          onChange={(e) => setSender(Number(e.target.value) || null)}><option value="">Choose an account</option>
          {accounts.map((a) => <option key={a.id} value={a.id}>{a.displayName}</option>)}</select></label>}
        <Preview rendered={preview.value} error={preview.error} variables={variables} attachments={display.attachments} assets={assets}
          envelope={{ from: accounts.find((account) => account.id === accountId)?.senderEmail, signature: signature?.name }} />
        <details className="studio-disclosure"><summary>Version history ({record.versions.length})</summary>
          {!record.versions.length && <p className="data-muted">Create a version to make this template available in Campaigns.</p>}
          {record.versions.map((version) => <div className="studio-history" key={version.id}>
            <button className="data-link" type="button" onClick={() => {
              void call<TemplateVersion>('template_version', { id: version.id }).then(setHistory, (failure) => setError(message(failure)))
            }}>Version {version.version}</button><span className="data-muted">{dateTime(version.createdAtMs)}</span>
          </div>)}
          {history && !record.archived && <button className="data-button" type="button" disabled={working}
            onClick={() => void perform('restore')}>Restore as new version</button>}
        </details>
      </aside>
    </div>
  </div>
}

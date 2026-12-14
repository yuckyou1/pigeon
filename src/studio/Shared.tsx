import { useState, type ReactNode } from 'react'
import { FileText, Paperclip, Search, X } from 'lucide-react'
import { call, message } from '../data'
import { useQuery } from './hooks'
import { displayBytes, type Asset, type Attachment, type Limits, type SelectedAsset } from './model'

export function LibraryToolbar({ search, setSearch, archived, setArchived, children, label }: {
  search: string; setSearch: (value: string) => void; archived: boolean; setArchived: (value: boolean) => void
  children: ReactNode; label: string
}) {
  return <div className="data-toolbar">
    <label className="data-search data-grow"><Search size={15} aria-hidden="true" />
      <input aria-label={'Search ' + label} value={search} onChange={(event) => setSearch(event.target.value)} placeholder={'Search ' + label} />
    </label>
    <label><select aria-label={label + ' status'} value={archived ? 'archived' : 'current'}
      onChange={(event) => setArchived(event.target.value === 'archived')}><option value="current">Current</option>
      <option value="archived">Archived</option></select>
    </label>
    {children}
  </div>
}

export function Pager({ offset, more, pageSize, setOffset, label }: {
  offset: number; more: boolean; pageSize: number; setOffset: (value: number) => void; label: string
}) {
  return <div className="studio-inline" role="group" aria-label={label}>
    <button type="button" className="data-button" disabled={offset === 0} onClick={() => setOffset(Math.max(0, offset - pageSize))}>Previous page</button>
    <span className="data-muted">Page {Math.floor(offset / pageSize) + 1}</span>
    <button type="button" className="data-button" disabled={!more} onClick={() => setOffset(offset + pageSize)}>Next page</button>
  </div>
}

export function Attachments({ entries, assets, onChange, inlineImages = [] }: {
  entries: Attachment[]; assets: Asset[]; onChange?: (entries: Attachment[], assets: Asset[]) => void; inlineImages?: string[]
}) {
  const [pending, setPending] = useState(false)
  const [notice, setNotice] = useState('')
  const [error, setError] = useState('')
  async function add() {
    if (!onChange) return
    setError(''); setNotice(''); setPending(true)
    try {
      const selected = await call<SelectedAsset[]>('attachments_pick')
      const existing = new Set(entries.map((item) => item.digest))
      const unique = selected.filter(({ reference }) => {
        if (existing.has(reference.digest)) return false
        existing.add(reference.digest)
        return true
      })
      if (entries.length + unique.length > 10) { setError('A message can reference up to 10 attachments.'); return }
      if (selected.length > unique.length) setNotice('Duplicate files were kept once.')
      onChange([...entries, ...unique.map((item) => item.reference)], [...assets, ...unique.map((item) => item.asset)])
    } catch (failure) { if (failure !== 'cancelled') setError(message(failure)) }
    finally { setPending(false) }
  }
  return <section className="studio-attachment-list" aria-label="Attachments">
    <header className="studio-field-title"><strong>Attachments{entries.length ? ' (' + entries.length + ')' : ''}</strong>
      {onChange && <button type="button" className="data-button" onClick={() => void add()} disabled={pending || entries.length >= 10}>
        <Paperclip size={14} aria-hidden="true" />{pending ? 'Choosing files…' : 'Add attachments'}</button>}
    </header>
    {!entries.length && <p className="data-muted">No attachments.</p>}
    {entries.map((entry) => {
      const asset = assets.find((item) => item.digest === entry.digest)
      const inline = inlineImages.includes(entry.digest)
      return <div className="studio-attachment" key={entry.digest}>
        <FileText size={17} aria-hidden="true" /><div><strong>{entry.displayName}</strong>
          <span className="data-muted">{inline ? 'Inline image' : asset ? displayBytes(asset.bytes) + ' · ' + asset.mediaType : 'Managed asset'}</span></div>
        {onChange && !inline && <button className="data-button" type="button" aria-label={'Remove ' + entry.displayName}
          onClick={() => onChange(entries.filter((e) => e.digest !== entry.digest), assets.filter((a) => a.digest !== entry.digest))}><X size={14} /></button>}
      </div>
    })}
    {notice && <p className="data-muted" role="status">{notice}</p>}
    {error && <p className="studio-error" role="alert">{error}</p>}
  </section>
}

export function AttachmentSettings() {
  const query = useQuery(() => call<Limits>('attachment_limits'), [])
  return <details className="studio-disclosure"><summary>Managed attachment settings</summary>
    {query.value && <AttachmentLimitForm key={query.value.fileBytes + ':' + query.value.messageBytes} initial={query.value} />}
    {query.error && <p className="studio-error" role="alert">{query.error}</p>}
  </details>
}

const MIB = 1024 * 1024

function AttachmentLimitForm({ initial }: { initial: Limits }) {
  const [file, setFile] = useState(initial.fileBytes / MIB)
  const [messageSize, setMessageSize] = useState(initial.messageBytes / MIB)
  const [notice, setNotice] = useState('')
  const [error, setError] = useState('')
  const [working, setWorking] = useState(false)
  async function perform(action: 'save' | 'cleanup') {
    setWorking(true); setNotice(''); setError('')
    try {
      if (action === 'save') {
        await call<Limits>('attachment_limits', { input: { fileBytes: file * MIB, messageBytes: messageSize * MIB } })
        setNotice('Limits saved.')
      } else {
        const count = await call<number>('attachment_cleanup')
        setNotice(count ? 'Removed ' + count + ' unused assets.' : 'No unused managed assets were due for removal.')
      }
    } catch (failure) { setError(message(failure)) }
    finally { setWorking(false) }
  }
  return <form className="studio-fields studio-inline" onSubmit={(event) => { event.preventDefault(); void perform('save') }}>
    <label>Per-file limit (MiB)<input type="number" min="1" max="25" value={file} onChange={(e) => setFile(e.target.valueAsNumber || 1)} required /></label>
    <label>Message limit (MiB)<input type="number" min="1" max="40" value={messageSize} onChange={(e) => setMessageSize(e.target.valueAsNumber || 1)} required /></label>
    <button className="data-button" disabled={working} type="submit">Save limits</button>
    <button className="data-button" disabled={working} type="button" onClick={() => void perform('cleanup')}>Clean up unused assets</button>
    {notice && <p className="data-muted" role="status">{notice}</p>}
    {error && <p className="studio-error" role="alert">{error}</p>}
  </form>
}

export function DeleteConfirmation({ noun, onDelete }: { noun: string; onDelete: () => void }) {
  const [confirm, setConfirm] = useState(false)
  return confirm ? <span className="studio-inline">
    <button type="button" className="data-button data-danger" onClick={onDelete}>Confirm deletion</button>
    <button type="button" className="data-button" onClick={() => setConfirm(false)}>Cancel deletion</button>
  </span> : <button type="button" className="data-button" onClick={() => setConfirm(true)}>Delete {noun}</button>
}

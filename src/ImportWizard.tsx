import { useEffect, useState } from 'react'
import { ArrowLeft, FileSpreadsheet } from 'lucide-react'
import { DataDialog, InlineError } from './DataDialog'
import { call, message } from './data'
import { fieldTypes, type Catalog } from './contacts-model'

type Chosen = { id: string; name: string; size: number; format: 'csv' | 'xlsx'; sheets: string[] }
type Columns = { headers: string[]; suggestions: string[]; samples: string[][]; rows: number; warnings: string[] }
type Row = { rowNumber: number; email: string; organization: string; status: string }
type Preview = { total: number; ready: number; missingEmail: number; invalidEmail: number; invalidField: number; duplicateFile: number; existing: number; suppressed: number; failed: number; rows: Row[] }
type Receipt = { id: string; created: number; updated: number; duplicates: number; invalid: number; suppressed: number; failed: number }
type Policy = 'skip' | 'fill_missing' | 'update_selected'
type Step = 'file' | 'map' | 'review' | 'options' | 'confirm' | 'results'
const targets = [
  ['email', 'Email'], ['first_name', 'First name'], ['last_name', 'Last name'], ['organization', 'Organization'],
  ['job_title', 'Job title'], ['website', 'Website'], ['phone', 'Phone'], ['location', 'Location'], ['notes', 'Notes'],
] as const
const readableStatus: Record<string, string> = {
  ready: 'Ready', missing_email: 'Missing email', invalid_email: 'Invalid email', invalid_field: 'Invalid field',
  formula: 'Spreadsheet formula', duplicate_file: 'Duplicate in file', existing: 'Already in workspace',
  suppressed: 'Suppressed', failed: 'Malformed row',
}

export function ImportWizard({ catalog, refresh, close }: { catalog: Catalog; refresh: () => Promise<void>; close: () => void }) {
  const [step, setStep] = useState<Step>('file')
  const [file, setFile] = useState<Chosen>()
  const [sheet, setSheet] = useState('')
  const [delimiter, setDelimiter] = useState('auto')
  const [encoding, setEncoding] = useState('auto')
  const [columns, setColumns] = useState<Columns>()
  const [mapping, setMapping] = useState<string[]>([])
  const [policy, setPolicy] = useState<Policy>('skip')
  const [updateFields, setUpdateFields] = useState<string[]>([])
  const [list, setList] = useState('')
  const [newList, setNewList] = useState('')
  const [tags, setTags] = useState<number[]>([])
  const [preview, setPreview] = useState<Preview>()
  const [receipt, setReceipt] = useState<Receipt>()
  const [busy, setBusy] = useState('')
  const [error, setError] = useState('')
  const [progress, setProgress] = useState<{ processed: number; total: number }>()
  const choices = [...targets, ...catalog.fields.map((field) => ['custom:' + field.id, field.label] as const)]
  const fileId = file?.id

  useEffect(() => {
    if (busy !== 'Importing contacts…' || !fileId) return
    const timer = window.setInterval(() => {
      void call<{ processed: number; total: number } | null>('import_progress', { id: fileId }).then((value) => {
        if (value) setProgress(value)
      }).catch(() => {})
    }, 140)
    return () => window.clearInterval(timer)
  }, [busy, fileId])

  async function perform(label: string, action: () => Promise<void>) {
    setBusy(label); setError('')
    try { await action() } catch (cause) { if (cause !== 'cancelled' || label === 'Importing contacts…') setError(message(cause)) }
    finally { setBusy('') }
  }
  function plan(withOptions: boolean) {
    return {
      mapping, existing: withOptions ? policy : 'skip',
      updateFields: withOptions && policy === 'update_selected' ? updateFields : [],
      listId: withOptions && list !== 'new' ? Number(list) || null : null,
      newList: withOptions && list === 'new' ? newList.trim() : null,
      tagIds: withOptions ? tags : [],
    }
  }
  function exit() {
    if (busy) return
    if (file && step !== 'results') void call('import_cancel', { id: file.id }).catch(() => {})
    close()
  }
  function back() {
    setError('')
    setStep(({ file: 'file', map: 'file', review: 'map', options: 'review', confirm: 'options', results: 'results' } as const)[step])
  }
  function previewRows(withOptions: boolean) {
    if (!file) return
    void perform('Checking rows…', async () => {
      setPreview(await call<Preview>('import_preview', { id: file.id, plan: plan(withOptions) }))
      setStep(withOptions ? 'confirm' : 'review')
    })
  }
  const phase = { file: 1, map: 2, review: 3, options: 4, confirm: 5, results: 5 }[step]

  return <DataDialog title="Import contacts" wide onClose={exit}>
    <ol className="wizard-steps" aria-label="Import steps">{['File', 'Mapping', 'Review', 'Options', 'Import'].map((name, index) =>
      <li key={name} aria-current={phase === index + 1 ? 'step' : undefined}>{name}</li>)}</ol>
    {step === 'file' && <>
      <div className="import-file"><FileSpreadsheet size={23} aria-hidden="true" /><div className="data-grow">
        <strong>{file ? file.name : 'Select a CSV or XLSX file'}</strong>
        <small>{file ? file.format.toUpperCase() + ' · ' + new Intl.NumberFormat().format(file.size) + ' bytes' : 'The first row should contain column names.'}</small></div>
        <button className="data-button" disabled={!!busy} onClick={() => { void perform('Reading file…', async () => {
          const selected = await call<Chosen>('import_select'); setFile(selected); setSheet(selected.sheets[0] ?? '')
        }) }}>{file ? 'Change file' : 'Choose file'}</button></div>
      {file && <div className="data-fields import-section">
        {file.format === 'xlsx' ? <label className="data-full">Worksheet<select value={sheet} onChange={(event) => setSheet(event.target.value)}>
          {file.sheets.map((name) => <option key={name}>{name}</option>)}</select></label> : <>
          <label>Separator<select value={delimiter} onChange={(event) => setDelimiter(event.target.value)}>
            <option value="auto">Detect automatically</option><option value="comma">Comma</option><option value="semicolon">Semicolon</option><option value="tab">Tab</option></select></label>
          <label>Encoding<select value={encoding} onChange={(event) => setEncoding(event.target.value)}>
            <option value="auto">UTF-8 or UTF-16 with BOM</option><option value="windows1252">Windows-1252</option></select></label></>}
      </div>}
    </>}
    {step === 'map' && columns && <>
      <p className="data-muted">Choose the contact field for each column. Map exactly one email column.</p>
      {columns.warnings.map((warning) => <p key={warning} className="data-warning">{warning}</p>)}
      <div className="data-table-scroll import-scroll"><table className="data-table"><thead><tr><th scope="col">File column</th><th scope="col">Sample</th><th scope="col">Contact field</th></tr></thead>
        <tbody>{columns.headers.map((header, index) => <tr key={index}><td>{header || 'Column ' + (index + 1)}</td><td>{columns.samples.find((row) => row[index])?.[index] ?? '—'}</td>
          <td><select aria-label={'Map column ' + (index + 1) + ' ' + header} value={mapping[index] ?? ''} onChange={(event) => {
            const value = event.target.value; setMapping((items) => items.map((item, slot) => slot === index ? value : item)); setUpdateFields([])
          }}><option value="">Skip column</option>{choices.map(([key, label]) => <option key={key} value={key} disabled={mapping.includes(key) && mapping[index] !== key}>{label}</option>)}</select></td></tr>)}</tbody></table></div>
      <details className="import-create"><summary>Create a custom field</summary><form className="data-toolbar" onSubmit={(event) => {
        event.preventDefault(); const element = event.currentTarget; const form = new FormData(element)
        void perform('Creating field…', async () => {
          await call('catalog_save', { input: { kind: 'field', label: form.get('label'), fieldType: form.get('fieldType') } }); await refresh(); element.reset()
        })
      }}><label className="data-grow">Field label<input name="label" required maxLength={128} /></label>
        <label>Type<select name="fieldType">{fieldTypes.map((value) => <option key={value}>{value}</option>)}</select></label><button className="data-button" disabled={!!busy}>Create field</button></form></details>
    </>}
    {(step === 'review' || step === 'confirm') && preview && <>
      <div className="import-stats">
        {([['Total rows', preview.total], ['Ready to create', preview.ready], ['Missing email', preview.missingEmail], ['Invalid email', preview.invalidEmail],
          ['Invalid fields / formulas', preview.invalidField], ['Duplicates in file', preview.duplicateFile], ['Existing contacts', preview.existing],
          ['Suppressed', preview.suppressed], ['Malformed rows', preview.failed]] as const).map(([label, count]) => <div key={label}><strong>{count.toLocaleString()}</strong><span>{label}</span></div>)}
      </div>
      <p className="data-muted">Email checks validate syntax. Sample rows are shown below.</p>
      <div className="data-table-scroll import-scroll"><table className="data-table"><thead><tr><th scope="col">Row</th><th scope="col">Email</th><th scope="col">Organization</th><th scope="col">Result</th></tr></thead>
        <tbody>{preview.rows.map((row) => <tr key={row.rowNumber}><td>{row.rowNumber}</td><td>{row.email || '—'}</td><td>{row.organization || '—'}</td><td>{readableStatus[row.status]}</td></tr>)}</tbody></table></div>
      {step === 'confirm' && <p className="data-muted">Pigeon will recheck duplicates and suppression when you confirm. Changes are saved together.</p>}
    </>}
    {step === 'options' && <div className="data-fields">
      <label>Existing contacts<select value={policy} onChange={(event) => setPolicy(event.target.value as Policy)}>
        <option value="skip">Skip existing contacts</option><option value="fill_missing">Fill missing fields</option><option value="update_selected">Update selected fields</option>
      </select></label>
      <label>Contact list<select value={list} onChange={(event) => setList(event.target.value)}><option value="">No list</option><option value="new">Create a list</option>{catalog.lists.map((item) => <option value={item.id} key={item.id}>{item.label}</option>)}</select></label>
      {list === 'new' && <label className="data-full">New list name<input value={newList} maxLength={128} onChange={(event) => setNewList(event.target.value)} /></label>}
      {policy === 'update_selected' && <fieldset className="data-checks"><legend>Fields to update</legend>{choices.filter(([key]) => key !== 'email' && mapping.includes(key)).map(([key, label]) => <label key={key}><input type="checkbox" checked={updateFields.includes(key)} onChange={(event) => setUpdateFields((items) => event.target.checked ? [...items, key] : items.filter((item) => item !== key))} />{label}</label>)}</fieldset>}
      <fieldset className="data-checks"><legend>Assign tags</legend>{catalog.tags.map((item) => <label key={item.id}><input type="checkbox" checked={tags.includes(item.id)} onChange={(event) => setTags((items) => event.target.checked ? [...items, item.id] : items.filter((id) => id !== item.id))} />{item.label}</label>)}{!catalog.tags.length && <p className="data-muted">No tags have been created.</p>}</fieldset>
    </div>}
    {step === 'results' && receipt && <>
      <h3>Import complete</h3>
      <div className="import-stats">{([['Created', receipt.created], ['Updated', receipt.updated], ['Skipped duplicates', receipt.duplicates], ['Invalid', receipt.invalid],
        ['Suppressed', receipt.suppressed], ['Failed rows', receipt.failed]] as const).map(([label, count]) => <div key={label}><strong>{count.toLocaleString()}</strong><span>{label}</span></div>)}</div>
      <button className="data-button" onClick={() => { void perform('Saving report…', async () => { await call('import_error_report', { id: receipt.id }) }) }}>Save error report</button>
    </>}
    <InlineError error={error} />
    {busy && <div className="import-progress" role="status">{busy}{progress && busy === 'Importing contacts…' && <progress max={Math.max(1, progress.total)} value={progress.processed} />}</div>}
    <div className="data-actions">
      {step !== 'file' && step !== 'results' && <button className="data-button" disabled={!!busy} onClick={back}><ArrowLeft size={15} />Back</button>}
      {step === 'file' && <button className="data-button data-primary" disabled={!file || !!busy} onClick={() => {
        if (!file) return; void perform('Reading columns…', async () => {
          const result = await call<Columns>('import_columns', { id: file.id, options: { sheet: sheet || null, delimiter, encoding } })
          setColumns(result); setMapping(result.suggestions); setUpdateFields([]); setStep('map')
        })
      }}>Read columns</button>}
      {step === 'map' && <button className="data-button data-primary" disabled={!mapping.includes('email') || !!busy} onClick={() => previewRows(false)}>Preview rows</button>}
      {step === 'review' && <button className="data-button data-primary" onClick={() => setStep('options')}>Import options</button>}
      {step === 'options' && <button className="data-button data-primary" disabled={!!busy || list === 'new' && !newList.trim() || policy === 'update_selected' && !updateFields.length} onClick={() => previewRows(true)}>Review import</button>}
      {step === 'confirm' && <button className="data-button data-primary" disabled={!!busy} onClick={() => {
        if (!file) return; setProgress(undefined); void perform('Importing contacts…', async () => {
          setReceipt(await call<Receipt>('import_commit', { id: file.id, plan: plan(true) })); setStep('results'); await refresh()
        })
      }}>Confirm import</button>}
      {busy === 'Importing contacts…' && <button className="data-button" onClick={() => { if (file) void call('import_cancel', { id: file.id }).catch(() => {}) }}>Cancel import</button>}
      {step === 'results' && <button className="data-button data-primary" onClick={close}>Done</button>}
    </div>
  </DataDialog>
}

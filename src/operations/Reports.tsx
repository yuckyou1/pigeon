import { useState } from 'react'
import { call } from '../data'
import { InlineError } from '../DataDialog'
import { useQuery } from '../studio/hooks'
import { ChoiceField, OpsPanel, useAction, useOperationsOptions } from './Common'

type Definition = { kind: string; label: string; columns: string[]; filters: string[] }
type Preview = { columns: string[]; rows: string[][] }
type Filters = {
  from: string | null; through: string | null; campaignId: number | null; accountId: number | null
  listId: number | null; stageId: number | null
}
const initial: Filters = { from: null, through: null, campaignId: null, accountId: null, listId: null, stageId: null }
const fieldName = (field: string) => field.replaceAll('_', ' ').replace(/\b\w/g, (letter) => letter.toUpperCase())

export function Reports() {
  const types = useQuery(() => call<Definition[]>('ops_report_definitions'), [])
  const [kind, setKind] = useState('leads')
  const definition = types.value?.find((item) => item.kind === kind)
  return <div className="ops-stack">
    <InlineError error={types.error} />
    <div className="panel ops-filters studio-fields">
      <label>Report type<select value={kind} onChange={(e) => setKind(e.target.value)}>
        {types.value?.map((item) => <option value={item.kind} key={item.kind}>{item.label}</option>)}
      </select></label>
    </div>
    {definition && <ReportForm key={definition.kind} definition={definition} />}
  </div>
}

function ReportForm({ definition }: { definition: Definition }) {
  const [filters, setFilters] = useState(initial)
  const [columns, setColumns] = useState(definition.columns)
  const [privateText, setPrivateText] = useState(false)
  const [preview, setPreview] = useState<{ signature: string; output: Preview }>()
  const [status, setStatus] = useState('')
  const action = useAction()
  const options = useOperationsOptions()
  const input = { kind: definition.kind, ...filters, columns, includePrivate: privateText }
  const signature = JSON.stringify(input)
  const result = preview?.signature === signature ? preview.output : undefined
  const filter = (name: string) => definition.filters.includes(name)
  const change = (next: Partial<Filters>) => { setFilters((current) => ({ ...current, ...next })); setStatus('') }

  async function exportFile(format: 'csv' | 'xlsx') {
    setStatus('')
    await action.run(async () => {
      const count = await call<number>('ops_report_export', { input, format })
      setStatus(count.toLocaleString() + ' rows saved to ' + format.toUpperCase() + '.')
    })
  }
  return <>
    <OpsPanel title="Filters and columns">
      <div className="ops-filters studio-fields ops-flat">
        {filter('date') && <>
          <label>From<input type="date" value={filters.from ?? ''} max={filters.through ?? undefined} onChange={(e) => change({ from: e.target.value || null })} /></label>
          <label>Through<input type="date" value={filters.through ?? ''} min={filters.from ?? undefined} onChange={(e) => change({ through: e.target.value || null })} /></label>
        </>}
        {filter('campaign') && <ChoiceField label="Campaign" choices={options.value?.campaigns ?? []} value={filters.campaignId} onChange={(campaignId) => change({ campaignId })} empty="All campaigns" />}
        {filter('account') && <ChoiceField label="Sender account" choices={options.value?.accounts ?? []} value={filters.accountId} onChange={(accountId) => change({ accountId })} empty="All senders" />}
        {filter('list') && <ChoiceField label="Contact list" choices={options.value?.lists ?? []} value={filters.listId} onChange={(listId) => change({ listId })} empty="All lists" />}
        {filter('stage') && <ChoiceField label="Lead stage" choices={options.value?.stages ?? []} value={filters.stageId} onChange={(stageId) => change({ stageId })} empty="All stages" />}
      </div>
      <details className="studio-disclosure"><summary>Choose columns ({columns.length})</summary>
        <div className="ops-check-grid">{definition.columns.map((field) => <label className="studio-check" key={field}>
          <input type="checkbox" checked={columns.includes(field)} onChange={(e) => {
            setColumns(e.target.checked ? definition.columns.filter((name) => name === field || columns.includes(name)) : columns.filter((name) => name !== field)); setStatus('')
          }} /> {fieldName(field)}
        </label>)}</div>
      </details>
      {definition.kind === 'human_replies' && <div className="ops-entry">
        <label className="studio-check"><input type="checkbox" checked={privateText} onChange={(e) => { setPrivateText(e.target.checked); setStatus('') }} /> Include private plain-text replies</label>
        <p className="studio-warning">Private replies may contain confidential information. Confirm the selection before saving and use a private destination.</p>
      </div>}
      <div className="studio-actions">
        <button className="data-button data-primary" type="button" disabled={action.busy || !columns.length} onClick={() => void action.run(async () => {
          setPreview(undefined); setStatus(''); const output = await call<Preview>('ops_report_preview', { input }); setPreview({ signature, output })
        })}>Preview report</button>
      </div>
    </OpsPanel>
    <InlineError error={action.error || options.error} />
    {result && <OpsPanel title="Report preview" action={<div className="studio-actions">
      <button className="data-button" disabled={action.busy} type="button" onClick={() => void exportFile('csv')}>Save CSV</button>
      <button className="data-button" disabled={action.busy} type="button" onClick={() => void exportFile('xlsx')}>Save XLSX</button>
    </div>}>
      <p className="data-muted">Showing up to 20 matching rows. Saved reports include all matching rows.</p>
      <div className="ops-table-scroll"><table className="ops-table"><thead><tr>{result.columns.map((field) => <th key={field}>{fieldName(field)}</th>)}</tr></thead>
        <tbody>{result.rows.map((row, i) => <tr key={i}>{row.map((cell, index) => <td key={index} title={cell.length < 200 ? cell : undefined}>
          {cell.length > 160 ? cell.slice(0, 160) + '…' : cell || '—'}</td>)}</tr>)}</tbody>
      </table></div>
      {!result.rows.length && <p className="ops-empty">No matching rows. Change the report filters to expand the results.</p>}
      {status && <p className="ops-entry" aria-live="polite">{status}</p>}
    </OpsPanel>}
  </>
}

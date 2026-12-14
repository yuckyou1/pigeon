import { useRef, useState } from 'react'
import { type Editor, type JSONContent } from '@tiptap/react'
import { Braces } from 'lucide-react'
import { call } from '../data'
import type { ContactPage } from '../contacts-model'
import { emailColor, inlineImage, safeLink, type InlineImage } from './emailContent'
import { useQuery } from './hooks'
import { describeIssue, type Asset, type Attachment, type Issue, type Source, type Variable } from './model'
import { RichField } from './RichField'

export { RichField } from './RichField'
export { Preview } from './Preview'

export function VariablePicker({ variables, onInsert, allowSubject = true, allowPlain = true, allowRich = true }: {
  variables: Variable[]; onInsert: (value: string, target: 'subject' | 'rich' | 'plain') => void
  allowSubject?: boolean; allowPlain?: boolean; allowRich?: boolean
}) {
  const [search, setSearch] = useState('')
  const [target, setTarget] = useState<'subject' | 'rich' | 'plain'>('rich')
  const [fallback, setFallback] = useState('')
  const destination = !allowRich && target === 'rich' ? 'subject' : target
  const fields = variables.filter((field) => (field.label + ' ' + field.key + ' ' + field.description).toLowerCase().includes(search.toLowerCase()))
  return <details className="studio-disclosure"><summary><Braces size={15} /> Insert variable</summary>
    <div className="studio-variable-picker">
      <div className="studio-inline studio-fields">
        <label>Search variables<input value={search} onChange={(e) => setSearch(e.target.value)} /></label>
        <label>Insert into<select value={destination} onChange={(e) => setTarget(e.target.value as typeof target)}>
          {allowRich && <option value="rich">Rich-text body</option>}{allowSubject && <option value="subject">Subject</option>}
          {allowPlain && <option value="plain">Plain-text body</option>}
        </select></label>
      </div>
      <label className="studio-fields">Fallback for this insertion <input maxLength={250} value={fallback}
        onChange={(e) => setFallback(e.target.value)} placeholder="Optional" /></label>
      <div className="studio-variable-list" aria-label="Available variables">
        {fields.length === 0 && <p className="data-muted">No matching variables.</p>}
        {fields.map((field) => <button key={field.key} className="studio-variable-option" type="button"
          onClick={() => onInsert('{{' + field.key + (fallback.trim() ? ' | default: ' + JSON.stringify(fallback) : '') + '}}', destination)}>
          <strong>{field.label}</strong><span>{field.description}</span><code>{field.key}</code>
        </button>)}
      </div>
    </div>
  </details>
}

type BrandProfile = {
  id: number; name: string; details: { fields: { company?: string; tagline?: string; website?: string }; logo: InlineImage | null; accent: string; secondary: string }
}
type CompositionMode = 'personal' | 'professional' | 'branded'

export function Composer({ source, onChange, variables, readOnly = false, attachmentCount = 0 }: {
  source: Source; onChange: (source: Source, image?: Attachment, asset?: Asset) => void
  variables: Variable[]; readOnly?: boolean; attachmentCount?: number
}) {
  const editorRef = useRef<Editor>(null)
  const subjectRef = useRef<HTMLInputElement>(null)
  const plainRef = useRef<HTMLTextAreaElement>(null)
  const [fallbackKey, setFallbackKey] = useState('')
  const [fallback, setFallback] = useState('')
  const [mode, setMode] = useState<CompositionMode>('personal')
  const [sourceOpen, setSourceOpen] = useState(false)
  const [brandId, setBrandId] = useState(0)
  const brands = useQuery(() => mode === 'branded' ? call<BrandProfile[]>('brand_profiles_list') : Promise.resolve([]), [mode])
  const brand = brands.value?.find((item) => item.id === brandId)
  function insert(token: string, target: 'subject' | 'rich' | 'plain') {
    if (target === 'rich') { editorRef.current?.chain().focus().insertContent({ type: 'text', text: token }).run(); return }
    const element = (target === 'subject' ? subjectRef : plainRef).current
    const value = target === 'subject' ? source.subject : (source.body.plain ?? '')
    const start = element?.selectionStart ?? value.length
    const end = element?.selectionEnd ?? start
    const result = value.slice(0, start) + token + value.slice(end)
    onChange(target === 'subject' ? { ...source, subject: result } : { ...source, body: { ...source.body, plain: result } })
    requestAnimationFrame(() => {
      const next = (target === 'subject' ? subjectRef : plainRef).current
      next?.focus()
      next?.setSelectionRange(start + token.length, start + token.length)
    })
  }
  function insertOptOut() {
    const text = 'To opt out, reply “unsubscribe”.'
    onChange({ ...source, body: {
      rich: { ...source.body.rich, content: [...(source.body.rich.content ?? []), { type: 'paragraph', content: [{ type: 'text', text }] }] },
      plain: source.body.plain === null ? null : [source.body.plain, text].filter(Boolean).join('\n\n'),
    } })
  }
  function addLayout() {
    const logo = brand?.details.logo && inlineImage(brand.details.logo)
    const { company, tagline, website } = brand?.details.fields ?? {}
    const accent = emailColor(brand?.details.accent ?? '')
    const secondary = emailColor(brand?.details.secondary ?? '')
    const appearance = (color: string | null) => color ? [{ type: 'textStyle', attrs: { color } }] : undefined
    const heading = (value: string, color: string | null): JSONContent => ({
      type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: value, marks: appearance(color) }],
    })
    const content: JSONContent[] = []
    if (mode === 'branded') {
      if (logo && attachmentCount < 10) content.push({ type: 'paragraph', content: [{ type: 'inlineImage', attrs: logo }] })
      content.push(heading(company || 'Announcement', accent))
      if (tagline) content.push({ type: 'paragraph', content: [{ type: 'text', text: tagline, marks: appearance(secondary) }] })
      content.push({ type: 'horizontalRule' }, { type: 'paragraph' })
      if (website && safeLink(website)) content.push({ type: 'paragraph', content: [{ type: 'text', text: 'Visit our website',
        marks: [{ type: 'link', attrs: { href: website } }, ...(appearance(accent) ?? [])] }] })
    } else {
      content.push(heading('Overview', null), { type: 'paragraph' }, heading('Next steps', null), { type: 'paragraph' })
    }
    const current = source.body.rich.content ?? []
    const existing = current.length === 1 && current[0]?.type === 'paragraph' && !current[0].content?.length ? [] : current
    const layout = mode === 'branded' ? [{ type: 'emailTable', attrs: { accent }, content: [{ type: 'tableRow', content: [
      { type: 'tableCell', attrs: { padding: 12 }, content },
    ] }] }, { type: 'paragraph' }] : content
    const rich = { ...source.body.rich, content: [...existing, ...layout] }
    const image = logo && mode === 'branded' && attachmentCount < 10 ? { digest: logo.digest, displayName: 'Company logo' } : undefined
    onChange({ ...source, body: { ...source.body, rich } }, image)
  }
  return <div className="studio-fields studio-compose-fields">
    <label>Subject<input ref={subjectRef} value={source.subject} readOnly={readOnly} maxLength={2048}
      onChange={(event) => onChange({ ...source, subject: event.target.value })} placeholder="A subject for this message" /></label>
    {source.subject.includes('{{') && <TokenLine value={source.subject} />}
    {!readOnly && <div className="studio-composition">
      <label>Composition style<select value={mode} disabled={sourceOpen} onChange={(event) => setMode(event.target.value as CompositionMode)}>
        <option value="personal">Personal outreach</option><option value="professional">Professional corporate</option>
        <option value="branded">Branded announcement</option>
      </select></label>
      {mode === 'branded' && <label>Brand profile<select value={brandId || ''} disabled={sourceOpen} onChange={(event) => setBrandId(Number(event.target.value))}>
        <option value="">Unbranded</option>{brands.value?.map((item) => <option key={item.id} value={item.id}>{item.name}</option>)}
      </select></label>}
      {mode !== 'personal' && <button type="button" className="data-button" disabled={sourceOpen || Boolean(brand?.details.logo && attachmentCount >= 10)} onClick={addLayout}>Insert layout</button>}
      {mode === 'branded' && brands.error && <p className="studio-error" role="alert">{brands.error}</p>}
    </div>}
    <div className="studio-field-title"><strong>Message body</strong>
      {!readOnly && <div className="studio-inline"><VariablePicker variables={variables} onInsert={insert} allowRich={!sourceOpen} />
        <button type="button" className="data-button" disabled={sourceOpen} onClick={insertOptOut}>Insert opt-out instruction</button></div>}</div>
    <RichField label="Rich-text body" body={source.body} editorRef={editorRef} readOnly={readOnly} formatting={mode === 'personal' ? 'compact' : 'full'}
      onSourceOpen={setSourceOpen} imageLimitReached={attachmentCount >= 10}
      onInlineImage={(rich, reference, asset) => onChange({ ...source, body: { ...source.body, rich } }, reference, asset)}
      onChange={(rich) => onChange({ ...source, body: { ...source.body, rich } })} />
    {!readOnly && <label className="studio-check">
      <input type="checkbox" checked={source.body.plain !== null}
        onChange={(event) => onChange({ ...source, body: { ...source.body, plain: event.target.checked ? '' : null } })} />
      Use a custom plain-text body
    </label>}
    {source.body.plain !== null && <label>Plain-text body<textarea ref={plainRef} value={source.body.plain}
      readOnly={readOnly} onChange={(event) => onChange({ ...source, body: { ...source.body, plain: event.target.value } })} rows={4} /></label>}
    {!readOnly && <details className="studio-disclosure"><summary>Variable fallbacks</summary>
      <p className="data-muted">A fallback fills a missing value. A fallback inside a variable takes precedence.</p>
      <div className="studio-inline">
        <label>Variable<select value={fallbackKey} onChange={(event) => {
          setFallbackKey(event.target.value); setFallback(source.fallbacks[event.target.value] ?? '')
        }}><option value="">Choose a variable</option>
          {variables.map((v) => <option key={v.key} value={v.key}>{v.label}</option>)}
        </select></label>
        <label>Fallback<input maxLength={250} value={fallback} onChange={(event) => setFallback(event.target.value)} /></label>
        <button className="data-button" type="button" disabled={!fallbackKey || !fallback.trim()} onClick={() => {
          onChange({ ...source, fallbacks: { ...source.fallbacks, [fallbackKey]: fallback } })
        }}>Set fallback</button>
      </div>
      {Object.entries(source.fallbacks).map(([key, value]) => <div className="studio-fallback-row" key={key}>
        <span><strong>{variables.find((v) => v.key === key)?.label ?? key}</strong> {value}</span>
        <button className="data-button" type="button" aria-label={'Remove fallback for ' + key} onClick={() => {
          const next = { ...source.fallbacks }; delete next[key]; onChange({ ...source, fallbacks: next })
        }}>Remove</button>
      </div>)}
    </details>}
  </div>
}

function TokenLine({ value }: { value: string }) {
  return <div className="studio-token-line" aria-hidden="true">{value.split(/(\{\{.*?\}\})/g).map((part, index) =>
    part.startsWith('{{') ? <mark className="studio-variable" key={index}>{part}</mark> : <span key={index}>{part}</span>)}</div>
}

export function IssueList({ items, variables, warning = false }: { items: Issue[]; variables?: Variable[]; warning?: boolean }) {
  return items.length ? <ul className={warning ? 'studio-issues studio-warning' : 'studio-issues studio-error'}>
    {items.map((issue, index) => <li key={issue.code + ':' + (issue.field ?? index)}>{describeIssue(issue, variables)}</li>)}
  </ul> : null
}

export function ContactPicker({ label, value, onChange, navigate = false }: {
  label: string; value: number | null; onChange: (id: number | null) => void; navigate?: boolean
}) {
  const [search, setSearch] = useState('')
  const [offset, setOffset] = useState(0)
  const contacts = useQuery(() => call<ContactPage>('contacts_list', {
    input: { search, offset, limit: 25, sort: 'name', descending: false },
  }), [search, offset], 150)
  const rows = contacts.value?.rows ?? []
  const position = rows.findIndex((row) => row.id === value)
  function move(direction: -1 | 1) {
    const next = rows[position + direction]
    if (next) onChange(next.id)
  }
  return <div className="studio-fields studio-contact-picker">
    <label>Search contacts<input value={search} onChange={(event) => { setSearch(event.target.value); setOffset(0) }} /></label>
    <div className="studio-inline">
      <label>{label}<select value={value ?? ''} onChange={(event) => onChange(Number(event.target.value) || null)}>
        <option value="">Choose a contact</option>
        {value !== null && position === -1 && <option value={value}>Selected contact</option>}
        {rows.map((row) => <option key={row.id} value={row.id}>{row.organization ? row.organization + ' · ' : ''}{row.email}</option>)}
      </select></label>
      {navigate && <div className="studio-inline"><button className="data-button" type="button" disabled={position <= 0}
        onClick={() => move(-1)}>Previous recipient</button><button className="data-button" type="button"
        disabled={position + 1 >= rows.length} onClick={() => move(1)}>Next recipient</button></div>}
    </div>
    {(contacts.value?.total ?? 0) > 25 && <div className="studio-inline"><button className="data-button" type="button" disabled={offset === 0}
      onClick={() => setOffset(offset - 25)}>Previous contacts</button><button className="data-button" type="button"
      disabled={offset + 25 >= (contacts.value?.total ?? 0)} onClick={() => setOffset(offset + 25)}>More contacts</button></div>}
    {contacts.error && <p className="studio-error" role="alert">{contacts.error}</p>}
  </div>
}

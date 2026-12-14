import { useState } from 'react'
import { Search } from 'lucide-react'
import { starterDraft, starterModes, starterTemplates, type StarterMode } from './starterTemplates'
import type { TemplateDraft } from './model'
import './starter-library.css'

const categories = [...new Set(starterTemplates.map((template) => template.category))]

export function StarterLibrary({ disabled, onUse }: { disabled: boolean; onUse: (input: TemplateDraft) => void }) {
  const [query, setQuery] = useState('')
  const [category, setCategory] = useState('')
  const [selectedId, setSelectedId] = useState<string>(starterTemplates[0].id)
  const [mode, setMode] = useState<StarterMode>('personal')
  const matching = starterTemplates.filter((template) => (!category || template.category === category)
    && [template.name, template.category, template.subject].some((field) => field.toLowerCase().includes(query.trim().toLowerCase())))
  const selected = matching.find((template) => template.id === selectedId) ?? matching[0]
  const draft = selected ? starterDraft(selected, mode) : undefined

  return <section className="starter-library panel" aria-labelledby="starter-library-heading">
    <div className="starter-library-heading">
      <h2 id="starter-library-heading">Starter library</h2>
      <div className="data-toolbar">
        <label className="data-search"><Search size={15} aria-hidden="true" />
          <input type="search" aria-label="Search starter templates" placeholder="Search starter templates" value={query} onChange={(event) => setQuery(event.target.value)} />
        </label>
        <select aria-label="Starter template category" value={category} onChange={(event) => setCategory(event.target.value)}>
          <option value="">All categories</option>
          {categories.map((value) => <option key={value}>{value}</option>)}
        </select>
      </div>
    </div>
    {selected && draft ? <div className="starter-library-layout">
      <ul className="starter-library-list" aria-label="Starter templates">
        {matching.map((template) => <li key={template.id}>
          <button type="button" aria-pressed={template.id === selected.id} onClick={() => setSelectedId(template.id)}>
            <strong>{template.name}</strong><small>{template.category}</small>
          </button>
        </li>)}
      </ul>
      <section aria-label="Starter preview" className="starter-library-preview">
        <div className="starter-library-options data-fields">
          <label>Composition style<select value={mode} onChange={(event) => setMode(event.target.value as StarterMode)}>
            {starterModes.map(({ value, label }) => <option key={value} value={value}>{label}</option>)}
          </select></label>
          <button className="data-button data-primary" type="button" disabled={disabled} onClick={() => onUse(draft)}>Create editable copy</button>
        </div>
        <div className="starter-library-message" data-style={mode}>
          <div className="starter-library-subject"><span>Subject</span><strong>{draft.source.subject}</strong></div>
          {draft.source.body.rich.content?.map((node, index) => {
            const value = node.content?.map((child) => child.text).join('')
            return node.type === 'heading' ? <h3 key={index}>{value}</h3> : <p key={index}>{value}</p>
          })}
        </div>
      </section>
    </div> : <p className="starter-library-empty data-muted">No starter templates match these filters.</p>}
  </section>
}

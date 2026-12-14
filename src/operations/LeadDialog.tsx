import { useState } from 'react'
import { call } from '../data'
import { DataDialog, InlineError } from '../DataDialog'
import { useAction } from './Common'
import type { Lead, LeadDetail, LeadInput } from './model'

type Origin = Partial<Pick<LeadInput, 'email' | 'name' | 'organization' | 'contactId' | 'campaignId' | 'conversationId'>>

export function LeadDialog({ origin, edit, onClose, onSaved }: {
  origin?: Origin; edit?: Lead; onClose: () => void; onSaved: (detail: LeadDetail) => void
}) {
  const [input, setInput] = useState<LeadInput>(() => edit
    ? { id: edit.id, revision: edit.revision, email: '', name: edit.contact, organization: edit.organization, title: edit.title }
    : { email: '', name: '', organization: '', ...origin, title: '' })
  const action = useAction()
  function set(field: 'title' | 'email' | 'name' | 'organization', value: string) {
    setInput((current) => ({ ...current, [field]: value }))
  }
  return <DataDialog title={edit ? 'Edit opportunity' : 'New lead'} onClose={onClose}>
    <form className="ops-form" onSubmit={(event) => {
      event.preventDefault(); void action.run(async () => onSaved(await call<LeadDetail>('ops_save_lead', { input })))
    }}>
      <label>Opportunity name<input autoFocus required maxLength={160} value={input.title} onChange={(e) => set('title', e.target.value)} /></label>
      {!edit && <label>Email<input required={!origin?.contactId && !origin?.conversationId} type="email" maxLength={254}
        readOnly={Boolean(origin?.email || origin?.contactId || origin?.conversationId)} value={input.email} onChange={(e) => set('email', e.target.value)} /></label>}
      {!origin?.contactId && !origin?.conversationId && !edit?.contactId && <>
        <label>Contact name<input value={input.name} maxLength={160} onChange={(e) => set('name', e.target.value)} /></label>
        <label>Organization<input value={input.organization} maxLength={160} onChange={(e) => set('organization', e.target.value)} /></label>
      </>}
      {origin?.conversationId && <p className="data-muted">Attribution uses the original campaign and recipient from this conversation.</p>}
      <InlineError error={action.error} />
      <div className="studio-actions"><button type="button" className="data-button" onClick={onClose}>Cancel</button>
        <button className="data-button data-primary" disabled={action.busy}>{edit ? 'Save changes' : 'Create lead'}</button></div>
    </form>
  </DataDialog>
}

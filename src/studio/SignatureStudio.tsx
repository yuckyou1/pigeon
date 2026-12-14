import { useRef, useState } from 'react'
import type { Editor } from '@tiptap/react'
import { ArrowLeft, Plus } from 'lucide-react'
import { call, message } from '../data'
import { pageLink } from '../routes'
import { ContactPicker, Preview, RichField, VariablePicker } from './Composer'
import { useQuery } from './hooks'
import { DeleteConfirmation } from './Shared'
import { emptyBody, type Account, type Rendered, type SelectedAsset, type Signature, type Variable } from './model'
import './signatureStudio.css'

const contactFields = [
  ['name', 'Full name'], ['title', 'Job title'], ['department', 'Department'], ['company', 'Company name'],
  ['email', 'Business email'], ['phone', 'Primary phone'], ['secondary_phone', 'Secondary phone'],
  ['website', 'Website'], ['address', 'Business address'], ['tagline', 'Tagline'], ['legal', 'Legal disclaimer'],
  ['linkedin', 'LinkedIn URL'], ['facebook', 'Facebook URL'], ['instagram', 'Instagram URL'],
] as const
type Field = typeof contactFields[number][0]
type Fields = Partial<Record<Field, string>>
type Image = { digest: string; alt: string; width: number; height: number }
type SocialLink = { label: string; url: string }
type BrandDetails = { fields: Fields; logo: Image | null; accent: string; secondary: string; links: SocialLink[] }
type Brand = { id: number | null; revision: number | null; name: string; details: BrandDetails }

const presets = [
  ['executive', 'Executive Minimal'], ['corporate', 'Corporate Identity'], ['modern', 'Modern Professional'],
  ['classic', 'Classic Business'], ['compact', 'Compact Outreach'],
] as const
type Preset = typeof presets[number][0]
type Design = {
  brandId: number | null; preset: Preset; layout: 'preset' | 'left' | 'right' | 'stacked';
  font: 'preset' | 'arial' | 'georgia' | 'verdana' | 'tahoma'; fields: Fields; hidden: Field[];
  logo: Image | null; avatar: Image | null; accent: string; links: SocialLink[];
  showLogo: boolean; showSocial: boolean; separator: boolean;
}
type SignatureRecord = { signature: Signature; design: Design | null }
const brandFields = contactFields.filter(([key]) => !['name', 'title', 'department', 'secondary_phone', 'legal'].includes(key))
const blankDesign = (fields: Fields = {}): Design => ({ brandId: null, preset: 'executive', layout: 'preset', font: 'preset',
  fields, hidden: [], logo: null, avatar: null, accent: '', links: [], showLogo: true, showSocial: true, separator: false })
const blankBrand = (): Brand => ({ id: null, revision: null, name: '', details: {
  fields: {}, logo: null, accent: '#334d9e', secondary: '#505a6b', links: [],
} })
const copyName = (value: string) => `${[...value].slice(0, 110).join('')} (copy)`
const toLink = (link: SocialLink) => link.label.trim() || link.url.trim()

export function SignatureStudio() {
  const accounts = useQuery(() => call<{ accounts: Account[] }>('accounts_list'), [])
  const records = useQuery(() => call<SignatureRecord[]>('signature_studio_list'), [])
  const brands = useQuery(() => call<Brand[]>('brand_profiles_list'), [])
  const variables = useQuery(() => call<Variable[]>('studio_variables'), [])
  const [selected, select] = useState<SignatureRecord>()
  const senders = accounts.value?.accounts ?? []
  const main = senders.find((account) => account.defaultSender) ?? senders[0]

  function create() {
    if (!main) return
    select({ signature: { id: null, accountId: main.id, revision: null, name: '', body: emptyBody(), isDefault: false },
      design: blankDesign({ name: main.senderName, email: main.senderEmail }) })
  }
  if (selected) return <SignatureEditor initial={selected} accounts={senders} brands={brands.value ?? []} variables={variables.value ?? []}
    close={() => { select(undefined); records.refresh() }} />

  return <section className="studio-workspace" aria-label="Signature Studio">
    <div className="studio-bar"><h2>Signature Studio</h2><button type="button" className="data-button data-primary" disabled={!main}
      onClick={create}><Plus size={15} aria-hidden="true" /> New signature</button></div>
    {(records.error || accounts.error || brands.error) && <p className="studio-error" role="alert">{records.error || accounts.error || brands.error}</p>}
    {accounts.value && !main && <p className="data-muted">Set up a sender in <a className="data-link" href={pageLink('email-accounts')}>Email Accounts</a> to save signatures.</p>}
    {records.value?.length ? <div className="studio-table-scroll panel"><table className="data-table"><thead><tr><th>Signature</th><th>Sender account</th><th>Use</th><th>Actions</th></tr></thead>
      <tbody>{records.value.map((record) => { const { signature } = record; return <tr key={signature.id}>
        <td><button type="button" className="data-link" onClick={() => select(record)}>{signature.name}</button></td>
        <td>{senders.find((sender) => sender.id === signature.accountId)?.displayName ?? 'Saved account'}</td>
        <td>{signature.isDefault ? 'Account default' : 'Choose manually'}</td>
        <td><button type="button" className="data-button" aria-label={'Duplicate ' + signature.name} onClick={() => select({ ...record,
          signature: { ...signature, name: copyName(signature.name), id: null, revision: null, isDefault: false } })}>Duplicate</button></td>
      </tr> })}</tbody></table></div> : records.value?.length === 0 && main &&
      <div className="panel studio-empty"><h3>Your sign-offs, ready to reuse</h3><p>Create a signature to save your contact details and apply them to future messages.</p></div>}
  </section>
}

function SignatureEditor({ initial, accounts, brands, variables, close }: {
  initial: SignatureRecord; accounts: Account[]; brands: Brand[]; variables: Variable[]; close: () => void
}) {
  const [draft, setDraft] = useState(initial)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const [contactId, selectContact] = useState<number | null>(null)
  const editor = useRef<Editor>(null)
  const signature = draft.signature
  const design = draft.design
  const preview = useQuery(() => call<Rendered>('signature_studio_preview', { input: draft, contactId }), [draft, contactId], 220)
  const brand = brands.find((item) => item.id === design?.brandId)
  function edit<K extends keyof Signature>(key: K, value: Signature[K]) {
    setDraft((current) => ({ ...current, signature: { ...current.signature, [key]: value } }))
  }
  function editDesign<K extends keyof Design>(key: K, value: Design[K]) {
    setDraft((current) => ({ ...current, design: { ...(current.design ?? blankDesign()), [key]: value } }))
  }
  async function save(remove = false) {
    setBusy(true); setError('')
    try {
      if (remove) await call('signature_delete', { id: signature.id, expected: signature.revision })
      else await call('signature_studio_save', { input: { ...draft, design: design && { ...design, links: design.links.filter(toLink) } } })
      close()
    } catch (failure) { setError(message(failure)) }
    finally { setBusy(false) }
  }
  return <section className="studio-workspace" aria-label="Edit signature">
    <div className="studio-bar"><button type="button" className="data-button" disabled={busy} onClick={close}>
      <ArrowLeft size={15} aria-hidden="true" /> Signature Studio</button>
      <div className="studio-actions">{signature.id && <DeleteConfirmation noun="signature" onDelete={() => { if (!busy) void save(true) }} />}
        <button type="button" className="data-button data-primary" disabled={busy || !signature.name.trim()} onClick={() => void save()}>
          {busy ? 'Saving…' : 'Save signature'}</button></div></div>
    {error && <p className="studio-error" role="alert">{error}</p>}
    <div className="signature-studio-layout">
      <fieldset className="panel studio-pane studio-fields" disabled={busy}>
        <legend>Signature settings</legend>
        <div className="signature-field-grid">
          <label>Signature name<input maxLength={128} value={signature.name} onChange={(e) => edit('name', e.target.value)} /></label>
          <label>Sender account<select value={signature.accountId} disabled={signature.id !== null} onChange={(e) => edit('accountId', Number(e.target.value))}>
            {accounts.map((a) => <option key={a.id} value={a.id}>{a.displayName}</option>)}</select></label>
        </div>
        <label className="studio-check"><input type="checkbox" checked={signature.isDefault} onChange={(e) => edit('isDefault', e.target.checked)} /> Default for this sender</label>
        {design ? <>
          <details className="studio-disclosure" open><summary>Design and branding</summary><div className="studio-fields">
            <label>Signature preset<select value={design.preset} onChange={(e) => editDesign('preset', e.target.value as Preset)}>
              {presets.map(([key, title]) => <option key={key} value={key}>{title}</option>)}</select></label>
            <label>Brand profile<select value={design.brandId ?? ''} onChange={(e) => editDesign('brandId', Number(e.target.value) || null)}>
              <option value="">Unbranded</option>{brands.map((profile) => <option key={profile.id} value={profile.id ?? ''}>{profile.name}</option>)}</select></label>
            {design.brandId && <p className="data-muted">Empty company fields use the profile. Clear a field’s Include box to hide it.</p>}
            <div className="signature-field-grid">
              <label>Image layout<select value={design.layout} onChange={(e) => editDesign('layout', e.target.value as Design['layout'])}>
                <option value="preset">Use preset layout</option><option value="left">Images on the left</option>
                <option value="right">Images on the right</option><option value="stacked">Images above text</option>
              </select></label>
              <label>Font<select value={design.font} onChange={(e) => editDesign('font', e.target.value as Design['font'])}>
                <option value="preset">Use preset font</option><option value="arial">Arial</option><option value="georgia">Georgia</option>
                <option value="verdana">Verdana</option><option value="tahoma">Tahoma</option></select></label>
            </div>
            <Color label="Accent color" value={design.accent || brand?.details.accent || '#334d9e'} change={(value) => editDesign('accent', value)} />
            {design.accent && <button className="data-button studio-fit" type="button" onClick={() => editDesign('accent', '')}>Use profile or preset color</button>}
            <label className="studio-check"><input type="checkbox" checked={design.separator} onChange={(e) => editDesign('separator', e.target.checked)} /> Add a rule before contact details</label>
            <label className="studio-check"><input type="checkbox" checked={design.showLogo} onChange={(e) => editDesign('showLogo', e.target.checked)} /> Show company logo</label>
            {design.showLogo && <ImageField label="Company logo" value={design.logo} change={(image) => editDesign('logo', image)} />}
            <ImageField label="Profile photo" value={design.avatar} change={(image) => editDesign('avatar', image)} />
          </div></details>
          <details className="studio-disclosure"><summary>Contact details</summary>
            <Fields fields={design.fields} selected={contactFields.filter(([key]) => !['linkedin', 'facebook', 'instagram'].includes(key))}
              inherited={brand?.details.fields} hidden={design.hidden} toggle={(key) => editDesign('hidden', design.hidden.includes(key)
                ? design.hidden.filter((item) => item !== key) : [...design.hidden, key])}
              change={(key, value) => editDesign('fields', { ...design.fields, [key]: value })} /></details>
          <details className="studio-disclosure"><summary>Social links</summary><div className="studio-fields">
            <label className="studio-check"><input type="checkbox" checked={design.showSocial} onChange={(e) => editDesign('showSocial', e.target.checked)} /> Show social links</label>
            {design.showSocial && <><Fields fields={design.fields} selected={contactFields.filter(([key]) => ['linkedin', 'facebook', 'instagram'].includes(key))}
              inherited={brand?.details.fields} hidden={design.hidden} toggle={(key) => editDesign('hidden', design.hidden.includes(key)
                ? design.hidden.filter((item) => item !== key) : [...design.hidden, key])}
              change={(key, value) => editDesign('fields', { ...design.fields, [key]: value })} />
              <SocialLinks links={design.links} change={(links) => editDesign('links', links)} /></>}
          </div></details>
        </> : <button type="button" className="data-button studio-fit" onClick={() => setDraft({ ...draft, design: blankDesign() })}>Add professional layout</button>}
        <details className="studio-disclosure" open={!design}><summary>{design ? 'Custom formatted text' : 'Signature content'}</summary><div className="studio-fields">
          <VariablePicker variables={variables} allowSubject={false} allowPlain={false}
            onInsert={(token) => editor.current?.chain().focus().insertContent({ type: 'text', text: token }).run()} />
          <RichField body={signature.body} editorRef={editor} label="Custom signature text" onChange={(rich) => edit('body', { ...signature.body, rich })} />
          <label className="studio-check"><input type="checkbox" checked={signature.body.plain !== null}
            onChange={(e) => edit('body', { ...signature.body, plain: e.target.checked ? '' : null })} /> Replace the generated plain-text signature</label>
          {signature.body.plain !== null && <label>Plain-text signature<textarea rows={4} value={signature.body.plain} onChange={(e) => edit('body', { ...signature.body, plain: e.target.value })} /></label>}
        </div></details>
      </fieldset>
      <aside className="signature-studio-preview"><ContactPicker label="Signature preview contact" value={contactId} onChange={selectContact} navigate />
        <Preview label="Signature preview" rendered={preview.value} variables={variables} error={preview.error} /></aside>
    </div>
  </section>
}

export function BrandStudio() {
  const records = useQuery(() => call<Brand[]>('brand_profiles_list'), [])
  const [draft, edit] = useState<Brand>()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  function close() { edit(undefined); setError(''); records.refresh() }
  function editDetails<K extends keyof BrandDetails>(key: K, value: BrandDetails[K]) {
    edit((current) => current && ({ ...current, details: { ...current.details, [key]: value } }))
  }
  async function save(remove = false) {
    if (!draft) return
    setBusy(true); setError('')
    try {
      if (remove) await call('brand_profile_delete', { id: draft.id, expected: draft.revision })
      else await call('brand_profile_save', { input: { ...draft, details: { ...draft.details, links: draft.details.links.filter(toLink) } } })
      close()
    } catch (failure) { setError(remove && failure === 'conflict' ? 'This profile is still used by a signature, or it changed. Check linked signatures and try again.' : message(failure)) }
    finally { setBusy(false) }
  }
  return <section className="studio-workspace" aria-label="Company branding">
    <div className="studio-bar"><h2>Company branding</h2>{draft ? <div className="studio-actions">
      <button type="button" className="data-button" disabled={busy} onClick={close}>Back to profiles</button>
      {draft.id && <DeleteConfirmation noun="profile" onDelete={() => { if (!busy) void save(true) }} />}
      <button type="button" className="data-button data-primary" disabled={busy || !draft.name.trim()} onClick={() => void save()}>Save profile</button>
    </div> : <button type="button" className="data-button data-primary" onClick={() => edit(blankBrand())}><Plus size={15} aria-hidden="true" /> New profile</button>}</div>
    {(error || records.error) && <p className="studio-error" role="alert">{error || records.error}</p>}
    {draft ? <div className="signature-studio-layout">
      <fieldset className="panel studio-pane studio-fields" disabled={busy}><legend>Brand profile</legend>
        <label>Profile name<input maxLength={128} value={draft.name} onChange={(e) => edit({ ...draft, name: e.target.value })} /></label>
        <ImageField label="Company logo" value={draft.details.logo} change={(image) => editDetails('logo', image)} />
        <div className="signature-field-grid"><Color label="Accent color" value={draft.details.accent} change={(v) => editDetails('accent', v)} />
          <Color label="Secondary color" value={draft.details.secondary} change={(v) => editDetails('secondary', v)} /></div>
        <Fields selected={brandFields} fields={draft.details.fields} change={(key, value) => editDetails('fields', { ...draft.details.fields, [key]: value })} />
        <SocialLinks links={draft.details.links} change={(links) => editDetails('links', links)} />
      </fieldset>
      <aside className="signature-studio-preview panel studio-pane" aria-label="Brand profile preview"><h3>Brand preview</h3>
        <div className="signature-brand-example" style={{ borderColor: draft.details.accent, color: draft.details.secondary }}>
          {draft.details.logo && <LogoPreview value={draft.details.logo} />}
          {draft.details.fields.company && <strong style={{ color: draft.details.accent }}>{draft.details.fields.company}</strong>}
          {['tagline', 'website', 'email', 'phone', 'address'].map((key) => draft.details.fields[key as Field] && <span key={key}>{draft.details.fields[key as Field]}</span>)}
        </div>
      </aside>
    </div> : records.value?.length ? <div className="studio-table-scroll panel"><table className="data-table"><thead><tr><th>Profile</th><th>Company</th><th>Actions</th></tr></thead>
      <tbody>{records.value.map((profile) => <tr key={profile.id}><td><button className="data-link" type="button" onClick={() => edit(profile)}>{profile.name}</button></td>
        <td>{profile.details.fields.company || '—'}</td><td><button type="button" className="data-button" aria-label={'Duplicate ' + profile.name}
          onClick={() => edit({ ...profile, name: copyName(profile.name), id: null, revision: null })}>Duplicate</button></td></tr>)}</tbody></table></div> :
      records.value?.length === 0 && <div className="panel studio-empty"><h3>Make a reusable brand profile</h3>
        <p>Save company details, a logo and colors to use in signatures and branded emails.</p></div>}
  </section>
}

function Fields({ selected, fields, inherited, hidden, toggle, change }: {
  selected: readonly (readonly [Field, string])[]; fields: Fields; inherited?: Fields; hidden?: Field[];
  toggle?: (key: Field) => void; change: (key: Field, value: string) => void
}) {
  return <div className="signature-field-grid">{selected.map(([key, title]) => <div key={key} className="signature-field">
    <label>{title}<input maxLength={key === 'legal' ? 1024 : 512} value={fields[key] ?? ''} placeholder={inherited?.[key]}
      disabled={hidden?.includes(key)} onChange={(e) => change(key, e.target.value)} /></label>
    {toggle && <label className="studio-check"><input type="checkbox" checked={!hidden?.includes(key)} onChange={() => toggle(key)} /> Include {title.toLowerCase()}</label>}
  </div>)}</div>
}

function Color({ label, value, change }: { label: string; value: string; change: (value: string) => void }) {
  return <label className="signature-color">{label}<span><input aria-label={label} type="color" value={value} onChange={(e) => change(e.target.value)} /> {value.toUpperCase()}</span></label>
}

function SocialLinks({ links, change }: { links: SocialLink[]; change: (value: SocialLink[]) => void }) {
  return <div className="studio-fields"><strong>Additional links</strong>{links.map((link, index) => <div className="signature-field-grid" key={index}>
    <label>Link label {index + 1}<input maxLength={48} value={link.label} onChange={(e) => change(links.map((item, i) => i === index ? { ...item, label: e.target.value } : item))} /></label>
    <label>Link URL {index + 1}<input maxLength={512} value={link.url} onChange={(e) => change(links.map((item, i) => i === index ? { ...item, url: e.target.value } : item))} /></label>
    <button className="data-button studio-fit" type="button" onClick={() => change(links.filter((_, i) => i !== index))}>Remove link {index + 1}</button>
  </div>)}<button type="button" className="data-button studio-fit" disabled={links.length >= 6} onClick={() => change([...links, { label: '', url: '' }])}>Add link</button></div>
}

const isSafeImage = (url: string) => /^data:image\/(?:jpeg|png);base64,[A-Za-z0-9+/=]+$/.test(url)
function LogoPreview({ value }: { value: Image }) {
  const data = useQuery(() => call<string>('attachment_inline_preview', { digest: value.digest }), [value.digest])
  return data.value && isSafeImage(data.value) ? <img src={data.value} alt={value.alt} width={value.width} height={value.height} /> : null
}

function ImageField({ label, value, change }: { label: string; value: Image | null; change: (value: Image | null) => void }) {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  async function choose() {
    setBusy(true); setError('')
    try {
      const selected = await call<SelectedAsset[]>('attachments_pick', { inline: true })
      const file = selected[0]
      if (selected.length !== 1 || !file || !['image/png', 'image/jpeg'].includes(file.asset.mediaType) || file.asset.bytes > 1024 * 1024) {
        setError('Choose one PNG or JPEG image up to 1 MiB.'); return
      }
      const preview = await call<string>('attachment_inline_preview', { digest: file.asset.digest })
      if (!isSafeImage(preview)) throw new Error('This image could not be displayed.')
      const probe = new window.Image()
      probe.src = preview
      await probe.decode()
      const scale = 96 / Math.max(probe.naturalWidth, probe.naturalHeight)
      change({ digest: file.asset.digest, alt: label, width: Math.max(16, Math.round(probe.naturalWidth * scale)), height: Math.max(16, Math.round(probe.naturalHeight * scale)) })
    } catch (failure) { if (failure !== 'cancelled') setError(message(failure)) }
    finally { setBusy(false) }
  }
  return <div className="signature-image-field"><div className="studio-inline"><strong>{label}</strong>
    <button type="button" className="data-button" onClick={() => void choose()} disabled={busy}>{value ? 'Replace ' : 'Choose '}{label.toLowerCase()}</button>
    {value && <button type="button" className="data-button" onClick={() => change(null)}>Remove {label.toLowerCase()}</button>}</div>
    {value && <><LogoPreview value={value} /><label>{label} alternative text<input maxLength={256} value={value.alt} onChange={(e) => change({ ...value, alt: e.target.value })} /></label>
      <div className="signature-field-grid"><label>{label} width<input type="number" min={16} max={400} value={value.width}
        onChange={(e) => change({ ...value, width: Number(e.target.value) })} /></label>
        <label>{label} height<input type="number" min={16} max={400} value={value.height}
          onChange={(e) => change({ ...value, height: Number(e.target.value) })} /></label></div></>}
    {error && <p className="studio-error" role="alert">{error}</p>}
  </div>
}

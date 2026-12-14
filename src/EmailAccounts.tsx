import { useEffect, useRef, useState, type FormEvent } from 'react'
import { Mails, Plus, ShieldCheck } from 'lucide-react'
import { call, message } from './data'
import { DataDialog, InlineError } from './DataDialog'
import { routeQuery } from './routes'

type Protocol = 'smtp' | 'imap'
type Security = 'tls' | 'start_tls'
type Health = 'configured' | 'verified' | 'failed' | 'unknown'
type Preset = 'custom' | 'gmail' | 'outlook' | 'zoho' | 'cpanel'
type Provider = Preset | 'workspace'
type Endpoint = { host: string; port: number; security: Security; username: string }
type EndpointView = Endpoint & {
  hasCredential: boolean; health: Health; lastVerifiedAtMs?: number; lastTestAtMs?: number; failure?: string; capabilities: string[]
}
type Account = {
  id: number; revision: number; displayName: string; senderName: string; senderEmail: string; replyTo: string
  preset: Preset; defaultSender: boolean; smtp: EndpointView; imap: EndpointView
}
type AccountsView = { accounts: Account[]; cleanupPending: number }
type AccountDraft = Pick<Account, 'displayName' | 'senderName' | 'senderEmail' | 'replyTo' | 'preset'> & {
  smtp: Endpoint; imap: Endpoint
}
const providers: Record<Provider, { label: string; smtp: string; imap: string; security: Security; description: string }> = {
  custom: { label: 'Custom SMTP and IMAP', smtp: '', imap: '', security: 'tls', description: 'Use the hostnames and ports supplied by your provider.' },
  gmail: { label: 'Gmail (personal)', smtp: 'smtp.gmail.com', imap: 'imap.gmail.com', security: 'start_tls', description: 'For personal Google accounts that can create an app password.' },
  workspace: { label: 'Google Workspace', smtp: 'smtp.gmail.com', imap: 'imap.gmail.com', security: 'start_tls', description: 'Ask your administrator to confirm that IMAP and app passwords are permitted. OAuth-only accounts are unsupported.' },
  outlook: { label: 'Microsoft Outlook.com', smtp: 'smtp-mail.outlook.com', imap: 'outlook.office365.com', security: 'start_tls', description: 'Outlook.com and OAuth-only Microsoft 365 mailboxes are unsupported in this version.' },
  zoho: { label: 'Zoho Mail', smtp: '', imap: '', security: 'tls', description: 'Copy the hostnames shown in your Zoho account. They depend on your region and plan. Confirm IMAP and app-password availability.' },
  cpanel: { label: 'Business webmail', smtp: '', imap: '', security: 'tls', description: 'Find Secure Settings under Connect Devices or Set Up Mail Client, or request the settings from your mail host.' },
}
const providerOrder: Provider[] = ['gmail', 'workspace', 'zoho', 'cpanel', 'custom', 'outlook']
const healthLabel: Record<Health, string> = { configured: 'Configured', verified: 'Verified', failed: 'Failed', unknown: 'Unknown' }
const verificationTime = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' })

function startingDraft(provider: Provider): AccountDraft {
  const values = providers[provider]
  return {
    displayName: '', senderName: '', senderEmail: '', replyTo: '', preset: provider === 'workspace' ? 'gmail' : provider,
    smtp: { host: values.smtp, port: values.security === 'tls' ? 465 : 587, security: values.security, username: '' },
    imap: { host: values.imap, port: 993, security: 'tls', username: '' },
  }
}
function metadata(endpoint: Endpoint): Endpoint {
  return { host: endpoint.host, port: endpoint.port, security: endpoint.security, username: endpoint.username }
}

function AccountWizard({ account, close, saved }: { account?: Account; close: () => void; saved: () => void }) {
  const [provider, setProvider] = useState<Provider>(account?.preset ?? 'gmail')
  const [step, setStep] = useState<'preset' | 'configuration' | 'credentials'>(account ? 'configuration' : 'preset')
  const [draft, setDraft] = useState<AccountDraft>(() => account ? {
    displayName: account.displayName, senderName: account.senderName, senderEmail: account.senderEmail, replyTo: account.replyTo,
    preset: account.preset, smtp: metadata(account.smtp), imap: metadata(account.imap),
  } : startingDraft('gmail'))
  const [customGoogleCredentials, setCustomGoogleCredentials] = useState(false)
  const google = provider === 'gmail' || provider === 'workspace'
  const sharedGooglePassword = google && !account && !customGoogleCredentials && draft.smtp.username === draft.imap.username
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const accountName = useRef<HTMLInputElement>(null)
  const credentialForm = useRef<HTMLFormElement>(null)
  useEffect(() => {
    if (step === 'configuration') accountName.current?.focus()
    if (step === 'credentials') credentialForm.current?.querySelector<HTMLInputElement>('input[type=password]')?.focus()
  }, [step])
  function configure(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const form = new FormData(event.currentTarget)
    const value = (key: string) => String(form.get(key) ?? '')
    const senderEmail = value('senderEmail').trim()
    const endpoint = (name: Protocol): Endpoint => ({
      host: value(name + 'Host').trim() || providers[provider][name], port: Number(value(name + 'Port')),
      security: value(name + 'Security') as Security,
      username: value(name + 'Username').trim(),
    })
    setDraft({ preset: draft.preset, displayName: value('displayName'), senderName: value('senderName'), senderEmail,
      replyTo: value('replyTo'), smtp: endpoint('smtp'), imap: endpoint('imap') })
    setError(''); setStep('credentials')
  }
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const element = event.currentTarget
    const form = new FormData(element)
    const appPassword = sharedGooglePassword ? String(form.get('appPassword') ?? '').replace(/\s/g, '') || null : null
    const operation = call('account_save', { input: { ...draft, id: account?.id, revision: account?.revision,
      smtp: { ...draft.smtp, username: draft.smtp.username || draft.senderEmail },
      imap: { ...draft.imap, username: draft.imap.username || draft.senderEmail },
      smtpPassword: sharedGooglePassword ? appPassword : form.get('smtpPassword') || null,
      imapPassword: sharedGooglePassword ? appPassword : form.get('imapPassword') || null,
    } })
    element.reset()
    form.delete('smtpPassword'); form.delete('imapPassword'); form.delete('appPassword')
    setBusy(true); setError('')
    void operation.then(saved, (cause) => setError(message(cause))).finally(() => setBusy(false))
  }
  return <DataDialog title={account ? 'Edit email account' : 'Add email account'} wide onClose={() => { if (!busy) close() }}>
    <ol className="wizard-steps" aria-label="Account setup steps">{([['preset', 'Provider'], ['configuration', 'Configuration'], ['credentials', 'Credentials']] as const).map(([value, label]) =>
      <li key={value} aria-current={step === value ? 'step' : undefined}>{label}</li>)}</ol>
    {step === 'preset' && <>
      <div className="provider-options">{providerOrder.map((value) => <label key={value}>
        <input type="radio" name="provider" checked={provider === value} onChange={() => setProvider(value)} />
        <span><strong>{providers[value].label}</strong><small>{providers[value].description}</small></span>
      </label>)}</div>
      <div className="data-actions"><button className="data-button data-primary" disabled={provider === 'outlook'} onClick={() => {
        setDraft(startingDraft(provider)); setCustomGoogleCredentials(false); setStep('configuration')
      }}>Configure account</button></div>
    </>}
    {step === 'configuration' && <form onSubmit={configure} onInvalid={(event) => {
      if (event.target instanceof HTMLElement) {
        const details = event.target.closest('details')
        if (details) details.open = true
      }
    }}>
      <p className="data-muted">{providers[provider].description}</p>
      <div className="data-fields">
        <label>Account name<input ref={accountName} name="displayName" required maxLength={128} defaultValue={draft.displayName} /></label>
        <label>Sender email<input name="senderEmail" inputMode="email" required maxLength={254} defaultValue={draft.senderEmail} /></label>
        <label>Sender display name<input name="senderName" maxLength={128} defaultValue={draft.senderName} /></label>
        <label>Reply-to email<input name="replyTo" inputMode="email" maxLength={254} defaultValue={draft.replyTo} /></label>
      </div>
      <details className="account-advanced" open={!google || !!account}>
        <summary>Advanced server settings</summary>
        <div className="data-fields protocol-grid">{(['smtp', 'imap'] as const).map((protocol) => {
        const title = protocol.toUpperCase()
        const current = draft[protocol]
        return <fieldset key={protocol} className="protocol-fields"><legend>{protocol === 'smtp' ? 'Outgoing · SMTP' : 'Incoming · IMAP'}</legend>
          <label className="data-full">{title} hostname<input name={protocol + 'Host'} required={!google} maxLength={253} defaultValue={current.host} /></label>
          <label>Port<input aria-label={title + ' port'} type="number" min={1} max={65535} required name={protocol + 'Port'} defaultValue={current.port} /></label>
          <label>Security<select aria-label={title + ' security'} name={protocol + 'Security'} defaultValue={current.security}><option value="tls">Implicit TLS</option><option value="start_tls">STARTTLS</option></select></label>
          <label className="data-full">{title} username<input name={protocol + 'Username'} required={!google} maxLength={256}
            defaultValue={current.username} placeholder={google ? 'Uses your sender email when blank' : undefined} /></label>
        </fieldset>
      })}</div></details>
      <div className="data-actions">{!account && <button type="button" className="data-button" onClick={() => setStep('preset')}>Back</button>}<button className="data-button data-primary">Continue to credentials</button></div>
    </form>}
    {step === 'credentials' && <form ref={credentialForm} onSubmit={save} autoComplete="off">
      <div className="account-info"><ShieldCheck size={20} /><p>Passwords and app passwords go to your operating system credential store. The connection tests verify access without sending mail or downloading messages.</p></div>
      {google && <ol className="account-help">
        <li>In your Google Account, open Security and enable 2-Step Verification.</li>
        <li>Open App passwords and create one for Pigeon if the option is available.</li>
        <li>Enter the app password here. After saving, select Test both connections.</li>
      </ol>}
      {google && <p className="data-muted">If App passwords is unavailable or your administrator requires OAuth, use a compatible mailbox.</p>}
      <fieldset className="data-fields" disabled={busy}>
        {sharedGooglePassword ? <label>Google app password<input name="appPassword" type="password" maxLength={64} autoComplete="new-password" spellCheck={false} /></label> : <>
          <label>SMTP password<input name="smtpPassword" type="password" maxLength={1024} autoComplete="new-password" spellCheck={false} /></label>
          <label>IMAP password<input name="imapPassword" type="password" maxLength={1024} autoComplete="new-password" spellCheck={false} /></label>
        </>}
      </fieldset>
      {google && !account && draft.smtp.username === draft.imap.username && <label className="studio-check">
        <input type="checkbox" disabled={busy} checked={customGoogleCredentials} onChange={(event) => setCustomGoogleCredentials(event.target.checked)} />Use separate passwords for outgoing and incoming mail
      </label>}
      <p className="data-muted">{account ? 'Leave a password blank to keep it only if that endpoint is unchanged.' : 'You can add passwords later. Verification requires a credential for each endpoint.'}</p>
      <InlineError error={error} />
      <div className="data-actions"><button type="button" className="data-button" disabled={busy} onClick={() => { setStep('configuration'); setError('') }}>Back</button><button className="data-button data-primary" disabled={busy}>{busy ? 'Saving account…' : 'Save account'}</button></div>
    </form>}
  </DataDialog>
}

export function EmailAccounts() {
  const [view, setView] = useState<AccountsView>()
  const [error, setError] = useState('')
  const [busy, setBusy] = useState('')
  const [wizard, setWizard] = useState<Account | 'new' | undefined>(() => routeQuery().get('setup') === 'account' ? 'new' : undefined)
  const [removing, setRemoving] = useState<Account>()
  useEffect(() => {
    let live = true
    void call<AccountsView>('accounts_list').then((value) => {
      if (live) {
        setView(value)
        const id = Number(routeQuery().get('id'))
        if (id) setWizard(value.accounts.find((item) => item.id === id))
      }
    }, (cause) => { if (live) setError(message(cause)) })
    return () => { live = false }
  }, [])
  async function reload() { setView(await call<AccountsView>('accounts_list')) }
  async function run(label: string, operation: () => Promise<unknown>) {
    setBusy(label); setError('')
    try { await operation(); await reload() } catch (cause) { setError(message(cause)) } finally { setBusy('') }
  }
  return <section aria-label="Email account workspace">
    <div className="data-toolbar contacts-top">
      <p className="data-muted data-grow">Configure sender identities and verify mailbox access.</p>
      <button className="data-button data-primary" type="button" disabled={!!busy} onClick={() => setWizard('new')}><Plus size={16} />Add account</button>
    </div>
    <InlineError error={error} />
    {!!view?.cleanupPending && <div className="data-confirm"><p>{view.cleanupPending} credential {view.cleanupPending === 1 ? 'entry needs' : 'entries need'} cleanup in the operating system credential store.</p>
      <button className="data-button" disabled={!!busy} onClick={() => { void run('Cleaning up credentials…', () => call('account_retry_cleanup')) }}>Retry credential cleanup</button>
    </div>}
    {busy && <p className="data-muted" role="status">{busy}</p>}
    <div className="account-list">
      {view?.accounts.map((account) => <article className="panel account-panel" key={account.id}>
        <header className="panel-heading">
          <div className="data-grow"><h2>{account.displayName}</h2><p className="data-muted">{account.senderEmail}{account.defaultSender ? ' · Default sender' : ''}</p></div>
          {account.smtp.hasCredential && account.imap.hasCredential && <button className="data-button" disabled={!!busy} onClick={() => {
            void run('Testing outgoing and incoming mail…', async () => {
              await call('account_verify', { id: account.id, protocol: 'smtp' })
              await call('account_verify', { id: account.id, protocol: 'imap' })
            })
          }}>Test both connections</button>}
          <button className="data-button" disabled={!!busy} onClick={() => setWizard(account)}>Edit</button>
          {!account.defaultSender && <button className="data-button" disabled={!!busy} onClick={() => { void run('Updating default sender…', () => call('account_default', { id: account.id })) }}>Make default</button>}
          <button className="data-button" disabled={!!busy} onClick={() => setRemoving(account)}>Remove</button>
        </header>
        <div className="account-endpoints">{(['smtp', 'imap'] as const).map((protocol) => {
          const value = account[protocol]
          const title = protocol.toUpperCase()
          return <div key={protocol} aria-label={title + ' health'} className="account-endpoint">
            <div className="data-toolbar"><strong className="data-grow">{protocol === 'smtp' ? 'Outgoing mail' : 'Incoming mail'}</strong><span className={'account-health health-' + value.health}>{healthLabel[value.health]}</span></div>
            <p className="data-muted">{value.host}:{value.port} · {value.security === 'tls' ? 'Implicit TLS' : 'STARTTLS'}</p>
            <p className="data-muted">{value.hasCredential ? 'Credential stored' : 'Credential needed'}{value.lastVerifiedAtMs ? <> · Last verified <time dateTime={new Date(value.lastVerifiedAtMs).toISOString()}>{verificationTime.format(value.lastVerifiedAtMs)}</time></> : null}</p>
            {value.capabilities.length > 0 && <p className="data-muted">Capabilities: {value.capabilities.join(', ')}</p>}
            {value.failure && <p className="data-warning">{message(value.failure)}</p>}
            <button className="data-button" disabled={!!busy} onClick={() => { void run('Testing ' + title + '…', () => call('account_verify', { id: account.id, protocol })) }}>Test {title}</button>
          </div>
        })}</div>
      </article>)}
      {(!view || !view.accounts.length) && <div className="panel"><div className="empty-state"><span className="empty-icon"><Mails size={21} /></span>
        <h2>{!view ? error ? 'Accounts unavailable' : 'Loading email accounts…' : 'No email accounts yet'}</h2>{view && <p>Add a provider to check SMTP and IMAP access.</p>}</div></div>}
    </div>
    {wizard && <AccountWizard account={wizard === 'new' ? undefined : wizard} close={() => setWizard(undefined)} saved={() => { setWizard(undefined); void run('Loading accounts…', async () => {}) }} />}
    {removing && <DataDialog title="Remove email account?" onClose={() => setRemoving(undefined)}>
      <p>{removing.displayName} and its saved credentials will be removed from Pigeon.</p>
      <div className="data-actions"><button className="data-button" onClick={() => setRemoving(undefined)}>Cancel</button><button className="data-button data-danger" onClick={() => {
        setRemoving(undefined); void run('Removing account…', () => call('account_remove', { id: removing.id, revision: removing.revision, confirmed: true }))
      }}>Confirm removal</button></div>
    </DataDialog>}
  </section>
}

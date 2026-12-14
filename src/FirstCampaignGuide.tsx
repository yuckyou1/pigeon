import { useEffect, useState } from 'react'
import { BookOpen, Check } from 'lucide-react'
import { call } from './data'
import { pageLink, routeQuery } from './routes'
import type { CampaignSummary, TemplateSummary } from './studio/model'

const storageKey = 'pigeon.first-campaign-guide'
const reviewStorageKey = 'pigeon.first-campaign-guide.reviews'
type GuideMode = 'welcome' | 'active' | 'skipped' | 'finished'
type Review = 'workspace' | 'safeguards'
type AccountProgress = {
  accounts: { smtp: { health: string }; imap: { health: string } }[]
}

function initialMode(): GuideMode {
  if (routeQuery().get('setup') === '1') return 'active'
  try {
    const saved = window.localStorage.getItem(storageKey)
    if (saved === 'active' || saved === 'skipped' || saved === 'finished') return saved
  } catch { /* The guide remains usable when local WebView storage is unavailable. */ }
  return 'welcome'
}

type WorkspaceStep = 'account' | 'verified' | 'signature' | 'branding' | 'contacts' | 'template' | 'campaign'
type Step = { title: string; body: string } & (
  { review: Review } | { id: WorkspaceStep; href: string; action: string; optional?: boolean }
)
const steps: Step[] = [
  { review: 'workspace', title: 'Understand local storage', body: 'Pigeon keeps your workspace on this computer. Protect its backups and configure your own mailbox.' },
  { id: 'account', title: 'Choose a provider and add an email account', body: 'Use a provider preset or the secure settings from your mail host.', href: pageLink('email-accounts', { setup: 'account' }), action: 'Add email account' },
  { id: 'verified', title: 'Test outgoing and incoming mail', body: 'Run both connection tests from Email Accounts. The tests send no messages.', href: pageLink('email-accounts'), action: 'Test connections' },
  { id: 'signature', title: 'Create a signature', body: 'Create a reusable sign-off and choose a default for the sender account.', href: pageLink('settings', { view: 'signature-studio' }), action: 'Open Signature Studio', optional: true },
  { id: 'branding', title: 'Set up company branding', body: 'Save company details, colors and a logo for branded messages.', href: pageLink('settings', { view: 'branding' }), action: 'Open Branding', optional: true },
  { id: 'contacts', title: 'Import your contacts', body: 'Choose an Excel or CSV file, map its columns, then review duplicates and exclusions.', href: pageLink('contacts', { setup: 'import' }), action: 'Import contacts' },
  { id: 'template', title: 'Create a personalized template', body: 'Start with a reusable draft or write your own. Preview the message and save a version.', href: pageLink('templates'), action: 'Open Templates' },
  { id: 'campaign', title: 'Prepare your first campaign', body: 'Choose the audience and schedule, preview individual emails, then prepare the campaign for review.', href: pageLink('campaigns'), action: 'Open Campaigns' },
  { review: 'safeguards', title: 'Review sending safeguards', body: 'Check recipient permission, suppression, and sending limits. Keep dispatch suspended until you are ready to supervise.' },
]

function initialReviews(): Review[] {
  try {
    const saved = JSON.parse(window.localStorage.getItem(reviewStorageKey) ?? '[]') as unknown
    if (Array.isArray(saved)) return saved.filter((value): value is Review => value === 'workspace' || value === 'safeguards')
  } catch { /* The guide remains usable when local WebView storage is unavailable. */ }
  return []
}

export function FirstCampaignGuide() {
  const [mode, setMode] = useState(initialMode)
  const [progress, setProgress] = useState<Partial<Record<WorkspaceStep, boolean>>>()
  const [reviews, setReviews] = useState(initialReviews)
  const visible = mode === 'active'
  useEffect(() => {
    if (!visible) return
    try { window.localStorage.setItem(storageKey, 'active') } catch { /* Keep the current session working. */ }
    let current = true
    const library = { search: '', archived: false, offset: 0 }
    void Promise.allSettled([
      call<AccountProgress>('accounts_list'),
      call<unknown[]>('signatures_list'),
      call<unknown[]>('brand_profiles_list'),
      call<{ total: number }>('contacts_list', { input: { search: '', sort: 'name', offset: 0, limit: 1 } }),
      call<TemplateSummary[]>('templates_list', library),
      call<CampaignSummary[]>('campaigns_list', library),
    ] as const).then(([accounts, signatures, branding, contacts, templates, campaigns]) => {
      if (!current) return
      setProgress({
        account: accounts.status === 'fulfilled' && accounts.value.accounts.length > 0,
        verified: accounts.status === 'fulfilled' && accounts.value.accounts.some(({ smtp, imap }) => smtp.health === 'verified' && imap.health === 'verified'),
        signature: signatures.status === 'fulfilled' && signatures.value.length > 0,
        branding: branding.status === 'fulfilled' && branding.value.length > 0,
        contacts: contacts.status === 'fulfilled' && contacts.value.total > 0,
        template: templates.status === 'fulfilled' && templates.value.some((item) => item.latestVersionId !== null),
        campaign: campaigns.status === 'fulfilled' && campaigns.value.some((item) => item.preparedCount > 0),
      })
    })
    return () => { current = false }
  }, [visible])

  function change(next: GuideMode) {
    setMode(next)
    try { window.localStorage.setItem(storageKey, next) } catch { /* Keep the current session working. */ }
  }

  function review(step: Review) {
    const next = [...reviews, step]
    setReviews(next)
    try { window.localStorage.setItem(reviewStorageKey, JSON.stringify(next)) } catch { /* Keep the current session working. */ }
  }

  const complete = (step: Step) => 'review' in step ? reviews.includes(step.review) : Boolean(progress?.[step.id])
  const required = steps.filter((step) => 'review' in step || !step.optional)

  if (mode === 'skipped' || mode === 'finished') return null
  return <section className="panel first-campaign-guide" aria-labelledby="first-campaign-title">
    <div className="panel-heading">
      <BookOpen size={18} aria-hidden="true" />
      <h2 id="first-campaign-title" className="data-grow">{visible ? 'First campaign setup' : 'Welcome to Pigeon'}</h2>
      <button className="data-button" type="button" onClick={() => change('skipped')}>Skip setup</button>
    </div>
    <div className="panel-body">
      {!visible ? <>
        <p className="data-muted">Set up your mailbox, import contacts and prepare your first campaign. You can return to setup from Settings.</p>
        <button className="data-button data-primary" type="button" onClick={() => change('active')}>Start setup</button>
      </> : <>
        <p className="data-muted">{progress ? `${required.filter(complete).length} of ${required.length} setup steps complete` : 'Checking your workspace…'}</p>
        <ol className="first-campaign-steps">
          {steps.map((step) => <li key={step.title}>
            <div className="data-grow"><strong>{step.title}</strong>{'optional' in step && step.optional && <small className="data-muted"> (optional)</small>}
              <p className="data-muted">{step.body}</p></div>
            {complete(step) ? <span className="setup-done"><Check size={15} aria-hidden="true" />Complete</span> :
              'review' in step ? <button type="button" className="data-button" onClick={() => review(step.review)} aria-label={`Mark ${step.title.toLowerCase()} reviewed`}>Mark reviewed</button> :
                <a className="data-link" href={step.href}>{step.action}</a>}
          </li>)}
        </ol>
        {progress && required.every(complete) && <button className="data-button data-primary" type="button" onClick={() => change('finished')}>Finish setup</button>}
      </>}
    </div>
  </section>
}

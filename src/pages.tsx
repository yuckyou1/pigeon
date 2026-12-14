import { AlertCircle, Monitor, Moon, Sun } from 'lucide-react'
import { lazy, Suspense } from 'react'
import { recovery, type Health, type useWorkspace } from './workspace'
import { OperationsSettings } from './operations/Settings'
import { pageLink, routeQuery } from './routes'
import license from '../LICENSE?raw'

const SignatureStudio = lazy(() => import('./studio/SignatureStudio').then((module) => ({ default: module.SignatureStudio })))
const BrandStudio = lazy(() => import('./studio/SignatureStudio').then((module) => ({ default: module.BrandStudio })))

type Workspace = ReturnType<typeof useWorkspace>

const themes = [
  { value: 'system', label: 'System', caption: 'Follow Windows', icon: Monitor },
  { value: 'light', label: 'Light', caption: 'Always light', icon: Sun },
  { value: 'dark', label: 'Dark', caption: 'Always dark', icon: Moon },
] as const

export function WorkspaceHealth({ health }: { health: Health }) {
  const label = { loading: 'Opening workspace', ready: 'Workspace ready', blocked: 'Workspace needs attention' }[health.state]
  return (
    <div className={`health health-${health.state}`} role="status">
      <span className="status-dot" aria-hidden="true" /><span>{label}</span>
    </div>
  )
}

export function RecoveryNotice({ health }: { health: Health }) {
  if (health.state !== 'blocked') return null
  const [title, message] = recovery[health.reason]
  return (
    <div className="recovery" role="alert">
      <AlertCircle aria-hidden="true" size={20} />
      <div><h2>{title}</h2><p>{message}</p></div>
    </div>
  )
}

export function Settings({ workspace }: { workspace: Workspace }) {
  const { health, theme, saving, saveFailed, changeTheme } = workspace
  const view = routeQuery().get('view')
  if (health.state === 'ready' && (view === 'signature-studio' || view === 'branding')) {
    return <><SettingsSections view={view} /><Suspense fallback={<p className="data-muted" role="status">Opening studio…</p>}>
      {view === 'signature-studio' ? <SignatureStudio /> : <BrandStudio />}
    </Suspense></>
  }
  return (
    <>
      <RecoveryNotice health={health} />
      {health.state === 'ready' && <SettingsSections view="workspace" />}
      <div className="settings-layout">
        <section aria-labelledby="appearance-title" className="panel">
          <div className="panel-heading"><h2 id="appearance-title">Appearance</h2></div>
          <div className="panel-body appearance">
            <fieldset
              className="theme-options" aria-labelledby="appearance-title"
              disabled={health.state !== 'ready'} aria-busy={saving}
            >
              {themes.map(({ value, label, caption, icon: Icon }) => (
                <label key={value} className="theme-option">
                  <input className="theme-radio" type="radio" name="pigeon-theme" value={value} checked={theme === value}
                    aria-label={label} onChange={() => { void changeTheme(value) }} />
                  <Icon size={19} aria-hidden="true" />
                  <span className="theme-name">{label}</span>
                  <span className="theme-caption">{caption}</span>
                  <span className="radio-outline" aria-hidden="true">{theme === value && <span className="radio-checked" />}</span>
                </label>
              ))}
            </fieldset>
            {saveFailed && <p className="form-error" role="alert">Could not save appearance. Select a theme to retry.</p>}
          </div>
        </section>
        <section aria-labelledby="health-title" className="panel">
          <div className="panel-heading"><h2 id="health-title">Workspace health</h2></div>
          <dl className="detail-list">
            <div><dt>Data location</dt><dd>Local app data</dd></div>
            <div><dt>Database</dt><dd>{health.state === 'ready' ? `SQLite ${health.sqliteVersion}` : health.state === 'loading' ? 'Opening' : 'Unavailable'}</dd></div>
            {health.state === 'ready' && <div><dt>Schema version</dt><dd>{health.schemaVersion}</dd></div>}
          </dl>
        </section>
        <section aria-labelledby="about-title" className="panel">
          <div className="panel-heading"><h2 id="about-title">About Pigeon</h2></div>
          <dl className="detail-list">
            <div><dt>Version</dt><dd>{health.state === 'loading' ? 'Opening' : health.appVersion ?? 'Unavailable'}</dd></div>
            <div><dt>License</dt><dd>MIT</dd></div>
          </dl>
          <p className="about-note">Carrier pigeons, but programmable.</p>
          {health.state === 'ready' && <p className="about-note"><a className="data-link" href={pageLink('overview', { setup: 1 })}>Open first campaign setup</a></p>}
          <details className="studio-disclosure ops-license"><summary>Read the MIT license</summary><pre>{license}</pre></details>
        </section>
      </div>
      {health.state === 'ready' && <div className="ops-settings"><OperationsSettings /></div>}
    </>
  )
}

function SettingsSections({ view }: { view: 'workspace' | 'signature-studio' | 'branding' }) {
  return <nav className="studio-actions settings-sections" aria-label="Settings sections">
    {([['workspace', 'Workspace'], ['signature-studio', 'Signature Studio'], ['branding', 'Company branding']] as const).map(([key, title]) =>
      <a key={key} className={`data-button${view === key ? ' data-primary' : ''}`} aria-current={view === key ? 'page' : undefined}
        href={pageLink('settings', { view: key === 'workspace' ? null : key })}>{title}</a>)}
  </nav>
}

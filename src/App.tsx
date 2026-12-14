import { lazy, Suspense, useEffect, useRef, useState, useSyncExternalStore } from 'react'
import { ArrowUpRight, ChevronRight, PanelLeftClose, PanelLeftOpen } from 'lucide-react'
import wordmarkLight from '../brand/pigeon-mark.svg'
import wordmarkDark from '../brand/pigeon-mark-dark.svg'
import { routeFromHash, routeGroups } from './routes'
import { useWorkspace } from './workspace'
import { RecoveryNotice, Settings, WorkspaceHealth } from './pages'
import { Contacts } from './Contacts'
import { EmailAccounts } from './EmailAccounts'
import { DispatchControl } from './delivery/DispatchControl'
import { Reminders } from './operations/Agenda'
import { FirstCampaignGuide } from './FirstCampaignGuide'

const Templates = lazy(() => import('./studio/Templates').then((module) => ({ default: module.Templates })))
const Campaigns = lazy(() => import('./studio/Campaigns').then((module) => ({ default: module.Campaigns })))
const Activity = lazy(() => import('./delivery/Activity').then((module) => ({ default: module.Activity })))
const Inbox = lazy(() => import('./lifecycle/Inbox').then((module) => ({ default: module.Inbox })))
const Sequences = lazy(() => import('./lifecycle/Sequences').then((module) => ({ default: module.Sequences })))
const Leads = lazy(() => import('./operations/Leads').then((module) => ({ default: module.Leads })))
const OperationsOverview = lazy(() => import('./operations/Overview').then((module) => ({ default: module.OperationsOverview })))

function subscribeToRoute(change: () => void) {
  window.addEventListener('hashchange', change)
  return () => { window.removeEventListener('hashchange', change) }
}

function currentRoute() {
  return window.location.hash
}

function App() {
  const hash = useSyncExternalStore(subscribeToRoute, currentRoute)
  const route = routeFromHash(hash)
  const [collapsed, setCollapsed] = useState(false)
  const heading = useRef<HTMLHeadingElement>(null)
  const previousRoute = useRef(route)
  const lastGroup = routeGroups[1]
  const group = lastGroup.pages.some((page) => page.id === route) ? lastGroup : routeGroups[0]
  const label = group.pages.find((page) => page.id === route)?.label ?? 'Overview'
  const workspace = useWorkspace()

  useEffect(() => {
    document.title = `${label} | Pigeon`
    if (previousRoute.current !== route) {
      previousRoute.current = route
      heading.current?.focus()
    }
  }, [label, route])

  return (
    <div className={`desktop-shell${collapsed ? ' sidebar-collapsed' : ''}`}>
      <a className="skip-link" href="#" onClick={(event) => { event.preventDefault(); heading.current?.focus() }}>
        Skip to content
      </a>
      <aside className="sidebar">
        <div className="sidebar-top">
          <a className="wordmark" href="#/overview" aria-label="Pigeon overview">
            <img className="mark mark-light" src={wordmarkLight} alt="" width="28" height="28" />
            <img className="mark mark-dark" src={wordmarkDark} alt="" width="28" height="28" />
            <span className="sidebar-label">Pigeon</span>
          </a>
          <button
            type="button"
            className="icon-button sidebar-toggle"
            aria-label={collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
            aria-expanded={!collapsed}
            title={collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
            onClick={() => { setCollapsed(!collapsed) }}
          >
            {collapsed ? <PanelLeftOpen size={16} /> : <PanelLeftClose size={16} />}
          </button>
        </div>
        <nav className="side-nav" aria-label="Primary navigation">
          {routeGroups.map((navigation) => (
            <div className="nav-group" key={navigation.label}>
              <div className="nav-label sidebar-label">{navigation.label}</div>
              <ul>
                {navigation.pages.map(({ id, label: name, icon: Icon }) => (
                  <li key={id}>
                    <a
                      href={`#/${id}`} className="nav-link" aria-label={name}
                      title={collapsed ? name : undefined} aria-current={id === route ? 'page' : undefined}
                    >
                      <Icon size={17} aria-hidden="true" />
                      <span className="sidebar-label">{name}</span>
                    </a>
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </nav>
        <div className="sidebar-footer sidebar-label">
          <span>Pigeon Desktop</span>
          {workspace.health.state !== 'loading' && workspace.health.appVersion && (
            <a href="#/settings" aria-label={`About Pigeon ${workspace.health.appVersion}`}>
              <span>{workspace.health.appVersion}</span><ArrowUpRight size={12} aria-hidden="true" />
            </a>
          )}
        </div>
      </aside>

      <div className="workspace-pane">
        <div className="workspace-bar">
          <div className="breadcrumbs" aria-label="Current section">
            <span>{group.label}</span><ChevronRight size={13} aria-hidden="true" /><strong>{label}</strong>
          </div>
          {workspace.health.state === 'ready' && <DispatchControl />}
          <WorkspaceHealth health={workspace.health} />
        </div>
        <main className="workspace-content" key={hash}>
          <div className="view">
            <header className="view-header"><h1 tabIndex={-1} ref={heading}>{label}</h1></header>
            {route === 'overview' && <RecoveryNotice health={workspace.health} />}
            {route === 'overview' && workspace.health.state === 'ready' && <FirstCampaignGuide />}
            {route === 'settings' && <Settings workspace={workspace} />}
            {route === 'contacts' && <Contacts />}
            {route === 'email-accounts' && <EmailAccounts />}
            <Suspense fallback={<p className="data-muted" aria-live="polite">Opening workspace…</p>}>
              {route === 'templates' && <Templates />}
              {route === 'campaigns' && <Campaigns />}
              {route === 'activity' && <Activity />}
              {route === 'inbox' && <Inbox />}
              {route === 'sequences' && <Sequences />}
              {route === 'overview' && workspace.health.state === 'ready' && <OperationsOverview />}
              {route === 'leads' && (workspace.health.state === 'ready' ? <Leads /> : <RecoveryNotice health={workspace.health} />)}
            </Suspense>
          </div>
        </main>
      </div>
      {workspace.health.state === 'ready' && <Reminders />}
    </div>
  )
}

export default App

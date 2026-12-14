import { useState, type ReactNode } from 'react'
import { AlertTriangle, CalendarDays, RefreshCw } from 'lucide-react'
import { call } from '../data'
import { InlineError } from '../DataDialog'
import { pageLink, routeQuery } from '../routes'
import { readable } from '../delivery/model'
import { useQuery } from '../studio/hooks'
import { kindLabel } from '../lifecycle/model'
import { OpsPanel, useAction, useOperationsPreferences } from './Common'
import { Analytics } from './Analytics'
import { Reports } from './Reports'
import { Tasks } from './Agenda'
import { stamp, type OverviewData, type Task } from './model'

const tabs = [['operations', 'Operations'], ['tasks', 'Tasks'], ['analytics', 'Analytics'], ['reports', 'Reports']]

export function OperationsOverview() {
  const view = routeQuery().get('view') ?? 'operations'
  return <div className="ops-stack">
    <nav className="studio-tabs ops-tabs" aria-label="Overview sections">
      {tabs.map(([id, label]) => <a href={pageLink('overview', id === 'operations' ? {} : { view: id })} key={id}
        aria-current={view === id ? 'page' : undefined}>{label}</a>)}
    </nav>
    {view === 'tasks' ? <Tasks /> : view === 'analytics' ? <Analytics /> : view === 'reports' ? <Reports /> : <Dashboard />}
  </div>
}

function Dashboard() {
  const dashboard = useQuery(() => call<OverviewData>('ops_overview'), [])
  const settings = useOperationsPreferences()
  const action = useAction()
  const data = dashboard.value
  const [suspended, setSuspended] = useState(false)
  if (!data?.campaigns) return <><InlineError error={dashboard.error} /><div className="panel ops-empty"><p>Opening workspace activity…</p></div></>
  const trouble = data.accounts.filter((account) => account.smtp !== 'verified' || account.imap !== 'verified' || account.stale)
  const alerts = Boolean(data.uncertain.length || data.inboxReview.length || trouble.length || data.overdue.total)
  const dispatchSuspended = suspended || data.suspended
  return <>
    <div className="panel ops-toolbar ops-dispatch">
      <strong><span className={'ops-dot' + (dispatchSuspended ? ' ops-dot-paused' : '')} />{dispatchSuspended ? 'Dispatch suspended' : 'Dispatch enabled'}</strong>
      {!dispatchSuspended && <button type="button" className="data-button data-danger" disabled={action.busy} onClick={() => void action.run(async () => {
        await call('delivery_set_suspended', { suspended: true, confirmed: false }); setSuspended(true); dashboard.refresh()
      })}>Suspend dispatch</button>}
      <button type="button" className="data-button ops-end" onClick={() => { setSuspended(false); dashboard.refresh() }}>
        <RefreshCw size={15} /> Refresh overview</button>
    </div>
    <InlineError error={action.error} />
    <OpsPanel title="Needs attention">
      {!alerts && <p className="data-muted">No delivery, inbox, or task warnings.</p>}
      {data.uncertain.map((row) => <Attention key={'job' + row.id} title="Review uncertain submission" subtitle={row.email + ' · ' + row.campaign}
        href={pageLink('campaigns', { id: row.campaignId, view: 'delivery', job: row.id, email: row.email })} />)}
      {data.inboxReview.map((row) => <Attention key={'msg' + row.id} title={row.confidence === 'ambiguous' ? 'Review ambiguous reply' : 'Review human reply'}
        subtitle={(row.sender ?? 'Unknown sender') + ' · ' + kindLabel(row.classification)}
        href={pageLink('inbox', { account: row.accountId, message: row.id })} />)}
      {trouble.map((row) => <Attention key={'ac' + row.id} title={row.smtp !== 'verified' || row.imap !== 'verified' ? 'Review account verification' : 'Inspect inbox synchronization'}
        subtitle={row.name + ' · SMTP ' + readable(row.smtp ?? 'not configured') + ' · IMAP ' + readable(row.imap ?? 'not configured')}
        href={row.smtp !== 'verified' || row.imap !== 'verified' ? pageLink('email-accounts', { id: row.id }) : pageLink('inbox', { account: row.id })} />)}
      {data.overdue.total > 0 && <Attention title="Review overdue tasks" subtitle={data.overdue.total + ' overdue · ' + data.overdue.rows[0]?.title}
        href={pageLink('overview', { view: 'tasks', group: 'overdue' })} />}
    </OpsPanel>
    <div className="ops-columns">
      <div className="ops-stack">
        <OpsPanel title="Active and paused campaigns" action={<a className="data-link" href={pageLink('campaigns')}>Campaigns</a>}>
          {!data.campaigns.length && <Empty>Prepare a campaign to see execution status here.</Empty>}
          {data.campaigns.map((row) => <Entry key={row.executionId} title={row.name} note={readable(row.state)}
            href={pageLink('campaigns', { id: row.id, view: 'delivery', execution: row.executionId })} />)}
        </OpsPanel>
        <OpsPanel title="Upcoming follow-ups">
          {!data.followUps.length && <Empty>No follow-ups scheduled.</Empty>}
          {data.followUps.map((row) => <Entry key={row.id} title={row.email} note={row.campaign + ' · ' + stamp(row.at, settings.value)}
            href={pageLink('campaigns', { id: row.campaignId, view: 'delivery' })} />)}
        </OpsPanel>
        <OpsPanel title="Recent SMTP acceptance">
          {!data.accepted.length && <Empty>Accepted messages will appear here.</Empty>}
          {data.accepted.map((row) => <Entry key={row.id} title={row.email} note={row.campaign + ' · ' + stamp(row.at, settings.value)}
            href={pageLink('campaigns', { id: row.campaignId, view: 'delivery' })} />)}
        </OpsPanel>
        <OpsPanel title="Sender and inbox health" action={<a className="data-link" href={pageLink('email-accounts')}>Email Accounts</a>}>
          {!data.accounts.length && <Empty>Connect and verify a sender account to check its health.</Empty>}
          {data.accounts.map((row) => <div className="ops-entry ops-row" key={row.id}>
            <div><a className="data-link" href={pageLink('email-accounts', { id: row.id })}>{row.name}</a>
              <small>SMTP {readable(row.smtp ?? 'not configured')} · IMAP {readable(row.imap ?? 'not configured')}</small></div>
            <div><a className="data-link" href={pageLink('inbox', { account: row.id })}>{row.stale ? 'Check inbox' : 'Inbox ready'}</a>
              {row.lastSuccess && <small>{stamp(row.lastSuccess, settings.value)}</small>}</div>
          </div>)}
        </OpsPanel>
      </div>
      <div className="ops-stack">
        <OpsPanel title="Tasks due today" action={<a className="data-link" href={pageLink('overview', { view: 'tasks', group: 'today' })}>{data.today.total} due</a>}>
          {!data.today.total && <Empty>No open tasks due today.</Empty>}
          {data.today.rows.slice(0, 8).map((task) => <Entry key={task.id} title={task.title} note={task.dueTime ?? 'All day'}
            href={taskLink(task)} />)}
        </OpsPanel>
        <OpsPanel title="Upcoming meetings">
          {!data.meetings.length && <Empty><CalendarDays size={15} /> No upcoming meetings.</Empty>}
          {data.meetings.map((row) => <Entry key={row.id} title={row.title} note={stamp(row.startsMs, settings.value)}
            href={pageLink('leads', { id: row.leadId })} />)}
        </OpsPanel>
        <OpsPanel title="Recent lead activity" action={<a className="data-link" href={pageLink('leads')}>Leads</a>}>
          {!data.leadActivity.length && <Empty>Lead activity will appear once you add an opportunity.</Empty>}
          {data.leadActivity.map((row, index) => <Entry key={index} title={row.title}
            note={readable(row.kind) + ' · ' + stamp(row.at, settings.value)} href={pageLink('leads', { id: row.id })} />)}
        </OpsPanel>
      </div>
    </div>
  </>
}

function taskLink(task: Task) {
  return task.leadId ? pageLink('leads', { id: task.leadId }) : pageLink('overview', { view: 'tasks', group: 'today' })
}

function Empty({ children }: { children: ReactNode }) { return <p className="ops-empty-row data-muted">{children}</p> }
function Entry({ title, note, href }: { title: string; note: string; href: string }) {
  return <div className="ops-entry ops-row"><div><a className="data-link" href={href}>{title}</a><small>{note}</small></div></div>
}
function Attention({ title, subtitle, href }: { title: string; subtitle: string; href: string }) {
  return <div className="ops-entry ops-alert"><AlertTriangle size={16} aria-hidden="true" />
    <div><a className="data-link" href={href}>{title}</a><small>{subtitle}</small></div></div>
}

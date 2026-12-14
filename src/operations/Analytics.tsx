import { useState } from 'react'
import { call } from '../data'
import { InlineError } from '../DataDialog'
import { useQuery } from '../studio/hooks'
import { ChoiceField, OpsPanel, useOperationsOptions, useOperationsPreferences } from './Common'
import { amount, type AnalyticsData, type Trend } from './model'
import { routeQuery } from '../routes'

const metricGroups = [
  ['Workspace records', [['totalContacts', 'Contacts'], ['activeContacts', 'Active contacts'], ['suppressedAddresses', 'Suppressed addresses'],
    ['preparedCampaigns', 'Prepared campaigns'], ['runningCampaigns', 'Running campaigns'], ['pausedCampaigns', 'Paused campaigns']]],
  ['Audience and delivery', [['originalAudience', 'Original audience'], ['eligibleRecipients', 'Eligible recipients'], ['excludedRecipients', 'Excluded recipients'],
    ['uniqueContacted', 'Unique contacted'], ['acceptedInitial', 'Initial SMTP acceptance'], ['acceptedFollowUps', 'Follow-up SMTP acceptance'],
    ['permanentBounces', 'Permanent bounces'], ['uncertainSubmissions', 'Uncertain submissions']]],
  ['Replies and pipeline', [['humanRespondents', 'Unique human respondents'], ['automaticReplies', 'Automatic replies'], ['optedOut', 'Opt-outs'],
    ['activeEnrollments', 'Active enrollments'], ['upcomingFollowUps', 'Upcoming follow-ups'], ['interestedLeads', 'Interested opportunities'],
    ['meetingsScheduled', 'Upcoming meetings'], ['convertedLeads', 'Converted opportunities']]],
] as const
const rates = [
  ['replyRate', 'Human reply rate', 'humanRespondents'],
  ['bounceRate', 'Permanent bounce rate', 'bouncedRecipients'],
  ['optOutRate', 'Opt-out rate', 'optedOutRecipients'],
  ['conversionRate', 'Conversion rate', 'convertedRecipients'],
] as const
const events: [keyof Omit<Trend, 'date'>, string][] = [
  ['accepted', 'Accepted messages'], ['replies', 'Human replies'], ['bounces', 'Permanent bounces'], ['optOuts', 'Opt-outs'],
  ['leads', 'New leads'], ['meetings', 'Meetings'], ['conversions', 'Conversions'],
]
const labels = { estimated: 'Estimated opportunities', confirmed: 'Confirmed contracts', received: 'Revenue received' }

export function Analytics({ campaignId }: { campaignId?: number }) {
  const [campaign, setCampaign] = useState<number | null>(campaignId ?? (Number(routeQuery().get('campaign')) || null))
  const [account, setAccount] = useState<number | null>(null)
  const [from, setFrom] = useState('')
  const [through, setThrough] = useState('')
  const [interval, setInterval] = useState('daily')
  const [zone, setZone] = useState('')
  const [event, setEvent] = useState<keyof Omit<Trend, 'date'>>('accepted')
  const options = useOperationsOptions()
  const settings = useOperationsPreferences()
  const criteria = { campaignId: campaign, accountId: account, from: from || null, through: through || null, timezone: zone || null, interval }
  const summary = useQuery(() => call<AnalyticsData>('ops_analytics', { input: criteria }), [JSON.stringify(criteria)], 220)
  const data = summary.value
  const peak = Math.max(1, ...data?.trend.map((bucket) => bucket[event]) ?? [])
  return <div className="ops-stack">
    <div className="ops-filters studio-fields panel">
      {!campaignId && <ChoiceField label="Campaign" choices={options.value?.campaigns ?? []} value={campaign} onChange={setCampaign} empty="Entire workspace" />}
      <ChoiceField label="Sender account" choices={options.value?.accounts ?? []} value={account} onChange={setAccount} empty="All senders" />
      <label>From<input type="date" value={from} max={through || undefined} onChange={(e) => setFrom(e.target.value)} /></label>
      <label>Through<input type="date" value={through} min={from || undefined} onChange={(e) => setThrough(e.target.value)} /></label>
      <label>Group by<select value={interval} onChange={(e) => setInterval(e.target.value)}>
        <option value="daily">Day</option><option value="weekly">Week</option><option value="monthly">Month</option>
      </select></label>
      <label>Reporting timezone<input value={zone} maxLength={80} placeholder={settings.value?.timezone ?? 'UTC'} onChange={(e) => setZone(e.target.value)} /></label>
    </div>
    <InlineError error={summary.error} />
    {data?.counts && <>
      <OpsPanel title="Recipient rates">
        <div className="ops-metrics">{rates.map(([key, label, numerator]) => <div key={key}><span>{label}</span>
          <strong>{data.counts[key] === null ? '—' : ((data.counts[key] ?? 0) * 100).toFixed(1) + '%'}</strong>
          <small>{data.counts[numerator] ?? 0} of {data.counts.uniqueContacted ?? 0} unique contacted addresses</small></div>)}</div>
      </OpsPanel>
      <OpsPanel title="Activity over time" action={<label className="ops-chart-control">Measure <select value={event} onChange={(e) => setEvent(e.target.value as typeof event)}>
        {events.map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select></label>}>
        <p className="data-muted ops-chart-note">{data.timezone}{!from && !through && ' · Last 30 local dates'} · {interval === 'weekly' ? 'Weeks begin Monday' : interval === 'monthly' ? 'Calendar months' : 'Daily totals'}</p>
        <div className="ops-chart" tabIndex={0} aria-label={events.find(([id]) => id === event)?.[1] + ' by date'}>
          {data.trend.map((bucket, index) => <div className="ops-bar-slot" key={bucket.date} title={bucket.date + ' · ' + bucket[event]}>
            <span className="ops-chart-bar" style={{ height: bucket[event] / peak * 100 + '%' }} />
            {(index === 0 || index === data.trend.length - 1 || index % Math.ceil(data.trend.length / 6) === 0) && <small>{bucket.date.slice(5)}</small>}
          </div>)}
        </div>
        <details className="studio-disclosure"><summary>View trend data</summary>
          <div className="ops-table-scroll"><table className="ops-table"><thead><tr><th>Period starts</th>{events.map(([id, label]) => <th key={id}>{label}</th>)}</tr></thead>
            <tbody>{data.trend.map((bucket) => <tr key={bucket.date}><th scope="row">{bucket.date}</th>{events.map(([id]) => <td key={id}>{bucket[id]}</td>)}</tr>)}</tbody>
          </table></div>
        </details>
      </OpsPanel>
      <div className="ops-columns">
        <div className="ops-stack">
          {metricGroups.filter(([legend]) => !campaignId || legend !== 'Workspace records').map(([title, items]) => <OpsPanel title={title} key={title}>
            <dl className="ops-metric-list">{items.filter(([key]) => data.counts[key] !== null).map(([key, label]) => <div key={key}>
              <dt>{label}</dt><dd>{data.counts[key]?.toLocaleString() ?? '—'}</dd></div>)}</dl>
          </OpsPanel>)}
        </div>
        <div className="ops-stack">
          <OpsPanel title="Leads by stage"><dl className="ops-metric-list">{data.stages.map((stage) => <div key={stage.name}><dt>{stage.name}</dt><dd>{stage.count.toLocaleString()}</dd></div>)}</dl></OpsPanel>
          <OpsPanel title="Opportunity and received values">
            {!data.values.length && <p className="data-muted">No monetary values recorded.</p>}
            <dl className="ops-metric-list">{data.values.map((value) => <div key={value.kind + value.currency}><dt>{labels[value.kind]}</dt><dd>{amount(value.minor, value.currency)}</dd></div>)}</dl>
          </OpsPanel>
        </div>
      </div>
      <details className="panel studio-disclosure ops-definitions"><summary>How metrics are counted</summary>
        <p>Recipient rates use distinct addresses with a persisted SMTP acceptance within the filters. Follow-ups can add acceptances and share the same recipient. SMTP acceptance records the server response. Inbox placement is unknown.</p>
        <p>Reply rate counts confirmed human responses to scoped outreach. Conversion rate counts contacted addresses with a linked opportunity currently converted and a conversion in the selected period. An address contributes once per rate. Campaign attribution records an association.</p>
        <p>Bounce rate counts contacted addresses with a confirmed permanent bounce on a selected acceptance. Opt-out rate counts contacted addresses with a verified opt-out. Rates show a dash when the denominator is zero. Pipeline counts and currency totals describe current records.</p>
      </details>
    </>}
  </div>
}

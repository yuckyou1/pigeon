export type Currency = 'NPR' | 'USD' | 'GBP' | 'EUR' | 'AUD'
export const currencies: Currency[] = ['NPR', 'USD', 'GBP', 'EUR', 'AUD']

export type Preferences = {
  timezone: string; currency: Currency; dateFormat: 'locale' | 'iso'; reminders: boolean
  autoReplyLeads: boolean; compactCards: boolean; leadView: 'board' | 'table'
  sendingDaily: number; sendingHourly: number; sendingInterval: number
  inboxDays: number; inboxPoll: number; sequenceDays: number; sequenceUnit: 'calendar' | 'business'
}
export type Choice = { id: number; name: string }
export type Stage = Choice & { code: string | null; position: number }
export type Options = { campaigns: Choice[]; accounts: Choice[]; lists: Choice[]; stages: Stage[] }
export type Money = { kind: 'estimated' | 'confirmed' | 'received'; currency: Currency; minor: number }
export type Lead = {
  id: number; revision: number; title: string; email: string; contactId: number | null
  contact: string; organization: string; stageId: number; stage: string; campaignId: number | null
  campaign: string | null; updatedMs: number; lastInteractionMs: number | null
  nextActionMs: number | null; nextAction: string | null; currency: Currency | null; minor: number | null
  suppressed: boolean; reviewRequired: boolean
}
export type LeadQuery = {
  search: string; stageId: number | null; campaignId: number | null
  suppressed: boolean | null; reviewRequired: boolean | null; sort: string; offset: number
}
export const leadQuery: LeadQuery = {
  search: '', stageId: null, campaignId: null, suppressed: null, reviewRequired: null, sort: 'updated', offset: 0,
}
export type LeadInput = {
  id?: number; revision?: number; contactId?: number; campaignId?: number; conversationId?: number
  email: string; name: string; organization: string; title: string
}
export type SavedView = { id: number; name: string; query: LeadQuery }
export type Column = { stage: Stage; rows: Lead[]; total: number; values: Money[] }
export type LeadPage = { rows: Lead[]; total: number }

export type Task = {
  id: number; revision: number; leadId: number | null; contactId: number | null
  kind: string; title: string; description: string; dueDate: string; dueTime: string | null
  timezone: string; dueMs: number; priority: string; status: string; completedMs: number | null; reminder: boolean
}
export type TaskPage = { rows: Task[]; total: number }
export type Meeting = {
  id: number; revision: number; leadId: number; title: string; date: string; time: string
  timezone: string; startsMs: number; durationMinutes: number; location: string; notes: string; status: string
}
export type LeadDetail = {
  lead: Lead
  notes: { id: number; body: string; at: number }[]
  history: { from: string | null; to: string; at: number; source: string }[]
  activity: { kind: string; at: number }[]
  campaigns: (Choice & { source: string })[]
  conversations: { id: number; accountId: number; messageId: number | null }[]
  enrollments: { id: number; state: string; dueMs: number | null; reason: string }[]
  values: Money[]; tasks: Task[]; meetings: Meeting[]
}

export type OverviewData = {
  suspended: boolean
  campaigns: { id: number; executionId: number; name: string; state: string }[]
  accepted: { id: number; email: string; campaignId: number; campaign: string; at: number }[]
  inboxReview: { id: number; accountId: number; sender: string | null; classification: string; confidence: string; at: number }[]
  uncertain: { id: number; email: string; campaignId: number; campaign: string }[]
  followUps: { id: number; email: string; campaignId: number; campaign: string; at: number; state: string }[]
  accounts: { id: number; name: string; smtp: string | null; imap: string | null; sync: string | null; lastSuccess: number | null; stale: 0 | 1 }[]
  today: TaskPage; overdue: TaskPage; meetings: Meeting[]
  leadActivity: { id: number; title: string; kind: string; at: number }[]
}
export type Trend = { date: string; accepted: number; replies: number; bounces: number; optOuts: number; leads: number; meetings: number; conversions: number }
export type AnalyticsData = {
  timezone: string; counts: Record<string, number | null>
  stages: { name: string; count: number }[]; values: Money[]; trend: Trend[]
}

export function amount(minor: number, currency: Currency) {
  return new Intl.NumberFormat(undefined, { style: 'currency', currency, currencyDisplay: 'code' }).format(minor / 100)
}

export function stamp(ms: number | null, settings?: Preferences) {
  if (ms === null) return '—'
  const date = new Date(ms)
  const timezone = settings?.timezone
  if (settings?.dateFormat === 'iso') {
    return new Intl.DateTimeFormat('sv-SE', { dateStyle: 'short', timeStyle: 'short', timeZone: timezone }).format(date)
  }
  return new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short', timeZone: timezone }).format(date)
}

export function today(zone: string) {
  const parts = new Intl.DateTimeFormat('en-CA', { year: 'numeric', month: '2-digit', day: '2-digit', timeZone: zone })
    .formatToParts(new Date())
  return ['year', 'month', 'day'].map((type) => parts.find((part) => part.type === type)?.value).join('-')
}

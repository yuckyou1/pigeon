import {
  Activity, BriefcaseBusiness, CalendarRange, ContactRound, Gauge,
  Inbox, Mails, PanelTop, Send, Settings2,
} from 'lucide-react'

export const routeGroups = [
  {
    label: 'Workspace',
    pages: [
      { id: 'overview', label: 'Overview', icon: Gauge },
      { id: 'contacts', label: 'Contacts', icon: ContactRound },
      { id: 'campaigns', label: 'Campaigns', icon: Send },
      { id: 'sequences', label: 'Sequences', icon: CalendarRange },
      { id: 'inbox', label: 'Inbox', icon: Inbox },
      { id: 'templates', label: 'Templates', icon: PanelTop },
      { id: 'leads', label: 'Leads', icon: BriefcaseBusiness },
    ],
  },
  {
    label: 'System',
    pages: [
      { id: 'email-accounts', label: 'Email Accounts', icon: Mails },
      { id: 'activity', label: 'Activity', icon: Activity },
      { id: 'settings', label: 'Settings', icon: Settings2 },
    ],
  },
] as const

export type Route = (typeof routeGroups)[number]['pages'][number]['id']

export function routeFromHash(hash: string): Route {
  const id = hash.replace(/^#\/?/, '').split('?')[0]
  for (const group of routeGroups) {
    const page = group.pages.find((candidate) => candidate.id === id)
    if (page) return page.id
  }
  return 'overview'
}

export const routeQuery = () => new URLSearchParams(window.location.hash.split('?')[1] ?? '')

export function pageLink(page: Route, parameters: Record<string, string | number | null | undefined> = {}) {
  const query = new URLSearchParams()
  for (const [name, value] of Object.entries(parameters)) {
    if (value !== null && value !== undefined) query.set(name, String(value))
  }
  const search = query.toString()
  return '#/' + page + (search ? '?' + search : '')
}

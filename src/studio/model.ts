import type { JSONContent } from '@tiptap/react'
import type { ContactRow } from '../contacts-model'
import { call } from '../data'

export type Body = { rich: JSONContent; plain: string | null }
export type Source = { subject: string; body: Body; fallbacks: Record<string, string> }
export type Variable = { key: string; label: string; description: string }
export type Issue = { code: string; field?: string }
export type Rendered = {
  subject: string; html: string; plain: string; signatureHtml: string; signaturePlain: string; issues: Issue[]
}
export type Asset = { digest: string; bytes: number; mediaType: string; originalName: string; createdAtMs: number }
export type Attachment = { digest: string; displayName: string }
export type SelectedAsset = { asset: Asset; reference: Attachment }
export type Limits = { fileBytes: number; messageBytes: number }
export type Signature = {
  id: number | null; accountId: number; revision: number | null; name: string; body: Body; isDefault: boolean
}
export type TemplateDraft = {
  name: string; category: string; tags: string[]; source: Source; signatureId: number | null; noSignature?: boolean; attachments: Attachment[]
}
export type TemplateSummary = {
  id: number; name: string; category: string; tags: string[]; archived: boolean; revision: number
  latestVersion: number | null; latestVersionId: number | null; updatedAtMs: number
}
export type TemplateRecord = {
  id: number; revision: number; archived: boolean; draft: TemplateDraft; assets: Asset[]
  versions: { id: number; version: number; createdAtMs: number }[]
}
export type TemplateVersion = {
  id: number; templateId: number; version: number; source: Source; signatureId: number | null; noSignature?: boolean
  attachments: Attachment[]; assets: Asset[]
}
export type Action = 'archive' | 'unarchive' | 'duplicate' | 'delete'
export type Account = {
  id: number; displayName: string; senderName: string; senderEmail: string; replyTo: string; defaultSender: boolean
  smtp: { health: 'configured' | 'verified' | 'failed' | 'unknown'; lastVerifiedAtMs?: number }
}
export type Audience = {
  lists: number[]; tags: number[]; contacts: number[]; exclusions: number[]; search: string; organization: string; location: string
}
export type Counts = { selected: number; unique: number; duplicates: number; suppressed: number; invalid: number; excluded: number; eligible: number }
export type Recipient = Pick<ContactRow, 'email' | 'firstName' | 'lastName' | 'organization'> & {
  position: number; contactId: number; selections: number; eligible: boolean; reasons: Issue[]
  messageIssues: Issue[]; estimatedBytes: number | null
}
export type AudiencePage = { counts: Counts; issues: Issue[]; recipients: Recipient[] }
export type Rate = { daily: number; hourly: number; intervalSeconds: number }
export type Schedule = { rate: Rate; days: number[]; opens: string; closes: string; timezone: string; startLocal: string }
export type Mode = 'inherit' | 'none' | 'override'
export type Content = {
  description: string; tags: string[]; accountId: number | null; replyMode: Mode; replyTo: string; source: Source
  signatureMode: Mode; signatureId: number | null; schedule: Schedule
}
export type Draft = {
  name: string; step: number; templateVersionId: number | null; content: Content; audience: Audience; attachments: Attachment[]
}
export type Validation = {
  digest: string; validatedAtMs: number; ready: boolean; counts: Counts; errors: Issue[]; warnings: Issue[]
  recipientErrorCounts: Record<string, number>; maximumMessageBytes: number; messageLimitBytes: number
}
export type Revision = { id: number; version: number; preparedAtMs: number }
export type Campaign = {
  id: number; revision: number; editable: boolean; archived: boolean; draft: Draft
  assets: Asset[]; validation: Validation | null; revisions: Revision[]
}
export type CampaignSummary = {
  id: number; name: string; revision: number; state: string; step: number; updatedAtMs: number; preparedCount: number
}
export type Sender = {
  accountId: number; accountRevision: number; name: string; email: string; replyTo: string; health: string
  lastVerifiedAtMs: number | null
}
export type Prepared = Revision & {
  rendererVersion: number; validation: Validation; frozen: {
    draft: Draft; sender: Sender; signature: { name: string } | null; assets: Asset[]
    effectiveRate: Rate; scheduledStartMs: number | null
  }
}
export type MessagePreview = {
  sender: Sender | null; signature: string | null; recipient: Recipient; rendered: Rendered; assets: Asset[]; total: number
}

export const emptyBody = (): Body => ({ rich: { type: 'doc', content: [{ type: 'paragraph' }] }, plain: null })
export const emptySource = (): Source => ({ subject: '', body: emptyBody(), fallbacks: {} })
export const newTemplate = (): TemplateDraft => ({
  name: 'Untitled template', category: '', tags: [], source: emptySource(), signatureId: null, noSignature: false, attachments: [],
})
export const defaultRate: Rate = { daily: 30, hourly: 10, intervalSeconds: 60 }
export const newCampaign = (): Draft => ({
  name: 'Untitled campaign', step: 1, templateVersionId: null, attachments: [],
  audience: { lists: [], tags: [], contacts: [], exclusions: [], search: '', organization: '', location: '' },
  content: { description: '', tags: [], accountId: null, replyMode: 'inherit', replyTo: '', source: emptySource(),
    signatureMode: 'inherit', signatureId: null, schedule: {
      rate: defaultRate, days: [1, 2, 3, 4, 5], opens: '09:00', closes: '17:00', timezone: 'UTC', startLocal: '',
    } },
})
export const saveTemplate = (input: TemplateDraft, id?: number, expected?: number) =>
  call<TemplateRecord>('template_save', { id, expected, input })
export const saveCampaign = (input: Draft, id?: number, expected?: number) =>
  call<Campaign>('campaign_save', { id, expected, input })
export const toTags = (tags: string) => tags.split(',').map((t) => t.trim()).filter(Boolean)
export const displayBytes = (bytes: number) => bytes < 1024 ? bytes + ' B'
  : bytes < 1024 * 1024 ? (bytes / 1024).toFixed(1) + ' KiB' : (bytes / (1024 * 1024)).toFixed(1) + ' MiB'
export const dateTime = (ms: number) => new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' }).format(ms)

const issueText: Record<string, string> = {
  unknown_variable: 'Unknown variable', unknown_fallback: 'Fallback refers to an unknown variable',
  malformed_variable: 'Check the variable syntax', missing_variable: 'Missing value or fallback',
  invalid_subject: 'Enter a subject of up to 512 UTF-8 bytes with no line breaks',
  empty_plain_body: 'Write a message body and include a plain-text alternative',
  invalid_body: 'The message body has unsupported characters', render_limit: 'Rendered content exceeds the message body limit',
  sender_required: 'Choose a sender account', sender_missing: 'The selected sender account was removed',
  sender_incomplete: 'Complete the sender’s SMTP configuration in Email Accounts',
  invalid_sender: 'Check the sender address and display name', invalid_reply_to: 'Enter one valid reply-to address',
  sender_unverified: 'The sender has no current successful connection test',
  sender_verification_historical: 'The most recent successful test reflects account availability at that time',
  signature_account_mismatch: 'Choose a signature associated with the selected sender',
  signature_missing: 'Choose an available sender signature',
  invalid_sending_rate: 'Set valid limits. The hourly limit must be within the daily limit',
  invalid_sending_days: 'Choose at least one sending day', invalid_business_hours: 'Use a same-day window with end after start',
  invalid_timezone: 'Enter a valid IANA timezone such as Asia/Kathmandu',
  invalid_scheduled_start: 'Choose a valid local start time outside any daylight-saving gap or overlap',
  stricter_account_limits: 'The stricter account limits will apply',
  attachment_exceeds_limit: 'Attachment exceeds the workspace file limit',
  attachment_unavailable: 'Managed attachment is missing or has changed',
  message_too_large: 'Estimated MIME size exceeds the message limit',
  audience_source_missing: 'A selected audience source was removed',
  duplicate_selections: 'Overlapping selections resolve to one recipient each',
  no_eligible_recipients: 'Add at least one eligible recipient',
  suppressed: 'Globally suppressed', suppressed_recipients: 'The audience includes globally suppressed recipients',
  invalid_email: 'Invalid address', invalid_recipients: 'The audience includes invalid addresses',
  explicit_exclusion: 'Excluded manually', explicit_exclusions: 'The audience includes manual exclusions',
  snapshot_limit: 'Personalization data exceeds the campaign snapshot limit',
  recipient_content_errors: 'Resolve message errors for eligible recipients',
}

export function describeIssue(issue: Issue, variables: Variable[] = []) {
  const label = variables.find((field) => field.key === issue.field)?.label ?? issue.field
  return [issueText[issue.code] ?? issue.code.replaceAll('_', ' '), label].filter(Boolean).join(' · ')
}

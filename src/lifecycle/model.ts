import type { Attachment, Mode, Rendered } from '../studio/model'

export type Folder = { name: string; sent: boolean; uidValidity: number | null; lastUid: number; highWater: number | null; resetPending: boolean }
export type SyncStatus = {
  revision: number; state: string; failure: string | null; lastSuccessMs: number | null
  historyDays: number; pollMinutes: number; folders: Folder[]
}
export type MessageSummary = {
  id: number; subject: string; sender: string | null; receivedMs: number; origin: string
  classification: string; confidence: string; reason: string; campaignId: number | null; campaignName: string | null
  conversationId: number | null; reviewed: boolean
}
export type Candidate = { jobId: number; email: string; campaign: string; acceptedMs: number | null }
export type Outgoing = {
  jobId: number; messageId: string; to: string; sender: string | null; state: string
  acceptedMs: number | null; createdMs: number; subject: string; plain: string; html: string
}
export type MessageDetail = {
  summary: MessageSummary; payload: { senderName: string; sender: string | null; to: string[]; html: string; plain: string; attachmentCount: number }
  outgoing: Outgoing[]; incoming: MessageSummary[]; candidates: Candidate[]
  contactId: number | null; contactName: string | null; contactEmail: string | null; suppressed: boolean
}

export type Step = { templateVersionId: number; days: number; unit: 'calendar' | 'business'; useAttachments: boolean; signatureMode?: Mode; signatureId?: number | null }
export type SequenceDraft = { name: string; description: string; optOutInstruction: string; steps: Step[] }
export type Sequence = { id: number; name: string; archived: boolean; revision: number; latestVersion: number | null; version: number | null; enrolled: number; active: number }
export type Definition = { id: number; revision: number; archived: boolean; draft: SequenceDraft; versions: { id: number; version: number; createdMs: number }[] }
export type JourneyStep = { ordinal: number; days: number; unit: Step['unit']; content: Rendered; attachments: Attachment[] }
export type SequenceApproval = { name: string; version: number; versionId: number; steps: Step[]; digest: string }
export type Enrollment = {
  id: number; email: string; state: string; ordinal: number; dueMs: number | null; reason: string; revision: number
  executionId: number; campaignName: string; initialJobId: number
}
export type SequenceEvent = { id: number; state: string; code: string; ordinal: number; occurredMs: number }
export type LifecycleMetrics = {
  initialAccepted: number; followUpsAccepted: number; uniqueContacted: number; humanReplies: number; automaticReplies: number
  bounces: number; optOuts: number; active: number; stopped: number; upcoming: number
}

export const messageKinds: [string, string][] = [
  ['human_reply', 'Human reply'], ['automatic_reply', 'Automatic reply'], ['out_of_office', 'Out of office'],
  ['permanent_bounce', 'Permanent bounce'], ['temporary_failure', 'Temporary delivery failure'],
  ['opt_out', 'Opt-out'], ['ambiguous', 'Ambiguous'], ['delivery_notice', 'Delivery notice'],
  ['unrelated', 'Unrelated'], ['provider_sent', 'Provider Sent'],
]

export const kindLabel = (kind: string) => messageKinds.find(([key]) => key === kind)?.[1] ?? kind
export const reviewNeeded = (row: MessageSummary) => !row.reviewed && ['ambiguous', 'probable'].includes(row.confidence)
export const enrollmentActive = (row: Enrollment) => !['replied', 'bounced', 'opted_out', 'completed', 'cancelled'].includes(row.state)
export const newSequence = (): SequenceDraft => ({
  name: '', description: '', optOutInstruction: 'To opt out, reply “unsubscribe”.', steps: [],
})

import { useCallback, useEffect, useState } from 'react'
import { message } from '../data'
import type { Attachment, Rate, Schedule } from '../studio/model'

export type Control = { suspended: boolean; updatedAtMs: number; controlled: boolean; workerFault: boolean }
export type Launch = {
  campaignId: number; revisionId: number; revisionNumber: number; digest: string
  senderName: string; senderEmail: string; eligible: number; excluded: number; newlySuppressed: number
  previousExecution: number | null; previousState: string | null; possibleOverlap: number
  accountTimezone: string; earliestMs: number; estimatedCalendarDays: number
  policy: { schedule: Schedule; rate: Rate; messageLimit: number }; attachments: Attachment[]
}
export type Metrics = {
  total: number; queued: number; scheduled: number; sending: number; accepted: number
  retryWait: number; failed: number; uncertain: number; suppressed: number; cancelled: number; bounced: number
}
export type Execution = {
  id: number; revisionId: number; revisionNumber: number; sequence: number; state: string
  status: string; accountId: number; accountPaused: boolean; accountHealth: string
  globalSuspended: boolean; createdAtMs: number; nextEligibleMs: number | null; lastAcceptedMs: number | null; metrics: Metrics
}
export type Job = {
  id: number; email: string; messageId: string; state: string; dueMs: number; acceptedAtMs: number | null
  attemptCount: number; reason: string | null; smtpCode: number | null
}
export type Attempt = {
  id: number; generation: number; startedAtMs: number; submissionAtMs: number | null; finishedAtMs: number | null
  outcome: string | null; reason: string | null; smtpCode: number | null; providerQueueId: string | null
}
export type ActivityEvent = {
  id: number; occurredAtMs: number; severity: string; category: string; code: string
  campaignId: number | null; accountId: number | null; executionId: number | null; jobId: number | null; smtpCode: number | null
}

export function readable(value: string | null | undefined) {
  if (!value) return '—'
  const words = value.replaceAll('_', ' ')
  return words.slice(0, 1).toUpperCase() + words.slice(1)
}

export function useLive<T>(key: string, load: () => Promise<T>, every: number) {
  const [generation, setGeneration] = useState(0)
  const [last, setLast] = useState<{ key: string; value?: T; error?: string }>()
  const refresh = useCallback(() => setGeneration((value) => value + 1), [])
  useEffect(() => {
    let live = true
    let timer: ReturnType<typeof setTimeout>
    async function poll() {
      try {
        const value = await load()
        if (live) setLast({ key, value })
      } catch (failure) {
        if (live) setLast({ key, error: message(failure) })
      }
      if (live && every) timer = setTimeout(() => void poll(), every)
    }
    void poll()
    return () => { live = false; clearTimeout(timer) }
  }, [key, load, every, generation])
  return { value: last?.key === key ? last.value : undefined, error: last?.key === key ? last.error ?? '' : '', refresh }
}

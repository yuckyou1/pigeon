import { useCallback, useEffect, useRef, useState } from 'react'
import { call, message } from '../data'

export function useQuery<T>(read: () => Promise<T>, dependencies: readonly unknown[], delay = 0) {
  const [generation, setGeneration] = useState(0)
  const [resolved, setResolved] = useState<{ keys: readonly unknown[]; value?: T; error?: string }>()
  const keys = [...dependencies, delay, generation]
  useEffect(() => {
    let live = true
    const timer = setTimeout(() => {
      void read().then((result) => {
        if (live) setResolved({ keys, value: result })
      }, (failure) => {
        if (live) setResolved({ keys, error: message(failure) })
      })
    }, delay)
    return () => { live = false; clearTimeout(timer) }
    // Callers supply the keys for the requested data.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, keys)
  const current = resolved?.keys.length === keys.length && resolved.keys.every((key, index) => Object.is(key, keys[index]))
    ? resolved : undefined
  return { value: current?.value, error: current?.error ?? '', refresh: () => setGeneration((previous) => previous + 1) }
}

type DraftRecord<T> = { id: number; revision: number; draft: T }

export function useDraft<T, R extends DraftRecord<T>>(initial: R, write: (input: T, id?: number, expected?: number) => Promise<R>) {
  const [draft, setDraft] = useState(initial.draft)
  const [record, setRecord] = useState(initial)
  const [status, setStatus] = useState('Draft saved')
  const [error, setError] = useState('')
  const current = useRef({ record: initial, draft: initial.draft, saved: initial.draft, queue: Promise.resolve() })
  const mounted = useRef(false)

  const save = useCallback(() => {
    const state = current.current
    const request = state.queue.then(async () => {
      if (state.saved === state.draft) return state.record
      const values = state.draft
      if (mounted.current) setStatus('Saving draft…')
      try {
        const result = await write(values, state.record.id, state.record.revision)
        state.saved = values
        state.record = result
        if (mounted.current) {
          setRecord(result)
          setStatus(state.draft === values ? 'Draft saved' : 'Unsaved changes')
          setError('')
        }
        return result
      } catch (failure) {
        if (mounted.current) { setStatus('Draft has unsaved changes'); setError(message(failure)) }
        throw failure
      }
    })
    state.queue = request.then(() => {}, () => {})
    return request
  }, [write])

  useEffect(() => {
    mounted.current = true
    return () => { mounted.current = false; void save().catch(() => {}) }
  }, [save])
  useEffect(() => {
    const timer = setTimeout(() => { void save().catch(() => {}) }, 450)
    return () => clearTimeout(timer)
  }, [draft, save])
  useEffect(() => {
    const onSave = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's') {
        event.preventDefault()
        void save().catch(() => {})
      }
    }
    window.addEventListener('keydown', onSave)
    return () => window.removeEventListener('keydown', onSave)
  }, [save])

  function edit(next: T) {
    current.current.draft = next
    setDraft(next)
    setStatus('Unsaved changes')
  }

  function adopt(next: R) {
    current.current.record = next
    current.current.draft = next.draft
    current.current.saved = next.draft
    setRecord(next)
    setDraft(next.draft)
    setStatus('Draft saved')
    setError('')
  }

  return { draft, record, status, error, save, edit, adopt }
}

export const commandList = <T>(command: string, search: string, archived: boolean, offset: number) =>
  call<T[]>(command, { search, archived, offset })

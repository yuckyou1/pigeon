import { useEffect, useState } from 'react'
import { Bell } from 'lucide-react'
import { call } from '../data'
import { DataDialog, InlineError } from '../DataDialog'
import { pageLink, routeQuery } from '../routes'
import { useQuery } from '../studio/hooks'
import { readable } from '../delivery/model'
import { OpsPanel, PageNav, useAction, useOperationsPreferences } from './Common'
import { stamp, today, type Meeting, type Task, type TaskPage } from './model'

const kinds = [
  ['call', 'Call prospect'], ['review_reply', 'Review reply'], ['quotation', 'Prepare quotation'],
  ['information', 'Send requested information'], ['arrange_meeting', 'Arrange meeting'],
  ['manual_follow_up', 'Follow up manually'], ['custom', 'Custom task'],
]
const taskStates = ['open', 'completed', 'cancelled']

export function AgendaEditor({ initial, leadId, contactId, timezone, onClose, onSave }: {
  initial?: Task; leadId?: number; contactId?: number; timezone: string; onClose: () => void; onSave: () => void
}) {
  const [form, setForm] = useState(() => initial
    ? {
        id: initial.id, revision: initial.revision, leadId: initial.leadId, contactId: initial.contactId,
        title: initial.title, description: initial.description, kind: initial.kind, dueDate: initial.dueDate,
        dueTime: initial.dueTime, timezone: initial.timezone, priority: initial.priority, status: initial.status, reminder: initial.reminder,
      }
    : {
        leadId: leadId ?? null, contactId: contactId ?? null, title: '', description: '', kind: 'call', dueDate: today(timezone),
        dueTime: null, timezone, priority: 'normal', status: 'open', reminder: false,
      })
  const action = useAction()
  function update<T extends keyof typeof form>(field: T, value: typeof form[T]) {
    setForm((current) => ({ ...current, [field]: value }))
  }
  return <DataDialog title={initial ? 'Edit task' : 'New task'} onClose={onClose}>
    <form className="ops-form" onSubmit={(event) => { event.preventDefault(); void action.run(async () => {
      await call('ops_save_task', { input: form }); onSave()
    }) }}>
      <label>Task title<input required maxLength={160} value={form.title} onChange={(e) => update('title', e.target.value)} /></label>
      <div className="ops-form-pair">
        <label>Task type<select value={form.kind} onChange={(e) => update('kind', e.target.value)}>
          {kinds.map(([key, label]) => <option value={key} key={key}>{label}</option>)}
        </select></label>
        <label>Priority<select value={form.priority} onChange={(e) => update('priority', e.target.value)}>
          {['low', 'normal', 'high'].map((value) => <option key={value} value={value}>{readable(value)}</option>)}
        </select></label>
      </div>
      <label>Description<textarea rows={3} maxLength={5000} value={form.description} onChange={(e) => update('description', e.target.value)} /></label>
      <div className="ops-form-pair">
        <label>Due date<input type="date" required value={form.dueDate} onChange={(e) => update('dueDate', e.target.value)} /></label>
        <label>Due time (optional)<input type="time" value={form.dueTime ?? ''} onChange={(e) => update('dueTime', e.target.value || null)} /></label>
      </div>
      <label>Timezone<input required maxLength={80} value={form.timezone} onChange={(e) => update('timezone', e.target.value)} /></label>
      <label>Status<select value={form.status} onChange={(e) => update('status', e.target.value)}>
        {taskStates.map((value) => <option key={value} value={value}>{readable(value)}</option>)}
      </select></label>
      <label className="studio-check"><input type="checkbox" checked={form.reminder} onChange={(e) => update('reminder', e.target.checked)} /> Remind me while Pigeon is open</label>
      <InlineError error={action.error} />
      <div className="studio-actions"><button className="data-button" type="button" onClick={onClose}>Cancel</button>
        <button className="data-button data-primary" disabled={action.busy}>Save task</button></div>
    </form>
  </DataDialog>
}

export function MeetingEditor({ initial, leadId, timezone, onClose, onSave }: {
  initial?: Meeting; leadId: number; timezone: string; onClose: () => void; onSave: () => void
}) {
  const [form, setForm] = useState(() => initial
    ? { id: initial.id, revision: initial.revision, leadId, title: initial.title, date: initial.date, time: initial.time,
        timezone: initial.timezone, durationMinutes: initial.durationMinutes, location: initial.location, notes: initial.notes, status: initial.status }
    : { leadId, title: '', date: today(timezone), time: '10:00', timezone, durationMinutes: 30, location: '', notes: '', status: 'scheduled' })
  const action = useAction()
  function update<T extends keyof typeof form>(field: T, value: typeof form[T]) {
    setForm((current) => ({ ...current, [field]: value }))
  }
  return <DataDialog title={initial ? 'Edit meeting' : 'Schedule meeting'} onClose={onClose}>
    <form className="ops-form" onSubmit={(event) => { event.preventDefault(); void action.run(async () => {
      await call('ops_save_meeting', { input: form }); onSave()
    }) }}>
      <label>Meeting title<input required maxLength={160} value={form.title} onChange={(e) => update('title', e.target.value)} /></label>
      <div className="ops-form-pair">
        <label>Date<input type="date" required value={form.date} onChange={(e) => update('date', e.target.value)} /></label>
        <label>Time<input type="time" required value={form.time} onChange={(e) => update('time', e.target.value)} /></label>
      </div>
      <div className="ops-form-pair">
        <label>Timezone<input required maxLength={80} value={form.timezone} onChange={(e) => update('timezone', e.target.value)} /></label>
        <label>Minutes<input type="number" min={5} max={1440} required value={form.durationMinutes} onChange={(e) => update('durationMinutes', Number(e.target.value))} /></label>
      </div>
      <label>Location or meeting URL<input maxLength={1000} value={form.location} onChange={(e) => update('location', e.target.value)} /></label>
      <label>Notes<textarea rows={3} maxLength={5000} value={form.notes} onChange={(e) => update('notes', e.target.value)} /></label>
      <label>Status<select value={form.status} onChange={(e) => update('status', e.target.value)}>
        {['scheduled', 'completed', 'cancelled', 'rescheduled'].map((value) => <option key={value} value={value}>{readable(value)}</option>)}
      </select></label>
      <InlineError error={action.error} />
      <div className="studio-actions"><button className="data-button" type="button" onClick={onClose}>Cancel</button>
        <button className="data-button data-primary" disabled={action.busy}>Save meeting</button></div>
    </form>
  </DataDialog>
}

const groups = ['overdue', 'today', 'upcoming', 'completed', 'cancelled']
export function Tasks() {
  const initial = routeQuery().get('group') ?? ''
  const [group, setGroup] = useState(groups.includes(initial) ? initial : 'today')
  const [offset, setOffset] = useState(0)
  const [edit, setEdit] = useState<Task>()
  const preferences = useOperationsPreferences()
  const result = useQuery(() => call<TaskPage>('ops_tasks', { group, offset }), [group, offset])
  return <div className="ops-stack">
    <div className="studio-tabs ops-tabs" role="group" aria-label="Task groups">
      {groups.map((name) => <button type="button" key={name} aria-pressed={name === group}
        onClick={() => { setGroup(name); setOffset(0) }}>{readable(name)}</button>)}
    </div>
    <InlineError error={result.error} />
    {result.value && <OpsPanel title="Follow-up tasks">
      {!result.value.total && <p className="data-muted">No tasks in this view. Create a task from a lead or contact.</p>}
      {result.value.rows.map((task) => <div className="ops-entry ops-row" key={task.id}>
        <div><strong>{task.title}</strong><small>{stamp(task.dueMs, preferences.value)} · {readable(task.priority)} priority</small>
          {task.completedMs && <small>Completed {stamp(task.completedMs, preferences.value)}</small>}</div>
        <div className="studio-actions">
          {task.leadId && <a className="data-link" href={pageLink('leads', { id: task.leadId })}>Open lead</a>}
          {task.contactId && <a className="data-link" href={pageLink('contacts', { id: task.contactId })}>Open contact</a>}
          <button className="data-button" onClick={() => setEdit(task)}>Edit task</button>
        </div>
      </div>)}
      <PageNav offset={offset} size={30} total={result.value.total} onChange={setOffset} />
    </OpsPanel>}
    {edit && <AgendaEditor initial={edit} timezone={preferences.value?.timezone ?? 'UTC'} onClose={() => setEdit(undefined)}
      onSave={() => { setEdit(undefined); result.refresh() }} />}
  </div>
}

export function Reminders() {
  const [tasks, setTasks] = useState<Task[]>([])
  const action = useAction()
  useEffect(() => {
    let active = true
    async function update() {
      try {
        const due = await call<Task[]>('ops_due_reminders')
        if (active && Array.isArray(due)) setTasks(due)
      } catch { /* A blocked or closing workspace has no active reminders. */ }
    }
    void update()
    const timer = window.setInterval(() => void update(), 60_000)
    return () => { active = false; window.clearInterval(timer) }
  }, [])
  const task = tasks[0]
  if (!task) return null
  return <div className="ops-reminder" aria-live="polite">
    <Bell size={17} aria-hidden="true" /><div><strong>{task.title}</strong><small>Task reminder</small></div>
    <a className="data-link" href={pageLink('overview', { view: 'tasks', group: 'overdue' })}>Open tasks</a>
    <button className="data-button" disabled={action.busy} onClick={() => void action.run(async () => {
      await call('ops_dismiss_reminder', { id: task.id, revision: task.revision }); setTasks((items) => items.filter((item) => item.id !== task.id))
    })}>Dismiss</button><InlineError error={action.error} />
  </div>
}

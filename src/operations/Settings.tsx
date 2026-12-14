import { useState } from 'react'
import { call } from '../data'
import { InlineError } from '../DataDialog'
import { pageLink } from '../routes'
import { OpsPanel, useAction, useOperationsPreferences } from './Common'
import { currencies, type Preferences } from './model'

export function OperationsSettings() {
  const preferences = useOperationsPreferences()
  const backup = useAction()
  const [status, setStatus] = useState('')
  const [restored, setRestored] = useState(false)
  return <div className="ops-stack">
    <InlineError error={preferences.error} />
    {preferences.value?.timezone && <PreferencesForm key={JSON.stringify(preferences.value)} initial={preferences.value} />}
    <OpsPanel title="Backup and restoration">
      <p>Backups contain local workspace records, private messages, and managed attachments. Backup files are unencrypted. Store them in a location you control.</p>
      <p>Passwords and credential-store identifiers are excluded. Suspend dispatch before restoring. Restored workspaces start with delivery paused, inbox coverage unverified, and sender credentials to re-enter and verify.</p>
      <div className="studio-actions">
        <button className="data-button" type="button" disabled={backup.busy || restored} onClick={() => void backup.run(async () => {
          setStatus(''); const result = await call<{ entries: number }>('ops_backup_create')
          setStatus('Workspace backup saved with ' + result.entries + ' verified entries.')
        })}>Create workspace backup</button>
        <button className="data-button" type="button" disabled={backup.busy || restored} onClick={() => void backup.run(async () => {
          setStatus('')
          try {
            const result = await call<{ recoveryFile: string; attachments: number }>('ops_backup_restore')
            setRestored(true); setStatus('Workspace restored. The local recovery backup is ' + result.recoveryFile + '.')
          } catch (failure) {
            if (failure === 'busy') { setStatus('Suspend dispatch and wait for any sending or inbox refresh to finish, then retry.'); return }
            if (failure === 'malformed_file') { setStatus('The selected backup failed its archive or integrity checks.'); return }
            if (failure === 'unsupported_file') { setStatus('The selected backup format or schema is incompatible with this version.'); return }
            throw failure
          }
        })}>Restore workspace</button>
        {restored && <button className="data-button data-primary" onClick={() => window.location.reload()}>Reload workspace</button>}
      </div>
      <InlineError error={backup.error} />
      {status && <p className="ops-entry" aria-live="polite">{status}</p>}
    </OpsPanel>
    <OpsPanel title="Data exports">
      <p><a className="data-link" href={pageLink('overview', { view: 'reports' })}>Open business reports</a> to preview and export CSV or XLSX.</p>
      <p><a className="data-link" href={pageLink('activity')}>Open Activity</a> for sanitized diagnostics.</p>
    </OpsPanel>
  </div>
}

function PreferencesForm({ initial }: { initial: Preferences }) {
  const [form, set] = useState(initial)
  const [saved, setSaved] = useState(false)
  const action = useAction()
  function change<T extends keyof Preferences>(key: T, value: Preferences[T]) {
    set((current) => ({ ...current, [key]: value })); setSaved(false)
  }
  return <OpsPanel title="Business and reporting defaults">
    <form className="ops-form" onSubmit={(event) => {
      event.preventDefault(); void action.run(async () => { await call('ops_save_preferences', { input: form }); setSaved(true) })
    }}>
      <div className="studio-fields">
        <label>Default timezone<input required maxLength={80} placeholder="Asia/Kathmandu" value={form.timezone} onChange={(e) => change('timezone', e.target.value.trim())} /></label>
        <label>Reporting currency<select value={form.currency} onChange={(e) => change('currency', e.target.value as Preferences['currency'])}>
          {currencies.map((currency) => <option key={currency}>{currency}</option>)}
        </select></label>
        <label>Date and time format<select value={form.dateFormat} onChange={(e) => change('dateFormat', e.target.value as Preferences['dateFormat'])}>
          <option value="locale">System locale</option><option value="iso">Year-month-day, 24 hour</option>
        </select></label>
      </div>
      <label className="studio-check"><input type="checkbox" checked={form.reminders} onChange={(e) => change('reminders', e.target.checked)} /> Show local task reminders while Pigeon is open</label>
      <label className="studio-check"><input type="checkbox" checked={form.autoReplyLeads} onChange={(e) => change('autoReplyLeads', e.target.checked)} /> Create a lead for review after a confirmed human reply</label>
      <fieldset className="ops-fieldset"><legend>New campaign sending defaults</legend>
        <div className="studio-fields">
          <label>Daily messages<input required type="number" min={1} max={1000} value={form.sendingDaily} onChange={(e) => change('sendingDaily', Number(e.target.value))} /></label>
          <label>Hourly messages<input required type="number" min={1} max={form.sendingDaily} value={form.sendingHourly} onChange={(e) => change('sendingHourly', Number(e.target.value))} /></label>
          <label>Minimum interval (seconds)<input required type="number" min={15} max={86400} value={form.sendingInterval} onChange={(e) => change('sendingInterval', Number(e.target.value))} /></label>
        </div>
        <p className="data-muted">New drafts use this timezone and these limits. Sender limits still apply during scheduling.</p>
      </fieldset>
      <fieldset className="ops-fieldset"><legend>New inbox settings</legend>
        <div className="studio-fields">
          <label>Search history (days)<input required type="number" min={7} max={365} value={form.inboxDays} onChange={(e) => change('inboxDays', Number(e.target.value))} /></label>
          <label>Refresh interval (minutes)<input required type="number" min={0} max={120} value={form.inboxPoll} onChange={(e) => change('inboxPoll', Number(e.target.value))} /></label>
        </div><p className="data-muted">Use 0 for manual refresh or 2–120 minutes. Change an existing mailbox from Inbox.</p>
      </fieldset>
      <fieldset className="ops-fieldset"><legend>New follow-up step defaults</legend>
        <div className="studio-fields">
          <label>Delay (days)<input required type="number" min={1} max={30} value={form.sequenceDays} onChange={(e) => change('sequenceDays', Number(e.target.value))} /></label>
          <label>Delay unit<select value={form.sequenceUnit} onChange={(e) => change('sequenceUnit', e.target.value as Preferences['sequenceUnit'])}>
            <option value="business">Business days</option><option value="calendar">Calendar days</option>
          </select></label>
        </div>
        <p className="data-muted">These defaults apply when you add a step. Published sequence versions and prepared campaigns keep their saved settings.</p>
      </fieldset>
      <InlineError error={action.error} />
      <div className="studio-actions"><button className="data-button data-primary" disabled={action.busy}>Save business settings</button>
        {saved && <span aria-live="polite">Settings saved.</span>}</div>
    </form>
  </OpsPanel>
}

import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'
import { cp, mkdir, readFile, stat, writeFile } from 'node:fs/promises'
import os from 'node:os'
import path from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { setTimeout as delay } from 'node:timers/promises'
import { expect } from '@playwright/test'
import { exec, invoke, navigate } from './studio-native-support.mjs'

const digest = (data) => createHash('sha256').update(data).digest('hex')
const title = 'Synthetic school renewal'
const number = (db, sql) => db.prepare(sql).get().value

async function openRoute(page, route, heading) {
  await page.evaluate((hash) => { window.location.hash = hash }, route)
  await expect(page.getByRole('heading', { level: 1, name: heading, exact: true })).toBeVisible()
}

export async function verifyOperationsNative(context) {
  let { page } = context
  const { out, root, report, accountId, campaign, version, human, reopen, advance, resume, stop, shot, theme, smtp, pdfSha256, acceptanceRun } = context
  const nativeFile = (name) => path.join(out, name)
  const marker = async (stage, file = '') => {
    await writeFile(nativeFile('dialog-instructions.json'), JSON.stringify({ stage, file, at: new Date().toISOString() }, null, 2) + '\n')
    console.log('PHASE6 ' + stage + ' ' + file)
  }
  const save = async (button, name) => {
    const file = nativeFile(name)
    await marker('native-save', file)
    await button.click()
    await expect.poll(() => stat(file).then((item) => item.isFile() && item.size > 0, () => false),
      { timeout: 240_000, intervals: [250, 750, 1250] }).toBe(true)
    await marker('saved', file)
    return readFile(file)
  }
  const route = (view, params = {}) => '#/' + view + '?' + new URLSearchParams(params)
  const result = {}
  report.operations = result

  await marker('crm')
  const wasStopped = await invoke(page, 'sequence_enrollments', { input: { initialJobId: null, sequenceId: null, search: 'human@', after: null } })
  assert.equal(wasStopped[0].state,'replied')
  assert.equal((await invoke(page,'ops_leads',{ input:{} })).total,0)
  await openRoute(page, route('inbox', { account: accountId, message: human.id }), 'Inbox')
  await expect(page.getByRole('heading', { name: 'Re: Proposal response', exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Create lead', exact: true }).click()
  await page.getByLabel('Opportunity name').fill(title)
  await page.getByRole('dialog').getByRole('button', { name: 'Create lead', exact: true }).click()
  await expect(page.getByRole('heading', { level: 2, name: title })).toBeVisible()
  const id = Number(new URLSearchParams(new URL(page.url()).hash.split('?')[1]).get('id'))
  assert(id > 0)
  const detail = () => invoke(page, 'ops_lead_detail', { id })
  assert.equal((await detail()).campaigns[0].id,campaign.id)
  assert.equal((await detail()).conversations[0].id,human.conversationId)
  await page.getByLabel('Stage for ' + title).selectOption({ label: 'Interested' })
  await expect.poll(async () => (await detail()).lead.stage).toBe('Interested')
  await page.getByLabel('New note').fill('Synthetic decision maker asked for a quotation.')
  await page.getByRole('button', { name: 'Add note', exact: true }).click()
  await expect(page.getByText('Synthetic decision maker asked for a quotation.', { exact: true })).toBeVisible()
  const valueForm = page.locator('form').filter({ has: page.getByLabel('Estimated opportunity', { exact: true }) })
  await valueForm.getByLabel('Estimated opportunity').fill('15001.23')
  await valueForm.getByLabel('Currency').selectOption('NPR')
  await valueForm.getByRole('button', { name: 'Save', exact: true }).click()
  await expect.poll(async () => (await detail()).values[0]?.minor).toBe(1_500_123)

  await navigate(page, 'Settings')
  await page.getByLabel('Default timezone').fill('Asia/Kathmandu')
  await page.getByLabel('Reporting currency').selectOption('USD')
  await page.getByLabel('Date and time format').selectOption('iso')
  await page.getByRole('button', { name: 'Save business settings', exact: true }).click()
  await expect(page.getByText('Settings saved.', { exact: true })).toBeVisible()
  await openRoute(page, route('leads', { id }), 'Leads')
  await page.getByRole('button', { name: 'New task', exact: true }).click()
  await page.getByLabel('Task title').fill('Call the synthetic school')
  await page.getByLabel('Priority').selectOption('high')
  await page.getByRole('button', { name: 'Save task', exact: true }).click()
  await expect(page.getByText('Call the synthetic school', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Schedule meeting', exact: true }).click()
  await page.getByLabel('Meeting title').fill('Synthetic school proposal review')
  await page.getByLabel('Date', { exact: true }).fill('2030-12-15')
  await page.getByLabel('Time', { exact: true }).fill('10:30')
  await page.getByLabel('Location or meeting URL').fill('Synthetic meeting room')
  await page.getByRole('button', { name: 'Save meeting', exact: true }).click()
  await expect(page.getByText('Synthetic school proposal review', { exact: true })).toBeVisible()
  await shot(page, 'dark-crm-lead-agenda.png')
  const ics = await save(page.getByRole('button', { name: 'Export ICS', exact: true }), 'phase6-meeting.ics')
  assert(ics.toString().includes('DTSTART:20301215T044500Z\r\n'))
  assert(ics.toString().includes('SUMMARY:Synthetic school proposal review'))
  result.ics = { sha256:digest(ics), utcStart: '20301215T044500Z' }
  await page.getByLabel('Stage for ' + title).selectOption({ label: 'Converted' })
  await expect.poll(async () => (await detail()).lead.stage).toBe('Converted')
  await page.getByRole('link', { name: 'Pipeline', exact: true }).click()
  await expect(page.getByRole('region', { name: 'Converted', exact: true }).getByRole('link', { name: title })).toBeVisible()
  await theme(page, 'Light')
  await navigate(page, 'Leads')
  await expect(page.getByRole('region', { name: 'Converted', exact: true }).getByRole('link', { name: title })).toBeVisible()
  await shot(page, 'light-crm-pipeline-board.png')
  await page.getByRole('button', { name: 'Table', exact: true }).click()
  await expect(page.getByRole('table').getByRole('link', { name: title })).toBeVisible()
  await shot(page, 'light-crm-leads-table.png')

  const edgeContact = await invoke(page, 'contact_save', { input: { email: 'uncertain@phase6.example.test',
    organization: 'Controlled uncertainty fixture', firstName: 'Synthetic' } })
  const edge = await invoke(page, 'campaign_save', { input: {
    name: 'Controlled uncertain submission', step: 5, templateVersionId: version.id, attachments: version.attachments,
    content: { accountId, source: version.source, schedule: { rate: { daily: 20, hourly: 10, intervalSeconds: 15 },
      days: [1, 2, 3, 4, 5], opens: '09:00', closes: '17:00', timezone: 'UTC', startLocal: '' } },
    audience: { contacts: [edgeContact.id] },
  } })
  await openRoute(page, route('campaigns', { id: edge.id }), 'Campaigns')
  await page.getByRole('button', { name: 'Run validation', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Ready for preparation', exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Review preparation', exact: true }).click()
  await page.getByLabel('Confirm this audience and message revision').check()
  await page.getByRole('button', { name: 'Prepare campaign', exact: true }).click()
  await page.getByRole('button', { name: 'Delivery', exact: true }).click()
  await page.getByRole('button', { name: 'Review launch', exact: true }).click()
  await page.getByLabel(/I have permission to contact this audience/).check()
  await page.getByRole('button', { name: 'Launch execution', exact: true }).click()
  const beforeUncertain = smtp.captures.length
  await advance(50)
  await resume(page)
  await expect.poll(async () => (await invoke(page,'ops_overview')).uncertain.find((record) => record.campaignId === edge.id)?.email,
    { timeout: 20_000 }).toBe(edgeContact.email)
  assert.equal(smtp.captures.length,beforeUncertain + 1)
  assert.equal(smtp.captures.at(-1).outcome,'no_final_reply')
  await stop(page)
  await navigate(page, 'Overview')
  await expect(page.getByRole('link', { name: 'Review uncertain submission', exact: true })).toBeVisible()
  await expect(page.getByRole('link', { name: 'Review human reply', exact: true })).toBeVisible()
  await expect(page.getByRole('link', { name: 'Synthetic school proposal review', exact: true })).toBeVisible()
  await shot(page, 'light-operations-overview.png')
  await page.getByRole('link', { name: 'Review uncertain submission', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Attempt history · uncertain@phase6.example.test', exact: true })).toBeVisible()
  await openRoute(page, route('overview', { view: 'analytics', campaign: campaign.id }), 'Overview')
  const summary = await invoke(page, 'ops_analytics', { input: { campaignId: campaign.id } })
  assert.deepEqual([summary.counts.acceptedInitial,summary.counts.acceptedFollowUps,summary.counts.uniqueContacted,
    summary.counts.humanRespondents,summary.counts.convertedRecipients], [7,4,7,1,1])
  assert.equal(summary.counts.replyRate,1/7)
  assert.equal(summary.counts.conversionRate,1/7)
  await expect(page.getByText('1 of 7 unique contacted addresses', { exact: true }).first()).toBeVisible()
  await shot(page, 'light-campaign-analytics.png')
  result.campaignAnalytics = summary.counts

  await page.getByRole('link', { name: 'Reports', exact: true }).click()
  await page.getByLabel('Report type').selectOption('leads')
  await page.getByRole('button', { name: 'Preview report', exact: true }).click()
  await expect(page.getByRole('region', { name: 'Report preview' }).getByText(title, { exact: true })).toBeVisible()
  await shot(page, 'light-report-preview.png')
  const csv = await save(page.getByRole('button', { name: 'Save CSV', exact: true }), 'phase6-leads.csv')
  assert(csv.toString().includes(title) && csv.toString().includes('1500123,NPR'))
  const xlsx = await save(page.getByRole('button', { name: 'Save XLSX', exact: true }), 'phase6-leads.xlsx')
  const { stdout: sheet } = await exec('tar.exe', ['-xOf', nativeFile('phase6-leads.xlsx'), 'xl/worksheets/sheet1.xml'])
  assert(sheet.includes(title) && sheet.includes('1500123') && sheet.includes('inlineStr') && !sheet.includes('<f>'))
  result.exports = { csvSha256: digest(csv), xlsxSha256: digest(xlsx), rows: 1, selectedReport: 'leads' }

  await navigate(page, 'Settings')
  await shot(page, 'light-business-settings.png')
  const backup = await save(page.getByRole('button', { name: 'Create workspace backup', exact: true }), 'phase6-workspace.pigeonbackup')
  const { stdout: metadata } = await exec('tar.exe', ['-xOf', nativeFile('phase6-workspace.pigeonbackup'), 'manifest.json'])
  const manifest = JSON.parse(metadata)
  assert.equal(manifest.schemaVersion, (await invoke(page, 'workspace_status')).schemaVersion)
  assert.equal(manifest.files['assets/' + pdfSha256].sha256,pdfSha256)
  result.backup = { sha256:digest(backup), verifiedFiles:Object.keys(manifest.files).length, assetSha256:pdfSha256 }

  const destination = path.join(os.tmpdir(),'pigeon-delivery-' + randomUUID())
  await mkdir(destination)
  await cp(path.join(root,'smtp-fixture-ca.pem'),path.join(destination,'smtp-fixture-ca.pem'))
  await cp(path.join(root,'fixture-clock-ms.txt'),path.join(destination,'fixture-clock-ms.txt'))
  page = await reopen(destination)
  assert.equal((await invoke(page, 'contacts_list', { input: { search:'', offset:0, limit:50, sort:'name', descending:false } })).total,0)
  await navigate(page,'Settings')
  await marker('native-open',nativeFile('phase6-workspace.pigeonbackup'))
  await page.getByRole('button', { name: 'Restore workspace', exact: true }).click()
  await expect(page.getByText(/Workspace restored. The local recovery backup is/)).toBeVisible({ timeout: 300_000 })
  await marker('restored')
  await shot(page,'light-restoration-confirmed.png')
  assert((await invoke(page,'delivery_status')).suspended)
  const db = new DatabaseSync(path.join(destination,'workspace.sqlite3'),{ readOnly:true })
  try {
    assert.equal(number(db,"SELECT count(*) AS value FROM contacts"),8)
    assert.equal(number(db,"SELECT count(*) AS value FROM campaigns"),2)
    assert.equal(number(db,"SELECT count(*) AS value FROM leads"),1)
    assert.equal(number(db,"SELECT count(*) AS value FROM delivery_jobs WHERE accepted_at_ms IS NOT NULL"),11)
    assert.equal(number(db,"SELECT count(*) AS value FROM delivery_jobs WHERE state='uncertain'"),1)
    assert.equal(number(db,"SELECT count(*) AS value FROM delivery_executions WHERE state='active'"),0)
    assert.equal(number(db,"SELECT count(*) AS value FROM email_endpoints WHERE credential_slot IS NOT NULL OR health='verified'"),0)
    assert.equal(number(db,"SELECT count(*) AS value FROM inbox_settings WHERE last_success_ms IS NOT NULL OR poll_minutes>0"),0)
  } finally { db.close() }
  assert.equal(digest(await readFile(path.join(destination,'attachments',pdfSha256))),pdfSha256)
  const beforeRestart = smtp.captures.length
  page = await reopen(destination)
  await delay(1600)
  assert.equal(smtp.captures.length,beforeRestart)
  assert((await invoke(page,'delivery_status')).suspended)
  await openRoute(page,route('leads',{id}),'Leads')
  await expect(page.getByRole('heading',{ level:2,name:title })).toBeVisible()
  await expect(page.getByText('Call the synthetic school',{exact:true})).toBeVisible()
  const restored = await invoke(page,'ops_lead_detail',{id})
  assert.equal(restored.lead.stage,'Converted')
  assert.equal(restored.values[0].minor,1_500_123)
  assert.equal(restored.notes.length,1)
  assert.equal(restored.tasks.length,1)
  const prefs = await invoke(page,'ops_preferences')
  assert.deepEqual([prefs.timezone,prefs.currency,prefs.dateFormat,prefs.leadView],['Asia/Kathmandu','USD','iso','table'])
  result.restored = { contacts:8, campaigns:2, leads:1, accepted:11, uncertain:1, recoveredAtStartup:true,
    schedulingSuspended:true, credentialsRemoved:true, inboxCoverageCleared:true, capturedAfterRestore:0, settings:prefs }
  await shot(page,'light-restored-lead-after-restart.png')
  if (acceptanceRun) {
    await navigate(page, 'Overview')
    await page.getByRole('link', { name: 'Review uncertain submission', exact: true }).click()
    await page.getByRole('button', { name: 'Close without resending', exact: true }).click()
    await page.getByRole('button', { name: 'Confirm close without resending', exact: true }).click()
    const read = new DatabaseSync(path.join(destination,'workspace.sqlite3'), { readOnly:true })
    try {
      await expect.poll(() => number(read,"SELECT count(*) AS value FROM delivery_jobs WHERE state='uncertain'")).toBe(0)
      assert.equal(number(read,"SELECT count(*) AS value FROM delivery_jobs WHERE accepted_at_ms IS NOT NULL"), 11)
      assert.equal(smtp.captures.length, beforeRestart)
    } finally { read.close() }
    result.reconciliation = 'Closed the uncertain job after restart without resending; accepted history unchanged.'
    await shot(page,'light-manual-reconciliation.png')
  }
  await reopen()
  await marker('complete')
  report.checks.push('Created and converted a lead from a verified human conversation. Verified independent pipeline stages, notes, exact value, call task, meeting, and currency and date preferences.')
  report.checks.push('Checked actual native ICS, CSV and XLSX output, matched delivery and conversion denominators, and restored verified attachments and delivery records into a fresh isolated profile.')
  report.checks.push('Restored dispatch stayed suspended through restart. Historical accepted and uncertain messages were preserved with zero new submissions.')
  await writeFile(nativeFile('operations-verification.json'),JSON.stringify(result,null,2)+'\n')
}

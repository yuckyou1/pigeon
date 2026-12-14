import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'
import { cp, mkdir, readFile, writeFile } from 'node:fs/promises'
import os from 'node:os'
import path from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { expect } from '@playwright/test'
import { controlledCertificate } from './controlled-mail.mjs'
import { fixture } from './synthetic-contacts.mjs'
import { invoke, native, navigate } from './studio-native-support.mjs'

const exe = path.resolve(process.argv[2] ?? 'src-tauri/target/release/pigeon.exe')
const out = path.resolve(process.argv[3] ?? 'test-results/phase-5-benchmarks')
const root = path.join(os.tmpdir(), 'pigeon-delivery-' + randomUUID())
const sqlPath = path.join(root, 'workspace.sqlite3')
const sizes = [100, 1000, 10000, 50000]
const now = Date.parse('2026-12-07T12:00:00Z')
const report = { executable: exe, sha256: createHash('sha256').update(await readFile(exe)).digest('hex'),
  fixture: 'Production WebView2 with synthetic enrollment cohorts and matching mailbox sizes', measurements: [] }
await mkdir(out, { recursive: true })
await mkdir(root)
const { ca } = await controlledCertificate(path.join(root, 'tls'))
await cp(ca, path.join(root, 'smtp-fixture-ca.pem'))
await writeFile(path.join(root, 'fixture-clock-ms.txt'), String(now))
const workbook = await fixture(root, 0, [['Email Address', 'School Name'],
  ...Array.from({ length: 50000 }, (_, i) => ['school-' + i + '@bench.example.test', 'Synthetic school ' + i])])
await cp(workbook.excel, path.join(root, 'fixture-contacts.xlsx'))

let app
const accounts = new Map()
try {
  app = await native(exe, out, root, undefined, true)
  await navigate(app.page, 'Contacts')
  await app.page.getByRole('button', { name: 'Import contacts', exact: true }).click()
  const importer = app.page.getByRole('dialog', { name: 'Import contacts' })
  await importer.getByRole('button', { name: 'Choose file' }).click()
  for (const label of ['Read columns', 'Preview rows', 'Import options', 'Review import', 'Confirm import', 'Done']) {
    await importer.getByRole('button', { name: label, exact: true }).click({ timeout: 60_000 })
  }
  for (const size of sizes) {
    const email = 'sender-' + size + '@bench.example.test'
    const endpoint = { host: 'localhost', port: 465, security: 'tls', username: email }
    accounts.set(size, await invoke(app.page, 'account_save', { input: {
      displayName: 'Synthetic sender ' + size, senderEmail: email, senderName: 'Fixture', replyTo: '', preset: 'custom',
      smtp: endpoint, imap: { ...endpoint, port: 993 }, smtpPassword: 'synthetic-' + randomUUID(), imapPassword: 'synthetic-' + randomUUID(),
    } }))
  }
  await app.close()
  app = undefined
  const db = new DatabaseSync(sqlPath)
  try {
  assert.equal(db.prepare('SELECT count(*) AS n FROM contacts').get().n, 50000)
  db.exec('PRAGMA foreign_keys=ON; BEGIN IMMEDIATE;')
  const numbers = 'WITH RECURSIVE numbers(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM numbers WHERE n<?) '
  const payload = JSON.stringify({ senderName: 'Synthetic sender', sender: 'synthetic@bench.example.test', to: [], plain: 'Synthetic message body.',
    html: '', inReplyTo: [], references: [], automatic: false, outOfOffice: false, explicitOptOut: false,
    report: false, malformed: false, coverageGap: false, attachmentCount: 0 })
  for (const size of sizes) {
    const id = accounts.get(size)
    db.prepare('INSERT INTO contact_lists(id,label,label_key) VALUES(?,?,?)').run(size, 'Cohort ' + size, 'cohort-' + size)
    db.prepare('INSERT INTO list_members(list_id,contact_id) SELECT ?,id FROM contacts ORDER BY id LIMIT ?').run(size, size)
    db.prepare('INSERT INTO inbox_settings(account_id,history_days,poll_minutes) VALUES(?,30,0)').run(id)
    db.prepare("INSERT INTO inbox_mailboxes(account_id,name,kind,tracked) VALUES(?,'INBOX','inbound',1)").run(id)
    db.prepare(numbers + 'INSERT INTO inbox_messages(account_id,content_key,message_id,sender_key,subject,received_ms,observed_ms,origin,payload,classification,confidence,reason) '
      + "SELECT ?,printf('%064x',n),printf('<fixture-%d@bench.example.test>',n),'synthetic@bench.example.test',"
      + "printf('Synthetic message %d',n),?,?,'inbound',?,'unrelated','unrelated','no_matching_thread' FROM numbers")
      .run(size, id, now, now, payload)
  }
  db.exec('COMMIT; PRAGMA wal_checkpoint(TRUNCATE);')
  } finally { db.close() }
  app = await native(exe, out, root, undefined, true)
  const page = app.page
  assert((await invoke(page, 'delivery_status')).suspended)
  const source = { subject: 'Synthetic proposal for {{organization}}', fallbacks: {},
    body: { plain: null, rich: { type: 'doc', content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Synthetic note for {{organization}}' }] }] } } }
  const template = await invoke(page, 'template_save', { input: {
    name: 'Benchmark step', category: '', tags: [], signatureId: null, attachments: [], source,
  } })
  const stored = await invoke(page, 'template_create_version', { id: template.id, expected: template.revision })
  const templateVersionId = stored.versions[0].id
  for (const recipients of sizes) {
    const accountId = accounts.get(recipients)
    const sequence = await invoke(page, 'sequence_save', { draft: { name: 'Sequence benchmark ' + recipients,
      description: '', optOutInstruction: 'Reply unsubscribe to opt out.',
      steps: [{ templateVersionId, days: 1, unit: 'business', useAttachments: false }] } })
    const versionId = await invoke(page, 'sequence_publish', { id: sequence.id, expected: sequence.revision })
    const campaign = await invoke(page, 'campaign_save', { input: {
      name: 'Protocol benchmark ' + recipients, step: 6, templateVersionId, attachments: [],
      audience: { lists: [recipients] }, content: { accountId, source },
    } })
    const validation = await invoke(page, 'campaign_validate', { id: campaign.id, expected: campaign.revision })
    assert(validation.ready)
    const revision = await invoke(page, 'campaign_finalize', { id: campaign.id, expected: campaign.revision, digest: validation.digest })
    const base = await invoke(page, 'delivery_launch_preview', { campaignId: campaign.id, revisionId: revision.id })
    const approval = await invoke(page, 'sequence_review', { campaignId: campaign.id, revisionId: revision.id, versionId })
    const result = await page.evaluate(async ({ launchArgs, accountId, sequenceId }) => {
      const invoke = (cmd, args) => window.__TAURI_INTERNALS__.invoke(cmd, args)
      async function measure(command, args) {
        const times = []
        let running = true
        function frame(at) { times.push(at); if (running) requestAnimationFrame(frame) }
        requestAnimationFrame(frame)
        await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))
        const start = performance.now()
        const data = await invoke(command, args)
        const elapsedMs = performance.now() - start
        await new Promise((resolve) => requestAnimationFrame(resolve))
        running = false
        return { data, time: { elapsedMs, frames: times.length,
          maxFrameGapMs: Math.max(0, ...times.slice(1).map((at, index) => at - times[index])) } }
      }
      const launch = await measure('delivery_launch_sequence', launchArgs)
      const totals = await measure('sequence_counts', { sequenceId })
      const enroll = await measure('sequence_enrollments', { input: { sequenceId, initialJobId: null, after: null, search: '' } })
      const inbox = await measure('inbox_messages', { input: { accountId, before: null, search: '', campaignId: null, classification: null } })
      return { launch: launch.time, sequenceCounts: totals.time, enrollmentPage: enroll.time, inboxPage: inbox.time,
        enrolled: totals.data.pending_initial, enrollmentRows: enroll.data.length, inboxRows: inbox.data.length }
    }, { accountId, sequenceId: sequence.id, launchArgs: {
      approval: { versionId: approval.versionId, digest: approval.digest, confirmed: true },
      input: { campaignId: campaign.id, revisionId: revision.id, confirmationKey: randomUUID(), digest: base.digest,
        previousExecution: null, eligible: recipients, responsibleUse: true, confirmRepeat: false },
    } })
    assert.deepEqual([result.enrolled, result.enrollmentRows, result.inboxRows], [recipients, 51, 51])
    await navigate(page, 'Sequences')
    await page.getByRole('button', { name: 'Sequence benchmark ' + recipients, exact: true }).click()
    await page.getByRole('button', { name: 'Enrollments', exact: true }).click()
    await expect(page.getByRole('region', { name: 'Sequence enrollments' }).getByRole('row')).toHaveCount(51)
    await navigate(page, 'Inbox')
    await page.locator('.lifecycle-toolbar-fields select').selectOption(String(accountId))
    await expect(page.getByRole('complementary', { name: 'Conversation list' }).getByRole('button')
      .filter({ hasText: 'Synthetic message ' })).toHaveCount(50)
    await expect(page.getByText('Synthetic message body.', { exact: true })).toBeVisible()
    report.measurements.push({ recipients, ...result })
    console.log(JSON.stringify(report.measurements.at(-1)))
    await navigate(page, 'Overview')
  }
} finally {
  if (!app && accounts.size) app = await native(exe, out, root, undefined, true).catch(() => undefined)
  if (app) {
    try {
      const { accounts: stored } = await invoke(app.page, 'accounts_list')
      for (const id of accounts.values()) {
        const account = stored.find((entry) => entry.id === id && /^sender-\d+@bench\.example\.test$/.test(entry.senderEmail))
        if (account) assert.equal(await invoke(app.page, 'account_remove', { id, revision: account.revision, confirmed: true }), 0)
      }
    } finally { await app.close() }
  }
  const db = new DatabaseSync(sqlPath, { readOnly: true })
  report.submissionReservations = db.prepare('SELECT count(*) AS n FROM delivery_reservations').get().n
  report.suspended = Boolean(db.prepare('SELECT suspended FROM dispatch_control').get().suspended)
  db.close()
  assert.equal(report.submissionReservations, 0)
  assert(report.suspended)
  await writeFile(path.join(out, 'renderer.json'), JSON.stringify(report, null, 2) + '\n')
}
assert.equal(report.measurements.length, sizes.length)

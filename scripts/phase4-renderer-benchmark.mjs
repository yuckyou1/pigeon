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
const output = path.resolve(process.argv[3] ?? 'test-results/phase-4-benchmarks')
const root = path.join(os.tmpdir(), 'pigeon-delivery-' + randomUUID())
const sizes = [100, 1000, 10000, 50000]
await mkdir(output, { recursive: true })
await mkdir(root)
const { ca } = await controlledCertificate(path.join(root, 'tls'))
await cp(ca, path.join(root, 'smtp-fixture-ca.pem'))
await writeFile(path.join(root, 'fixture-clock-ms.txt'), String(Date.parse('2026-12-07T12:00:00Z')))
const book = await fixture(root, 0, [
  ['Email Address', 'School Name'],
  ...Array.from({ length: 50000 }, (_, i) => ['recipient' + i + '@bench.example.test', 'School ' + i]),
])
await cp(book.excel, path.join(root, 'fixture-contacts.xlsx'))
const report = {
  executable: exe,
  sha256: createHash('sha256').update(await readFile(exe)).digest('hex'),
  fixture: 'Isolated native Windows production WebView2 with dispatch suspended',
  measurements: [],
}
let app, account
try {
  app = await native(exe, output, root, undefined, true)
  await navigate(app.page, 'Contacts')
  await app.page.getByRole('button', { name: 'Import contacts', exact: true }).click()
  const importer = app.page.getByRole('dialog', { name: 'Import contacts' })
  await importer.getByRole('button', { name: 'Choose file' }).click()
  await expect(importer.getByText('fixture-contacts.xlsx', { exact: true })).toBeVisible()
  await importer.getByRole('button', { name: 'Read columns' }).click()
  await importer.getByRole('button', { name: 'Preview rows' }).click()
  await importer.getByRole('button', { name: 'Import options' }).click()
  await importer.getByRole('button', { name: 'Review import' }).click()
  await importer.getByRole('button', { name: 'Confirm import' }).click()
  await importer.getByRole('button', { name: 'Done' }).click({ timeout: 60000 })
  await app.close()
  app = undefined
  const db = new DatabaseSync(path.join(root, 'workspace.sqlite3'))
  assert.equal(db.prepare('SELECT count(*) AS count FROM contacts').get().count, 50000)
  db.exec('PRAGMA foreign_keys=ON; BEGIN IMMEDIATE;')
  for (const size of sizes) {
    db.prepare('INSERT INTO contact_lists(id,label,label_key) VALUES(?,?,?)').run(size, 'Cohort ' + size, 'cohort-' + size)
    db.prepare('INSERT INTO list_members(list_id,contact_id) SELECT ?,id FROM contacts ORDER BY id LIMIT ?').run(size, size)
  }
  db.exec('COMMIT; PRAGMA wal_checkpoint(TRUNCATE);')
  db.close()
  app = await native(exe, output, root, undefined, true)
  const endpoint = { host: 'localhost', port: 465, security: 'tls', username: 'queue-bench@example.test' }
  account = await invoke(app.page, 'account_save', { input: { displayName: 'Synthetic queue benchmark', senderEmail: endpoint.username,
    senderName: 'Fixture', replyTo: '', preset: 'custom', smtp: endpoint, imap: { ...endpoint, port: 993 },
    smtpPassword: 'synthetic-' + randomUUID(), imapPassword: 'synthetic-' + randomUUID(),
  } })
  assert((await invoke(app.page, 'delivery_status')).suspended)
  for (const recipients of sizes) {
    const prepared = await invoke(app.page, 'campaign_save', { input: {
      name: 'Queue benchmark ' + recipients, step: 6, templateVersionId: null, attachments: [],
      content: { accountId: account, source: {
        subject: 'Notice for {{organization}}', fallbacks: {}, body: {
          rich: { type: 'doc', content: [{ type: 'paragraph', content: [{ type: 'text', text: 'नमस्ते {{organization}}' }] }] }, plain: null,
        },
      } }, audience: { lists: [recipients] },
    } })
    const validation = await invoke(app.page, 'campaign_validate', { id: prepared.id, expected: prepared.revision })
    assert(validation.ready)
    const revision = await invoke(app.page, 'campaign_finalize', { id: prepared.id, expected: prepared.revision, digest: validation.digest })
    const preview = await invoke(app.page, 'delivery_launch_preview', { campaignId: prepared.id, revisionId: revision.id })
    assert.equal(preview.eligible, recipients)
    await navigate(app.page, 'Campaigns')
    const measurement = await app.page.evaluate(async ({ campaignId, revisionId, digest, eligible, confirmationKey }) => {
      const invoke = (command, args) => window.__TAURI_INTERNALS__.invoke(command, args)
      async function measure(run) {
        const frames = []
        let active = true
        function tick(now) { frames.push(now); if (active) requestAnimationFrame(tick) }
        requestAnimationFrame(tick)
        await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))
        const start = performance.now()
        const result = await run()
        const elapsedMs = performance.now() - start
        await new Promise((resolve) => requestAnimationFrame(resolve))
        active = false
        return { result, timing: { elapsedMs, frames: frames.length,
          maxFrameGapMs: Math.max(0, ...frames.slice(1).map((at, index) => at - frames[index])) } }
      }
      const queue = await measure(() => invoke('delivery_launch', { input: {
        campaignId, revisionId, digest, eligible, confirmationKey, previousExecution: null, responsibleUse: true, confirmRepeat: false,
      } }))
      const stats = await measure(() => invoke('delivery_executions', { campaignId, offset: 0 }))
      const page = await measure(() => invoke('delivery_jobs', { input: { executionId: queue.result, afterId: 0, search: '' } }))
      return { queue: queue.timing, monitor: stats.timing, page: page.timing, count: stats.result[0].metrics.total, rows: page.result.length }
    }, { campaignId: prepared.id, revisionId: revision.id, digest: preview.digest, eligible: recipients, confirmationKey: randomUUID() })
    assert.equal(measurement.count, recipients)
    assert.equal(measurement.rows, 51)
    report.measurements.push({ recipients, ...measurement })
    console.log(JSON.stringify(report.measurements.at(-1)))
  }
} finally {
  if (app) {
    if (account) {
      const { accounts } = await invoke(app.page, 'accounts_list')
      const sender = accounts.find((candidate) => candidate.id === account && candidate.senderEmail === 'queue-bench@example.test')
      if (sender) assert.equal(await invoke(app.page, 'account_remove', { id: sender.id, revision: sender.revision, confirmed: true }), 0)
    }
    await app.close()
  }
  const db = new DatabaseSync(path.join(root, 'workspace.sqlite3'), { readOnly: true })
  report.boundaries = db.prepare('SELECT count(*) AS count FROM delivery_reservations').get().count
  db.close()
  assert.equal(report.boundaries, 0)
  await writeFile(path.join(output, 'renderer.json'), JSON.stringify(report, null, 2) + '\n')
}
assert.equal(report.measurements.length, sizes.length)

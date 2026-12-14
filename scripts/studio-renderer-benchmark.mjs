import assert from 'node:assert/strict'
import { mkdir, mkdtemp, writeFile } from 'node:fs/promises'
import os from 'node:os'
import path from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { expect } from '@playwright/test'
import { invoke, native, navigate } from './studio-native-support.mjs'
import { fixture } from './synthetic-contacts.mjs'

const exe = path.resolve(process.argv[2] ?? '.tooling/pigeon-phase3-qa.exe')
const out = path.resolve(process.argv[3] ?? 'test-results/phase-3-benchmark')
if (!path.basename(exe).endsWith('-qa.exe')) throw new Error('Use a QA build with isolated profile support.')
await mkdir(out, { recursive: true })
const profile = await mkdtemp(path.join(os.tmpdir(), 'pigeon-phase2-studio-bench-'))
let app
const report = { executable: exe, builds: 'Native WebView2 with the QA-only temporary workspace switch', measurements: [] }
try {
  await fixture(profile, 50000)
  app = await native(exe, out, profile, path.join(profile, 'benchmark-50000.csv'))
  await navigate(app.page, 'Contacts')
  await app.page.getByRole('button', { name: 'Import contacts', exact: true }).click()
  const importer = app.page.getByRole('dialog', { name: 'Import contacts' })
  await importer.getByRole('button', { name: 'Choose file' }).click()
  await expect(importer.getByText('benchmark-50000.csv', { exact: true })).toBeVisible()
  await importer.getByRole('button', { name: 'Read columns' }).click()
  await importer.getByRole('button', { name: 'Preview rows' }).click()
  await importer.getByRole('button', { name: 'Import options' }).click()
  await importer.getByRole('button', { name: 'Review import' }).click()
  await importer.getByRole('button', { name: 'Confirm import' }).click()
  await importer.getByRole('button', { name: 'Done' }).click({ timeout: 45000 })
  await app.close()
  app = undefined
  // The native importer populates FTS indexes using Pigeon's bundled SQLite.
  const db = new DatabaseSync(path.join(profile, 'workspace.sqlite3'))
  assert.equal(db.prepare('SELECT count(*) AS count FROM contacts').get().count, 50000)
  db.exec("PRAGMA foreign_keys=ON; BEGIN IMMEDIATE; INSERT INTO email_accounts(id,display_name,sender_email,sender_name,reply_to,preset) VALUES(1,'Fixture','sender@example.test','Fixture Sender','','custom');")
  db.exec("INSERT INTO email_endpoints(account_id,protocol,host,port,security,username,credential_slot) VALUES(1,'smtp','localhost',465,'tls','fixture','fixture-reference-only');")
  db.exec("INSERT INTO contact_lists(id,label,label_key) VALUES(1,'100','100'),(2,'1,000','1000'),(3,'10,000','10000'),(4,'50,000','50000'),(5,'Overlapping half','overlap');")
  db.exec("INSERT INTO list_members(list_id,contact_id) SELECT l.id,c.id FROM contacts c JOIN contact_lists l ON l.id<5 AND c.id<=CAST(l.label_key AS INTEGER);")
  db.exec("INSERT INTO list_members(list_id,contact_id) SELECT 5,id FROM contacts WHERE id%2=0;")
  db.exec("INSERT INTO suppressions(email_key,email,reason,source,added_at_ms) SELECT email_key,email,'Fixture','manual',0 FROM contacts WHERE id%10=0; COMMIT; PRAGMA wal_checkpoint(TRUNCATE);")
  db.close()
  app = await native(exe, out, profile)
  for (const [index, count] of [100, 1000, 10000, 50000].entries()) {
    const record = await invoke(app.page, 'campaign_save', { input: {
      name: 'Synthetic renderer ' + count, step: 5, templateVersionId: null, attachments: [],
      content: {
        accountId: 1,
        source: {
          subject: 'Proposal for {{organization}}',
          fallbacks: {},
          body: {
            rich: { type: 'doc', content: [{ type: 'paragraph', content: [{ type: 'text', text: 'नमस्ते {{first_name | default: "साथी"}}!' }] }] },
            plain: null,
          },
        },
      },
      audience: { lists: index === 3 ? [index + 1, 5] : [index + 1] },
    } })
    await navigate(app.page, 'Campaigns')
    const rendered = await app.page.evaluate(async ({ id, expected }) => {
      const invoke = (command, args) => window.__TAURI_INTERNALS__.invoke(command, args)
      const observe = async (run) => {
        const frames = []
        let active = true
        const tick = (now) => { frames.push(now); if (active) requestAnimationFrame(tick) }
        requestAnimationFrame(tick)
        await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))
        const start = performance.now()
        const result = await run()
        const elapsedMs = performance.now() - start
        await new Promise((resolve) => requestAnimationFrame(resolve))
        active = false
        return { result, elapsedMs, frames: frames.length, maxGapMs: Math.max(0, ...frames.slice(1).map((time, index) => time - frames[index])) }
      }
      const { result, ...validation } = await observe(() => invoke('campaign_validate', { id, expected }))
      if (!result.ready) throw new Error('Unexpected fixture validation errors')
      const { result: prepared, ...finalization } = await observe(() => invoke('campaign_finalize', { id, expected, digest: result.digest }))
      return { validation, finalization, counts: prepared.validation.counts }
    }, { id: record.id, expected: record.revision })
    assert.equal(rendered.counts.unique, count)
    assert.equal(rendered.counts.suppressed, count / 10)
    report.measurements.push({ recipients: count, ...rendered })
    console.log(JSON.stringify(report.measurements.at(-1)))
  }
} finally {
  if (app) await app.close()
  await writeFile(path.join(out, 'renderer.json'), JSON.stringify(report, null, 2) + '\n')
}

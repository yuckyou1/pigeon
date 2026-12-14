import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { createHash, randomUUID } from 'node:crypto'
import { copyFile, mkdir, readFile, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import path from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { controlledCertificate } from './controlled-mail.mjs'
import { invoke, native, navigate } from './studio-native-support.mjs'

const [operation, binary, directory] = process.argv.slice(2)
const output = path.resolve(directory)
await mkdir(output, { recursive: true })
const stateFile = path.join(output, 'private-upgrade-state')
const hash = data => createHash('sha256').update(data).digest('hex')
const sender = 'upgrade@example.test'
const tables = ['schema_migrations', 'workspace_preferences', 'contacts', 'contact_lists', 'templates',
  'attachment_blobs', 'campaign_revisions', 'delivery_jobs', 'suppressions', 'sequence_enrollments',
  'leads', 'crm_tasks', 'operations_preferences']
const source = 'test-results/phase-7/native-retry/phase6-workspace.pigeonbackup'
const baseline = JSON.parse(await readFile('acceptance-evidence/phase-7/156506c-windows-acceptance/fixture/operations-verification.json', 'utf8'))

function preservation(root) {
  const db = new DatabaseSync(path.join(root, 'workspace.sqlite3'), { readOnly: true })
  try {
    const records = Object.fromEntries(tables.map(table => [table,
      db.prepare(`SELECT * FROM ${table}`).all().map(row => JSON.stringify(row)).sort()]))
    const counts = Object.fromEntries(Object.entries(records).map(([table, rows]) => [table, rows.length]))
    const accepted = db.prepare('SELECT count(*) AS value FROM delivery_jobs WHERE accepted_at_ms IS NOT NULL').get().value
    const uncertain = db.prepare("SELECT count(*) AS value FROM delivery_jobs WHERE state='uncertain'").get().value
    const suspended = db.prepare('SELECT suspended FROM dispatch_control').get().suspended === 1
    const attempts = db.prepare('SELECT count(*) AS value FROM delivery_attempts').get().value
    return { counts, dataHash: hash(JSON.stringify(records)), accepted, uncertain, suspended, attempts }
  } finally { db.close() }
}

let root, saved
if (operation === 'seed') {
  assert.equal(hash(await readFile(source)), baseline.backup.sha256)
  root = path.join(tmpdir(), 'pigeon-delivery-' + randomUUID())
  await mkdir(root)
  await mkdir(path.join(root, 'attachments'))
  const extract = name => execFileSync('tar.exe', ['-xOf', source, name], { maxBuffer: 16 * 1024 * 1024 })
  const digest = baseline.backup.assetSha256
  assert.match(digest, /^[a-f0-9]{64}$/)
  const attachment = extract(`assets/${digest}`)
  assert.equal(hash(attachment), digest)
  await writeFile(path.join(root, 'workspace.sqlite3'), extract('workspace.sqlite3'))
  await writeFile(path.join(root, 'attachments', digest), attachment)
  const tls = await controlledCertificate(path.join(root, 'tls'))
  await copyFile(tls.ca, path.join(root, 'smtp-fixture-ca.pem'))
  await writeFile(path.join(root, 'fixture-clock-ms.txt'), String(Date.parse('2026-12-09T10:00:00Z')))
} else {
  assert(['verify', 'cleanup'].includes(operation))
  saved = JSON.parse(await readFile(stateFile, 'utf8'))
  root = saved.root
  assert(path.dirname(root) === tmpdir() && /^pigeon-delivery-[a-f0-9-]{36}$/.test(path.basename(root)))
}

const app = await native(path.resolve(binary), output, root, undefined, true)
const page = app.page
let senderId = saved?.senderId
try {
  const about = await invoke(page, 'workspace_status')
  const dispatch = await invoke(page, 'delivery_status')
  assert.deepEqual([dispatch.suspended, dispatch.controlled], [true, true])
  if (operation === 'cleanup') {
    const account = (await invoke(page, 'accounts_list')).accounts.find(entry => entry.id === senderId && entry.senderEmail === sender)
    if (account) await invoke(page, 'account_remove', { id: senderId, revision: account.revision, confirmed: true })
    senderId = undefined
  } else {
    assert.equal(about.appVersion, operation === 'seed' ? '0.1.0-dev' : '0.1.1-dev')
  }
  if (operation === 'seed') {
    senderId = await invoke(page, 'account_save', { input: {
      displayName: 'Synthetic upgrade sender', senderEmail: sender, senderName: 'Upgrade fixture', replyTo: sender, preset: 'custom',
      smtp: { host: '127.0.0.1', port: 9, username: sender, security: 'tls' },
      imap: { host: '127.0.0.1', port: 9, username: sender, security: 'tls' },
      smtpPassword: 'synthetic-' + randomUUID(),
    } })
    if (preservation(root).counts.contact_lists === 0) {
      await invoke(page, 'catalog_save', { input: { kind: 'list', label: 'Synthetic upgrade list' } })
    }
    const state = preservation(root)
    assert.equal(state.accepted, 11)
    assert.equal(state.uncertain, 1)
    assert(tables.every(table => state.counts[table] > 0))
    assert((await invoke(page, 'accounts_list')).accounts.some(account => account.id === senderId && account.smtp.hasCredential))
    await writeFile(stateFile, JSON.stringify({ root, senderId, ...state }) + '\n')
  } else if (operation === 'verify') {
    await new Promise(resolve => setTimeout(resolve, 1500))
    const state = preservation(root)
    assert.deepEqual(state, { counts: saved.counts, dataHash: saved.dataHash,
      accepted: saved.accepted, uncertain: saved.uncertain, suspended: true, attempts: saved.attempts })
    const asset = await readFile(path.join(root, 'attachments', baseline.backup.assetSha256))
    assert.equal(hash(asset), baseline.backup.assetSha256)
    const account = (await invoke(page, 'accounts_list')).accounts.find(entry => entry.id === senderId)
    assert(account.smtp.hasCredential)
    assert.equal(await invoke(page, 'account_remove', { id: senderId, revision: account.revision, confirmed: true }), 0)
    senderId = undefined
    await navigate(page, 'Leads')
    await page.screenshot({ path: path.join(output, 'upgraded-synthetic-leads.png') })
    await writeFile(path.join(output, 'upgrade-data.json'), JSON.stringify({ ...state,
      earlierAppVersion: '0.1.0-dev', newerAppVersion: about.appVersion, schemaVersion: about.schemaVersion,
      credentialReferencePreserved: true, syntheticCredentialRemoved: true,
      attachmentVerified: true, automaticReplays: 0, externalEmails: 0,
    }, null, 2) + '\n')
  }
} catch (error) {
  if (senderId !== undefined) {
    const account = (await invoke(page, 'accounts_list').catch(() => ({ accounts: [] }))).accounts.find(entry => entry.id === senderId)
    if (account) await invoke(page, 'account_remove', { id: senderId, revision: account.revision, confirmed: true }).catch(() => {})
  }
  throw error
} finally { await app.close() }

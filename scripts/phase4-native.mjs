import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'
import { cp, mkdir, readFile, rename, unlink, writeFile } from 'node:fs/promises'
import os from 'node:os'
import path from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { setTimeout as delay } from 'node:timers/promises'
import { expect } from '@playwright/test'
import { simpleParser } from 'mailparser'
import { controlledDelivery } from './controlled-delivery.mjs'
import { fixture } from './synthetic-contacts.mjs'
import { exec, invoke, native, navigate } from './studio-native-support.mjs'

const exe = path.resolve(process.argv[2] ?? 'src-tauri/target/release/pigeon.exe')
const out = path.resolve(process.argv[3] ?? 'test-results/phase-4-native')
const root = path.join(os.tmpdir(), 'pigeon-delivery-' + randomUUID())
await mkdir(out, { recursive: true })
await mkdir(root)
const report = {
  executable: exe, sha256: createHash('sha256').update(await readFile(exe)).digest('hex'),
  fixture: { isolated: true, endpoint: 'TLS loopback only', recipients: 'reserved .test domain', simulatedClock: true },
  checks: [], screenshots: [], pageErrors: [], externalRequests: [],
}
const credentials = { user: 'phase4-outbound@example.test', password: 'synthetic-' + randomUUID() }
const server = await controlledDelivery(path.join(root, 'tls'), credentials)
await cp(server.ca, path.join(root, 'smtp-fixture-ca.pem'))
const names = ['accepted-one', 'accepted-two', 'temporary', 'permanent', 'uncertain', 'held', 'suppressed']
const contacts = names.map((slug, index) => [slug + '@phase4.example.test', 'Fixture School ' + (index + 1),
  ['आशा', 'रवि', 'किरण', 'समीर', 'तारा', 'नीरा', 'माया'][index], '', 'काठमाडौँ'])
const workbook = await fixture(root, 0, [['Email Address', 'School Name', 'First Name', 'Phone', 'Location'], ...contacts])
await cp(workbook.excel, path.join(root, 'fixture-contacts.xlsx'))
const pdf = path.join(root, 'fixture-proposal.pdf')
const displayPdf = 'प्रस्ताव.pdf'
function syntheticPdf() {
  const objects = [
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
    '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>',
    '<< /Length 0 >>\nstream\nendstream',
  ]
  let content = '%PDF-1.4\n'
  const offsets = objects.map((object, index) => {
    const offset = content.length
    content += (index + 1) + ' 0 obj\n' + object + '\nendobj\n'
    return offset
  })
  const xref = content.length
  return content + 'xref\n0 5\n0000000000 65535 f \n' + offsets.map((offset) => String(offset).padStart(10, '0') + ' 00000 n \n').join('') +
    'trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n' + xref + '\n%%EOF\n'
}
await writeFile(pdf, syntheticPdf())
const pdfHash = createHash('sha256').update(await readFile(pdf)).digest('hex')
let clock = Date.parse('2026-12-07T12:00:00Z')
async function time(seconds = 0) {
  clock += seconds * 1000
  const staged = path.join(root, 'clock.stage')
  await writeFile(staged, String(clock))
  await rename(staged, path.join(root, 'fixture-clock-ms.txt'))
}
await time()

let app, capture, account, failure
let recording = true
const frames = []
const recorder = (async () => {
  while (recording) {
    if (capture && process.env.PIGEON_FFMPEG && frames.length < 1400) {
      const frame = await capture.screenshot({ type: 'jpeg', quality: 75, timeout: 2200 }).catch(() => undefined)
      if (frame) frames.push(frame)
    }
    await delay(180)
  }
})()
async function reopen() {
  capture = undefined
  if (app) await app.close()
  app = await native(exe, out, root, undefined, true)
  const page = app.page
  page.on('pageerror', (error) => report.pageErrors.push(String(error)))
  page.on('request', (request) => {
    const host = new URL(request.url()).hostname
    if (!['', 'tauri.localhost', 'ipc.localhost', 'localhost'].includes(host)) report.externalRequests.push(host)
  })
  await page.setViewportSize({ width: 1280, height: 800 })
  capture = page
  return page
}
async function shot(page, name) {
  await page.screenshot({ path: path.join(out, name), scale: 'css' })
  report.screenshots.push(name)
}
async function theme(page, choice) {
  await navigate(page, 'Settings')
  await page.getByRole('radio', { name: choice, exact: true }).click()
  await expect(page.getByRole('radio', { name: choice, exact: true })).toBeChecked()
}
async function openDelivery(page) {
  await navigate(page, 'Campaigns')
  await page.getByRole('button', { name: 'Controlled school outreach', exact: true }).click()
  await page.getByRole('button', { name: 'Delivery', exact: true }).click()
}
async function resumeDispatch(page) {
  await page.getByRole('button', { name: 'Dispatch suspended', exact: true }).click()
  await page.getByRole('button', { name: 'Resume dispatch', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Emergency stop', exact: true })).toBeVisible()
}
const expectedAddress = (name) => name + '@phase4.example.test'
const byEmail = (page, name) => page.getByRole('row').filter({ has: page.getByRole('button', { name: expectedAddress(name), exact: true }) })
const state = (page, name, status) => expect(byEmail(page, name).getByRole('cell', { name: status, exact: true })).toBeVisible({ timeout: 15000 })

try {
  let page = await reopen()
  const initial = await invoke(page, 'delivery_status')
  assert(initial.suspended && initial.controlled)
  await theme(page, 'Light')
  await navigate(page, 'Contacts')
  await page.getByRole('button', { name: 'Import contacts', exact: true }).click()
  const importer = page.getByRole('dialog', { name: 'Import contacts' })
  await importer.getByRole('button', { name: 'Choose file' }).click()
  await expect(importer.getByText('fixture-contacts.xlsx', { exact: true })).toBeVisible()
  await importer.getByRole('button', { name: 'Read columns' }).click()
  await importer.getByRole('button', { name: 'Preview rows' }).click()
  await shot(page, 'light-school-import.png')
  await importer.getByRole('button', { name: 'Import options' }).click()
  await importer.getByRole('button', { name: 'Review import' }).click()
  await importer.getByRole('button', { name: 'Confirm import' }).click()
  await importer.getByRole('button', { name: 'Done' }).click()
  const imported = await invoke(page, 'contacts_list', { input: { search: '', offset: 0, limit: 50, sort: 'name' } })
  assert.equal(imported.total, names.length)
  const endpoint = { host: 'localhost', username: credentials.user, port: server.smtp, security: 'tls' }
  account = await invoke(page, 'account_save', { input: {
    displayName: 'Local SMTP fixture', senderEmail: credentials.user, senderName: 'परीक्षण Partnerships',
    replyTo: 'replies@phase4.example.test', preset: 'custom', smtp: endpoint,
    imap: { ...endpoint, port: 993 }, smtpPassword: credentials.password, imapPassword: credentials.password,
  } })
  await invoke(page, 'campaign_account_rate', { accountId: account, input: { daily: 20, hourly: 10, intervalSeconds: 15 } })
  await navigate(page, 'Email Accounts')
  await expect(page.getByText('Local SMTP fixture', { exact: true })).toBeVisible()
  await shot(page, 'light-controlled-account.png')
  await navigate(page, 'Templates')
  await page.getByRole('button', { name: 'New template' }).click()
  await page.getByLabel('Template name').fill('Controlled school proposal')
  await page.getByRole('textbox', { name: 'Subject', exact: true }).fill('प्रस्ताव for {{organization}}')
  await page.getByRole('textbox', { name: 'Rich-text body' }).fill('नमस्ते {{first_name}}, please see the proposal.')
  await page.getByRole('button', { name: 'Add attachments' }).click()
  await expect(page.getByText('fixture-proposal.pdf', { exact: true })).toBeVisible()
  await page.locator('.studio-contact-picker select').selectOption(String(imported.rows.find((row) => row.email === expectedAddress(names[0])).id))
  await expect(page.getByText('प्रस्ताव for Fixture School 1', { exact: true })).toBeVisible()
  await shot(page, 'light-personalized-template.png')
  await page.getByRole('button', { name: 'Create version', exact: true }).click()
  await expect(page.getByText('Version 1 saved.', { exact: true })).toBeVisible()
  const [template] = await invoke(page, 'templates_list', { search: 'Controlled school proposal', archived: false, offset: 0 })
  const saved = await invoke(page, 'template_detail', { id: template.id })
  const version = await invoke(page, 'template_version', { id: saved.versions[0].id })
  const campaign = await invoke(page, 'campaign_save', { input: {
    name: 'Controlled school outreach', step: 5, templateVersionId: version.id,
    attachments: version.attachments.map((item) => ({ ...item, displayName: displayPdf })),
    content: { accountId: account, source: version.source, schedule: {
      rate: { daily: 20, hourly: 10, intervalSeconds: 15 }, days: [1, 2, 3, 4, 5],
      opens: '09:00', closes: '17:00', timezone: 'UTC', startLocal: '',
    } }, audience: { organization: 'Fixture School' },
  } })
  await navigate(page, 'Campaigns')
  await page.getByRole('button', { name: 'Controlled school outreach', exact: true }).click()
  await page.getByRole('button', { name: 'Run validation', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Ready for preparation', exact: true })).toBeVisible()
  await shot(page, 'light-recipient-preview.png')
  await page.getByRole('button', { name: 'Review preparation', exact: true }).click()
  await page.getByLabel('Confirm this audience and message revision').check()
  await page.getByRole('button', { name: 'Prepare campaign', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Prepared revision 1', exact: true })).toBeVisible()
  const prepared = await invoke(page, 'campaign_detail', { id: campaign.id })
  const revision = prepared.revisions[0].id
  const expected = new Map()
  for (const position of names.keys()) {
    const preview = await invoke(page, 'campaign_preview', { id: campaign.id, position, revisionId: revision })
    expected.set(preview.recipient.email, preview.rendered)
  }
  await unlink(pdf)
  await page.getByRole('button', { name: 'Delivery', exact: true }).click()
  await page.getByRole('button', { name: 'Review launch', exact: true }).click()
  await page.getByLabel(/I have permission to contact this audience/).check()
  await shot(page, 'light-launch-confirmation.png')
  await page.getByRole('button', { name: 'Launch execution', exact: true }).click()
  await expect(byEmail(page, 'accepted-one')).toBeVisible()
  assert.equal(server.captures.length, 0)
  report.checks.push('Imported synthetic XLSX, configured the loopback sender, attached the PDF, prepared and explicitly queued the verified revision')
  await resumeDispatch(page)
  await state(page, 'accepted-one', 'Accepted')
  await page.getByRole('button', { name: 'Pause campaign', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Execution 1 · Paused' })).toBeVisible()
  await time(20)
  await delay(600)
  assert.equal(server.captures.length, 1)
  await invoke(page, 'suppression_add', { email: expectedAddress('suppressed'), reason: 'Synthetic dispatch-time suppression' })
  await state(page, 'suppressed', 'Suppressed')
  await page.getByRole('button', { name: 'Resume campaign', exact: true }).click()
  await state(page, 'accepted-two', 'Accepted')
  await time(20)
  await state(page, 'temporary', 'Retry wait')
  await time(20)
  await state(page, 'permanent', 'Failed')
  await state(page, 'uncertain', 'Uncertain')
  await shot(page, 'light-delivery-outcomes.png')
  const capturedBefore = server.captures.length
  assert.equal(capturedBefore, 4)
  await page.getByRole('button', { name: 'Emergency stop', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Dispatch suspended', exact: true })).toBeVisible()
  await time(80)
  await delay(650)
  assert.equal(server.captures.length, capturedBefore)
  report.checks.push('Campaign pause held SMTP traffic, late suppression prevented submission, and the loopback SMTP fixture produced accepted, retryable, permanent and uncertain outcomes')

  await theme(page, 'Dark')
  page = await reopen()
  assert((await invoke(page, 'delivery_status')).suspended)
  await openDelivery(page)
  await state(page, 'accepted-one', 'Accepted')
  await state(page, 'uncertain', 'Uncertain')
  await shot(page, 'dark-restarted-suspended.png')
  assert.equal(server.captures.length, capturedBefore)
  await byEmail(page, 'uncertain').getByRole('button').click()
  await expect(page.getByRole('region', { name: 'Recipient attempt history' })).toBeVisible()
  await shot(page, 'dark-uncertain-attempt.png')
  await page.getByRole('button', { name: 'Record external acceptance', exact: true }).click()
  await page.getByRole('button', { name: 'Confirm record external acceptance', exact: true }).click()
  await state(page, 'uncertain', 'Accepted')
  await resumeDispatch(page)
  for (let index = 0; index < 3; index++) { await time(20); await delay(450) }
  await state(page, 'temporary', 'Accepted')
  await state(page, 'held', 'Accepted')
  await expect(page.getByRole('heading', { name: 'Execution 1 · Completed with failures' })).toBeVisible()
  await shot(page, 'dark-execution-complete.png')
  await navigate(page, 'Activity')
  await expect(page.getByText('Operator confirmed acceptance', { exact: true })).toBeVisible()
  await shot(page, 'dark-operational-activity.png')
  await page.getByRole('button', { name: 'Emergency stop', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Dispatch suspended', exact: true })).toBeVisible()
  await assert.rejects(() => invoke(page, 'plugin:fs|read_text_file', { path: 'synthetic-denied.txt' }))
  assert.deepEqual(report.externalRequests, [])
  assert.deepEqual(report.pageErrors, [])
  assert.equal(server.observed.forbidden, 0)
  assert.equal(server.observed.plaintextAuth, 0)
  const captured = server.captures
  assert.equal(captured.length, 6)
  for (const name of ['accepted-one', 'accepted-two', 'uncertain', 'held']) {
    assert.equal(captured.filter((row) => row.recipient === expectedAddress(name)).length, 1)
  }
  assert.equal(captured.filter((row) => row.recipient === expectedAddress('temporary')).length, 2)
  assert(captured.every((row) => row.recipient.endsWith('@phase4.example.test')))
  const inspected = await Promise.all(captured.map(async ({ content, outcome, recipient }) => {
    const mail = await simpleParser(Buffer.from(content, 'ascii'), {
      skipHtmlToText: true, skipTextToHtml: true, skipImageLinks: true, skipTextLinks: true,
    })
    const addresses = (header) => (Array.isArray(header) ? header : [header]).flatMap((item) => item?.value ?? []).map((item) => item.address)
    return {
      outcome, recipient, subject: mail.subject, date: mail.date, messageId: mail.messageId,
      to: addresses(mail.to), from: addresses(mail.from)[0], replyTo: addresses(mail.replyTo)[0],
      plain: mail.text, html: mail.html, ccOrBcc: Boolean(mail.cc || mail.bcc),
      attachments: mail.attachments.map((item) => ({
        name: item.filename, mediaType: item.contentType,
        sha256: createHash('sha256').update(item.content).digest('hex'),
      })),
    }
  }))
  for (const message of inspected) {
    const preview = expected.get(message.recipient)
    assert(preview)
    assert.deepEqual(message.to, [message.recipient])
    assert.equal(message.from, credentials.user)
    assert.equal(message.replyTo, 'replies@phase4.example.test')
    assert.equal(message.subject, preview.subject)
    assert.equal(message.plain.replaceAll('\r\n', '\n').trimEnd(), preview.plain.trimEnd())
    assert.equal(message.html.replaceAll('\r\n', '\n').trimEnd(), preview.html.trimEnd())
    assert.deepEqual(message.attachments, [{ name: displayPdf, mediaType: 'application/pdf', sha256: pdfHash }])
    assert.equal(message.ccOrBcc, false)
    assert(message.date)
  }
  const tempIds = inspected.filter((entry) => entry.recipient === expectedAddress('temporary')).map((entry) => entry.messageId)
  assert.equal(tempIds[0], tempIds[1])
  const wireEvidence = inspected.map(({ outcome, messageId, attachments, plain, html }) => ({
    outcome, messageId, attachmentSha256: attachments[0].sha256, plainBytes: Buffer.byteLength(plain), htmlBytes: Buffer.byteLength(html),
  }))
  await writeFile(path.join(out, 'controlled-mime-verification.json'), JSON.stringify({
    captures: wireEvidence, exactFrozenPreviewComparison: true, separateEnvelopeRecipient: true,
    ccOrBccHeaders: 0, externalSubmissions: 0, protocolCounters: server.observed,
  }, null, 2) + '\n')
  report.checks.push('Restart preserved emergency suspension and prevented replay of accepted and uncertain jobs. Manual reconciliation used fixture acceptance evidence.')
  report.checks.push('Decoded MIME matched every frozen recipient preview and PDF SHA-256. Proven retry reused the message ID. Unauthorized file IPC was rejected.')
} catch (error) {
  failure = error
  report.error = String(error)
} finally {
  capture = undefined
  recording = false
  if (app) {
    if (account) {
      try {
        const { accounts } = await invoke(app.page, 'accounts_list')
        const sender = accounts.find((item) => item.id === account && item.senderEmail === credentials.user)
        if (sender) {
          const remaining = await invoke(app.page, 'account_remove', { id: account, revision: sender.revision, confirmed: true })
          assert.equal(remaining, 0)
          report.fixture.credentialCleanup = 'passed'
        }
      } catch { report.fixture.credentialCleanup = 'unverified' }
    }
    await app.close().catch(() => {})
  }
  await server.close()
  await recorder
  if (!failure) {
    const db = new DatabaseSync(path.join(root, 'workspace.sqlite3'), { readOnly: true })
    report.persisted = { jobs: db.prepare('SELECT state,count(*) AS count FROM delivery_jobs GROUP BY state ORDER BY state').all(),
      suspended: Boolean(db.prepare('SELECT suspended FROM dispatch_control').get().suspended),
      reservations: db.prepare('SELECT count(*) AS count FROM delivery_reservations').get().count,
      accounts: db.prepare('SELECT count(*) AS count FROM email_accounts').get().count }
    const diagnostics = JSON.stringify(db.prepare('SELECT * FROM operational_events').all())
    assert(!diagnostics.includes(credentials.password) && !diagnostics.includes('@phase4.example.test') && !diagnostics.includes('नमस्ते'))
    assert.equal(report.persisted.accounts, 0)
    db.close()
  }
  if (frames.length && process.env.PIGEON_FFMPEG) {
    const sequence = path.join(out, 'frames.jpg')
    try {
      await writeFile(sequence, Buffer.concat(frames))
      const video = 'pigeon-phase-4-native.webm'
      await exec(process.env.PIGEON_FFMPEG, ['-y', '-f', 'image2pipe', '-framerate', '5', '-i', sequence,
        '-vf', 'scale=1280:800', '-an', '-c:v', 'libvpx-vp9', '-pix_fmt', 'yuv420p', path.join(out, video)])
      report.recording = { file: video, frames: frames.length }
    } catch (error) { report.recording = { error: String(error) } }
    finally { await unlink(sequence).catch(() => {}) }
  }
  await writeFile(path.join(out, 'report.json'), JSON.stringify(report, null, 2) + '\n')
}
if (failure) throw failure

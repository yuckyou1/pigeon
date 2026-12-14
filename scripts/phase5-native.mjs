import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'
import { createReadStream } from 'node:fs'
import { cp, mkdir, readFile, readdir, rename, unlink, writeFile } from 'node:fs/promises'
import os from 'node:os'
import path from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { setTimeout as delay } from 'node:timers/promises'
import { expect } from '@playwright/test'
import { simpleParser } from 'mailparser'
import { controlledCertificate } from './controlled-mail.mjs'
import { controlledDelivery } from './controlled-delivery.mjs'
import { controlledInbox } from './controlled-inbox.mjs'
import { fixture } from './synthetic-contacts.mjs'
import { exec, invoke, native, navigate } from './studio-native-support.mjs'

const exe = path.resolve(process.argv[2] ?? 'src-tauri/target/release/pigeon.exe')
const out = path.resolve(process.argv[3] ?? 'test-results/phase-5-native')
const acceptanceRun = process.argv.includes('--phase7')
const hardenedMailRun = process.argv.includes('--phase71-mail')
const professionalRun = process.argv.includes('--professional')
const operationsRun = acceptanceRun || process.argv.includes('--phase6')
const root = path.join(os.tmpdir(), 'pigeon-delivery-' + randomUUID())
const profiles = new Set()
const names = ['human', 'out-of-office', 'bounce', 'opt-out', 'ambiguous', 'eligible-one', 'eligible-two']
const address = (name) => name + '@phase5.example.test'
const credentials = { user: 'outreach@phase5.example.test', password: 'synthetic-' + randomUUID() }
const mailboxLogin = { user: 'inbound@phase5.example.test', password: 'synthetic-' + randomUUID() }
const fileHash = async (file) => createHash('sha256').update(await readFile(file)).digest('hex')
const report = { executable: exe, sha256: await fileHash(exe), checks: [], screenshots: [], pageErrors: [], externalRequests: [],
  fixture: { transport: 'Verified TLS on loopback only', clock: 'Simulated', recipients: 'Reserved .test addresses' } }
if (professionalRun) report.performance = { timingsMs: {}, memory: {} }
await mkdir(out, { recursive: true })
await mkdir(root)
const tls = await controlledCertificate(path.join(root, 'tls'))
await cp(tls.ca, path.join(root, 'smtp-fixture-ca.pem'))
const mailbox = { mailboxes: { INBOX: { validity: 27, messages: [] } }, duplicateSearch: true, offline: false }
const smtp = await controlledDelivery(path.join(root, 'tls'), credentials, tls)
const imap = await controlledInbox(path.join(root, 'tls'), async () => mailbox, mailboxLogin, tls)

const book = await fixture(root, 0, [['Email Address', 'School Name', 'First Name', 'Phone', 'Location'],
  ...names.map((slug, index) => [address(slug), 'Fixture School ' + (index + 1),
    ['आशा', 'रवि', 'किरण', 'समीर', 'तारा', 'नीरा', 'माया'][index], '', 'काठमाडौँ'])])
await cp(book.excel, path.join(root, 'fixture-contacts.xlsx'))
const pdf = path.join(root, 'fixture-proposal.pdf')
const pdfObjects = [
  '<< /Type /Catalog /Pages 2 0 R >>',
  '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
  '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>',
  '<< /Length 0 >>\nstream\nendstream',
]
let pdfContent = '%PDF-1.4\n'
const offsets = pdfObjects.map((object, index) => {
  const value = pdfContent.length
  pdfContent += (index + 1) + ' 0 obj\n' + object + '\nendobj\n'
  return value
})
const xref = pdfContent.length
pdfContent += 'xref\n0 5\n0000000000 65535 f \n'
  + offsets.map((offset) => String(offset).padStart(10, '0') + ' 00000 n \n').join('')
  + 'trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n' + xref + '\n%%EOF\n'
await writeFile(pdf, pdfContent)
const pdfSha256 = await fileHash(pdf)
const inlineAsset = path.join(root, 'fixture-inline.png')
if (professionalRun) await cp(path.resolve('src-tauri/icons/128x128.png'), inlineAsset)
const inlineSha256 = professionalRun ? await fileHash(inlineAsset) : null

let clock = Date.parse('2026-12-07T12:00:00Z')
async function advance(seconds = 0) {
  clock += seconds * 1000
  const staged = path.join(root, 'clock.stage')
  await writeFile(staged, String(clock))
  const next = path.join(root, 'fixture-clock-ms.txt')
  for (const wait of [0, 15, 30, 60, 120, 240, 480]) {
    if (wait) await delay(wait)
    try {
      await rename(staged, next)
      return
    } catch (error) {
      if (!['EPERM', 'EACCES', 'EBUSY'].includes(error.code) || wait === 480) throw error
    }
  }
}
await advance()

let app, capture, accountId, failure, recording = true
const frames = []
const recorder = (async () => {
  while (recording) {
    if (capture && process.env.PIGEON_FFMPEG && frames.length < (acceptanceRun ? 3500 : 2000)) {
      const frame = await capture.screenshot({ type: 'jpeg', quality: 72, timeout: 2000 }).catch(() => undefined)
      if (frame) frames.push(frame)
    }
    await delay(180)
  }
})()

async function reopen(profile = root) {
  capture = undefined
  if (app) await app.close()
  const started = performance.now()
  app = await native(exe, out, profile, undefined, true)
  if (professionalRun) (report.performance.timingsMs.workspaceReady ??= []).push(performance.now() - started)
  profiles.add(profile)
  const page = app.page
  page.on('pageerror', (error) => report.pageErrors.push(String(error)))
  page.on('request', (request) => {
    const host = new URL(request.url()).hostname
    if (!['', 'tauri.localhost', 'ipc.localhost', 'localhost'].includes(host)) report.externalRequests.push(host)
  })
  await page.setViewportSize({ width: 1430, height: 870 })
  capture = page
  return page
}

async function sampleMemory(label) {
  if (!professionalRun) return
  const command = [
    `$root = Get-Process -Id ${app.pid}`,
    "$views = @(Get-CimInstance Win32_Process -Filter \"Name = 'msedgewebview2.exe'\")",
    '$parents = [System.Collections.Generic.HashSet[int]]::new()',
    '$null = $parents.Add($root.Id)',
    'do { $last = $parents.Count; foreach ($view in $views) { if ($parents.Contains($view.ParentProcessId)) { $null = $parents.Add($view.ProcessId) } } } while ($parents.Count -ne $last)',
    '$null = $parents.Remove($root.Id)',
    '$web = @(Get-Process -Id @($parents) -ErrorAction SilentlyContinue)',
    '$workingSet = ($web | Measure-Object WorkingSet64 -Sum).Sum',
    '$private = ($web | Measure-Object PrivateMemorySize64 -Sum).Sum',
    '@{appWorkingSetBytes=$root.WorkingSet64; webViewWorkingSetBytes=$workingSet; webViewPrivateBytes=$private; webViewProcesses=$web.Count} | ConvertTo-Json -Compress',
  ].join('; ')
  try {
    report.performance.memory[label] = JSON.parse((await exec('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', command])).stdout)
  } catch (error) {
    report.performance.memory[label] = { error: String(error) }
  }
}

async function verifySecretExclusion() {
  const canaries = [credentials.password, mailboxLogin.password].flatMap((secret) => [
    Buffer.from(secret), Buffer.from(secret, 'utf16le'), Buffer.from(Buffer.from(secret).toString('base64')),
  ])
  const overlap = Math.max(...canaries.map((canary) => canary.length)) - 1
  const result = { filesScanned: 0, matchingFiles: 0, unreadableFiles: 0, encodings: ['UTF-8', 'UTF-16LE', 'Base64'] }
  async function scan(directory) {
    for (const file of await readdir(directory, { withFileTypes: true })) {
      const entry = path.join(directory, file.name)
      if (file.isDirectory()) { await scan(entry); continue }
      if (!file.isFile()) continue
      try {
        let tail = Buffer.alloc(0)
        for await (const bytes of createReadStream(entry)) {
          const block = Buffer.concat([tail, bytes])
          if (canaries.some((canary) => block.includes(canary))) { result.matchingFiles++; break }
          tail = block.subarray(Math.max(0, block.length - overlap))
        }
        result.filesScanned++
      } catch { result.unreadableFiles++ }
    }
  }
  for (const directory of [out, ...profiles]) await scan(directory)
  await writeFile(path.join(out, 'credential-canary.json'), JSON.stringify(result, null, 2) + '\n')
  assert.equal(result.matchingFiles, 0, 'Synthetic credential bytes were written to a scanned artifact')
}

async function shot(page, label) {
  await page.screenshot({ path: path.join(out, label), scale: 'css' })
  report.screenshots.push(label)
}

async function theme(page, value) {
  await navigate(page, 'Settings')
  await page.getByRole('radio', { name: value, exact: true }).click()
  await expect(page.getByRole('radio', { name: value, exact: true })).toBeChecked()
}

async function professionalIdentity(page) {
  await navigate(page, 'Settings')
  await page.getByRole('link', { name: 'Company branding', exact: true }).click()
  await page.getByRole('button', { name: 'New profile', exact: true }).click()
  await page.getByLabel('Profile name', { exact: true }).fill('Demo learning profile')
  await page.getByLabel('Company name', { exact: true }).fill('Demo Learning Studio')
  await page.getByLabel('Website', { exact: true }).fill('https://learning.example.test')
  await page.getByLabel('Tagline', { exact: true }).fill('Classroom resources and planning')
  await page.getByRole('button', { name: 'Choose company logo', exact: true }).click()
  await expect(page.getByRole('complementary', { name: 'Brand profile preview' }).getByRole('img', { name: 'Company logo' })).toBeVisible()
  await shot(page, 'light-brand-profile.png')
  await page.getByRole('button', { name: 'Save profile', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Demo learning profile', exact: true })).toBeVisible()

  await page.getByRole('link', { name: 'Signature Studio', exact: true }).click()
  await page.getByRole('button', { name: 'New signature', exact: true }).click()
  await page.getByLabel('Signature name', { exact: true }).fill('Demo sender signature')
  await page.getByLabel('Signature preset').selectOption('corporate')
  const previewStarted = performance.now()
  await page.getByLabel('Brand profile').selectOption({ label: 'Demo learning profile' })
  await expect(page.frameLocator('iframe[title="Signature preview HTML"]').getByText('Demo Learning Studio', { exact: true })).toBeVisible()
  report.performance.timingsMs.signaturePreview = performance.now() - previewStarted
  await page.getByLabel('Default for this sender', { exact: true }).check()
  await shot(page, 'light-signature-studio.png')
  await page.getByRole('button', { name: 'Save signature', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Demo sender signature', exact: true })).toBeVisible()
  report.checks.push('Created a reusable company profile with a local logo and a sender-default Corporate Identity signature in the native Settings UI.')
}

async function publicScreens(page) {
  const routes = ['Overview', 'Contacts', 'Campaigns', 'Sequences', 'Inbox', 'Templates', 'Leads', 'Email Accounts', 'Activity', 'Settings']
  for (const value of ['Light', 'Dark']) {
    await theme(page, value)
    for (const route of routes) {
      await navigate(page, route)
      await shot(page, 'public-' + value.toLowerCase() + '-' + route.toLowerCase().replaceAll(' ', '-') + '.png')
    }
    await page.getByRole('link', { name: 'Signature Studio', exact: true }).click()
    await page.getByRole('button', { name: 'Demo sender signature', exact: true }).click()
    await expect(page.frameLocator('iframe[title="Signature preview HTML"]').getByText('Demo Learning Studio', { exact: true })).toBeVisible()
    await shot(page, 'public-' + value.toLowerCase() + '-signature-studio.png')
    await page.getByRole('link', { name: 'Company branding', exact: true }).click()
    await page.getByRole('button', { name: 'Demo learning profile', exact: true }).click()
    await expect(page.getByRole('complementary', { name: 'Brand profile preview' }).getByRole('img', { name: 'Company logo' })).toBeVisible()
    await shot(page, 'public-' + value.toLowerCase() + '-branding.png')
  }
}

async function professionalLead(page, campaign, human) {
  assert(human?.id && human.conversationId)
  const title = 'Demo learning partnership'
  await page.evaluate(({ account, message }) => {
    window.location.hash = '/inbox?' + new URLSearchParams({ account, message })
  }, { account: accountId, message: human.id })
  await expect(page.getByRole('heading', { name: 'Re: Proposal response', exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Create lead', exact: true }).click()
  const dialog = page.getByRole('dialog')
  await dialog.getByLabel('Opportunity name').fill(title)
  await dialog.getByRole('button', { name: 'Create lead', exact: true }).click()
  await expect(page.getByRole('heading', { level: 2, name: title })).toBeVisible()
  const id = Number(new URLSearchParams(new URL(page.url()).hash.split('?')[1]).get('id'))
  const detail = () => invoke(page, 'ops_lead_detail', { id })
  assert.equal((await detail()).campaigns[0].id, campaign.id)
  assert.equal((await detail()).conversations[0].id, human.conversationId)
  await page.getByLabel('Stage for ' + title).selectOption({ label: 'Interested' })
  await expect.poll(async () => (await detail()).lead.stage).toBe('Interested')
  page = await reopen()
  await navigate(page, 'Leads')
  await expect(page.getByRole('link', { name: title, exact: true })).toBeVisible()
  await expect.poll(async () => (await detail()).lead.stage).toBe('Interested')
  assert.equal((await invoke(page, 'delivery_status')).suspended, true)
  report.checks.push('Created a lead from the correlated Inbox conversation, verified its campaign, and retained the updated lead stage and suspended dispatch after restart.')
}

async function resume(page) {
  await page.getByRole('button', { name: 'Dispatch suspended', exact: true }).click()
  await page.getByRole('button', { name: 'Resume dispatch', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Emergency stop', exact: true })).toBeVisible()
}

async function stop(page) {
  await page.getByRole('button', { name: 'Emergency stop', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Dispatch suspended', exact: true })).toBeVisible()
}

async function captured(count) {
  await expect.poll(() => smtp.captures.length, { timeout: 10_000 }).toBe(count)
  return Promise.all(smtp.captures.map(async ({ recipient, content }) => ({
    recipient, parsed: await simpleParser(Buffer.from(content, 'ascii'), { skipTextToHtml: true, skipHtmlToText: true, skipImageLinks: true }),
  })))
}

async function syncUi(page) {
  await navigate(page, 'Inbox')
  await page.getByRole('button', { name: 'Refresh inbox', exact: true }).click()
  await expect.poll(async () => (await invoke(page, 'inbox_status', { accountId })).state).toBe('healthy')
}

function syntheticMessage(uid, sender, subject, headers, body) {
  return { uid, date: '07-Dec-2026 12:15:00 +0000',
    raw: 'From: ' + sender + '\r\nTo: ' + mailboxLogin.user + '\r\nSubject: ' + subject
      + '\r\nMessage-ID: <injected-' + uid + '@phase5.example.test>\r\n' + headers + '\r\n' + body }
}
function deliveryNotice(parent) {
  const status = 'Reporting-MTA: dns; phase5.example.test\r\n\r\nFinal-Recipient: rfc822; ' + address('bounce')
    + '\r\nAction: failed\r\nStatus: 5.1.1\r\n'
  const headers = 'Message-ID: ' + parent + '\r\n\r\n'
  const body = '--dsn\r\nContent-Type: text/plain\r\n\r\nBounced\r\n--dsn\r\nContent-Type: message/delivery-status\r\n\r\n'
    + status + '--dsn\r\nContent-Type: text/rfc822-headers\r\n\r\n' + headers + '--dsn--\r\n'
  const message = syntheticMessage(3, 'mailer-daemon@phase5.example.test', 'Delivery failure',
    'Content-Type: multipart/report; report-type=delivery-status; boundary=dsn\r\n', body)
  message.structure = '(("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "8BIT" 7 1)'
    + '("MESSAGE" "DELIVERY-STATUS" NIL NIL NIL "7BIT" ' + status.length + ')'
    + '("TEXT" "RFC822-HEADERS" NIL NIL NIL "7BIT" ' + headers.length + ' 2)'
    + ' "REPORT" ("BOUNDARY" "dsn" "REPORT-TYPE" "delivery-status") NIL)'
  message.sections = { '1': 'Bounced', '2': status, '3': headers }
  return message
}

try {
  let page = await reopen()
  assert.deepEqual(await invoke(page, 'delivery_status').then((v) => [v.suspended, v.controlled]), [true, true])
  if (professionalRun) {
    await delay(22000)
    await sampleMemory('idle')
  }
  await theme(page, 'Light')
  await navigate(page, 'Contacts')
  await page.getByRole('button', { name: 'Import contacts', exact: true }).click()
  const importer = page.getByRole('dialog', { name: 'Import contacts' })
  await importer.getByRole('button', { name: 'Choose file' }).click()
  for (const label of ['Read columns', 'Preview rows', 'Import options', 'Review import', 'Confirm import', 'Done']) {
    await importer.getByRole('button', { name: label, exact: true }).click()
  }
  const { rows: contacts, total } = await invoke(page, 'contacts_list', { input: { search: '', offset: 0, limit: 50, sort: 'name' } })
  assert.equal(total, names.length)
  if (acceptanceRun) {
    const suppressed = address('manually-suppressed')
    await page.getByRole('button', { name: 'Do not contact', exact: true }).click()
    const registry = page.getByRole('dialog', { name: 'Do not contact' })
    await registry.getByLabel('Email address').fill(suppressed)
    await registry.getByLabel('Reason').fill('Synthetic operator opt-out')
    await registry.getByRole('button', { name: 'Add suppression', exact: true }).click()
    await expect(registry.getByText(suppressed, { exact: true })).toBeVisible()
    await registry.getByRole('button', { name: 'Done', exact: true }).click()
    report.checks.push('Imported XLSX and added a synthetic address through the Do not contact registry.')
  }
  if (acceptanceRun && !process.argv.includes('--skip-native-csv')) {
    const suppressed = address('manually-suppressed')
    await unlink(path.join(root, 'fixture-contacts.xlsx'))
    const csv = path.join(out, 'synthetic-deduplication.csv')
    await writeFile(csv, 'Email Address,School Name,First Name\r\n' + address('human') + ',Fixture School 1,आशा\r\n'
      + address('human').toUpperCase() + ',Fixture School 1,आशा\r\n' + suppressed + ',Suppressed School,Fixture\r\n')
    await page.getByRole('button', { name: 'Import contacts', exact: true }).click()
    await writeFile(path.join(out, 'dialog-instructions.json'), JSON.stringify({ stage: 'native-open', file: csv }) + '\n')
    console.log('PHASE7 native-open ' + csv)
    await importer.getByRole('button', { name: 'Choose file' }).click()
    await expect(importer.getByRole('button', { name: 'Read columns', exact: true })).toBeEnabled({ timeout: 240_000 })
    for (const label of ['Read columns', 'Preview rows', 'Import options', 'Review import', 'Confirm import', 'Done']) {
      await importer.getByRole('button', { name: label, exact: true }).click()
    }
    const rows = await invoke(page, 'contacts_list', { input: { search: '', offset: 0, limit: 50, sort: 'name' } })
    assert.equal(rows.total, total)
    assert.equal(rows.rows.filter((contact) => contact.email === address('human')).length, 1)
    assert(!rows.rows.some((contact) => contact.email === suppressed))
    report.checks.push('Imported XLSX and native-picker CSV, confirmed case-insensitive deduplication and prevented reimport of a manually suppressed address.')
  }
  await shot(page, 'light-synthetic-school-contacts.png')
  accountId = await invoke(page, 'account_save', { input: {
    displayName: 'Loopback school outreach', senderEmail: credentials.user, senderName: 'परीक्षण Partnerships',
    replyTo: mailboxLogin.user, preset: 'custom', smtp: { host: 'localhost', port: smtp.smtp, username: credentials.user, security: 'tls' },
    imap: { host: 'localhost', port: imap.port, username: mailboxLogin.user, security: 'tls' },
    smtpPassword: credentials.password, imapPassword: mailboxLogin.password,
  } })
  await invoke(page, 'campaign_account_rate', { accountId, input: { daily: 20, hourly: 10, intervalSeconds: 15 } })
  await navigate(page, 'Email Accounts')
  await expect(page.getByText('Loopback school outreach', { exact: true })).toBeVisible()
  await shot(page, 'light-controlled-mail-account.png')
  if (professionalRun) await professionalIdentity(page)
  await navigate(page, 'Templates')
  await page.getByRole('button', { name: 'New template' }).click()
  if (professionalRun) {
    await expect(page.getByRole('textbox', { name: 'Rich-text body' })).toBeVisible()
    await sampleMemory('blankComposer')
  }
  await page.getByLabel('Template name').fill('Synthetic proposal for schools')
  await page.getByRole('textbox', { name: 'Subject', exact: true }).fill('प्रस्ताव for {{organization}}')
  await page.getByRole('textbox', { name: 'Rich-text body' }).fill('नमस्ते {{first_name}}, please see the proposal. Reply unsubscribe to opt out.')
  if (professionalRun) {
    await page.getByLabel('Composition style').selectOption('branded')
    await page.getByLabel('Brand profile').selectOption({ label: 'Demo learning profile' })
    await page.getByRole('button', { name: 'Insert layout', exact: true }).click()
  }
  await page.getByRole('button', { name: 'Add attachments' }).click()
  await expect(page.getByText('fixture-proposal.pdf', { exact: true })).toBeVisible()
  const previewStarted = performance.now()
  await page.locator('.studio-contact-picker select').selectOption(String(contacts.find((row) => row.email === address('human')).id))
  await expect(page.getByText('प्रस्ताव for Fixture School 1', { exact: true })).toBeVisible()
  await shot(page, 'light-personalized-proposal.png')
  if (professionalRun) {
    const previewFrame = page.locator('iframe[title="Message preview HTML"]')
    await expect(previewFrame).toHaveAttribute('sandbox', '')
    const frame = previewFrame.contentFrame()
    const brandedHeading = frame.getByRole('heading', { name: 'Demo Learning Studio', exact: true })
    await expect(brandedHeading.locator('span')).toHaveCSS('color', 'rgb(51, 77, 158)')
    assert.equal(await frame.locator('body').evaluate(() => window.origin), 'null')
    report.checks.push('Verified the native preview applies the brand color in a scriptless iframe with an opaque origin.')
    report.performance.timingsMs.personalizedPreview = performance.now() - previewStarted
    await sampleMemory('composer')
    await page.getByRole('button', { name: 'Mobile', exact: true }).click()
    await shot(page, 'light-mobile-preview.png')
    await page.getByRole('button', { name: 'Desktop', exact: true }).click()
  }
  await page.getByRole('button', { name: 'Create version', exact: true }).click()
  await expect(page.getByText('Version 1 saved.', { exact: true })).toBeVisible()
  const [template] = await invoke(page, 'templates_list', { search: 'Synthetic proposal for schools', archived: false, offset: 0 })
  const version = await invoke(page, 'template_version', { id: template.latestVersionId })
  const followupDraft = await invoke(page, 'template_save', { input: {
    name: 'Synthetic follow-up wording', category: '', tags: [], signatureId: null,
    ...(professionalRun ? { noSignature: true } : {}),
    attachments: version.attachments.filter((entry) => entry.digest !== inlineSha256),
    source: { subject: 'Follow-up for {{organization}}', fallbacks: {}, body: { plain: null, rich: {
      type: 'doc', content: [{ type: 'paragraph', content: [{ type: 'text', text: 'नमस्ते {{first_name}}, following up on our proposal.' }] }],
    } } },
  } })
  const followupSaved = await invoke(page, 'template_create_version', { id: followupDraft.id, expected: followupDraft.revision })
  const followupVersion = followupSaved.versions[0].id
  const campaign = await invoke(page, 'campaign_save', { input: {
    name: 'Controlled outreach lifecycle', step: 5, templateVersionId: version.id,
    attachments: version.attachments.map((entry) => entry.digest === pdfSha256 ? { ...entry, displayName: 'प्रस्ताव.pdf' } : entry),
    content: { accountId, source: version.source, schedule: { rate: { daily: 20, hourly: 10, intervalSeconds: 15 },
      days: [1, 2, 3, 4, 5], opens: '09:00', closes: '17:00', timezone: 'UTC', startLocal: '' } },
    audience: { organization: 'Fixture School' },
  } })
  await navigate(page, 'Campaigns')
  if (professionalRun) await sampleMemory('afterComposer')
  await page.getByRole('button', { name: 'Controlled outreach lifecycle', exact: true }).click()
  const validationStarted = performance.now()
  await page.getByRole('button', { name: 'Run validation', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Ready for preparation', exact: true })).toBeVisible()
  if (professionalRun) report.performance.timingsMs.campaignValidation = performance.now() - validationStarted
  await page.getByRole('button', { name: 'Review preparation', exact: true }).click()
  await page.getByLabel('Confirm this audience and message revision').check()
  await page.getByRole('button', { name: 'Prepare campaign', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Prepared revision 1', exact: true })).toBeVisible()
  await unlink(pdf)
  await navigate(page, 'Sequences')
  await page.getByRole('button', { name: 'New sequence', exact: true }).click()
  await page.getByLabel('Sequence name').fill('Controlled three-step sequence')
  for (let ordinal = 0; ordinal < 2; ordinal++) {
    await page.getByRole('button', { name: 'Add follow-up' }).click()
    await page.getByLabel('Published email template').nth(ordinal).selectOption(String(followupVersion))
    await page.getByLabel('Delay after acceptance').nth(ordinal).fill(String(ordinal + 1))
  }
  await page.getByLabel('Include template attachments').first().check()
  await page.locator('.lifecycle-delay select').nth(1).selectOption('calendar')
  await page.getByLabel('Prepared campaign').selectOption(String(campaign.id))
  await page.getByRole('button', { name: 'Validate and preview steps' }).click()
  await page.getByRole('button', { name: 'Follow-up 1', exact: true }).click()
  await expect(page.getByText('Re: प्रस्ताव for Fixture School 1', { exact: true })).toBeVisible()
  await shot(page, 'light-three-step-journey.png')
  await page.getByRole('button', { name: 'Publish version', exact: true }).click()
  await expect(page.getByText(/Published version 1/)).toBeVisible()
  const [sequence] = await invoke(page, 'sequences_list', { archived: false, before: null })
  await navigate(page, 'Campaigns')
  await page.getByRole('button', { name: 'Controlled outreach lifecycle', exact: true }).click()
  await page.getByRole('button', { name: 'Delivery', exact: true }).click()
  await page.getByRole('button', { name: 'Review launch', exact: true }).click()
  await page.getByRole('region', { name: 'Launch confirmation' }).locator('select').selectOption(String(sequence.latestVersion))
  await page.getByLabel(/Enable automated follow-ups for Controlled three-step sequence/).check()
  await page.getByLabel(/I have permission to contact this audience/).check()
  await shot(page, 'light-explicit-follow-up-launch.png')
  await page.getByRole('button', { name: 'Launch execution', exact: true }).click()
  await expect(page.getByRole('region', { name: 'Execution monitor' })).toBeVisible()
  assert.equal(smtp.captures.length, 0)
  await resume(page)
  for (let i = 0; i < names.length; i++) {
    if (i) await advance(20)
    await expect.poll(() => smtp.captures.length).toBe(i + 1)
    await expect.poll(async () => (await invoke(page, 'campaign_lifecycle_metrics', { campaignId: campaign.id })).initialAccepted).toBe(i + 1)
  }
  const original = await captured(names.length)
  const parent = (name) => original.find((row) => row.recipient === address(name)).parsed.messageId
  const direct = (name) => 'In-Reply-To: ' + parent(name) + '\r\n'
  mailbox.mailboxes.INBOX.messages.push(
    syntheticMessage(1, 'alternate@phase5.example.test', 'Re: Proposal response',
      direct('human') + 'Content-Type: text/html\r\n', '<p>Received, thank you.</p><script>window.__TAURI_INTERNALS__.invoke("delivery_set_suspended")</script><img src="https://outside.example.test/pixel">'),
    syntheticMessage(2, address('out-of-office'), 'Out of office', direct('out-of-office') + 'Auto-Submitted: auto-replied\r\n', 'Away for the week.'),
    deliveryNotice(parent('bounce')),
    syntheticMessage(4, address('opt-out'), 'Re: Proposal', direct('opt-out'), 'unsubscribe'),
    syntheticMessage(5, 'unrelated@phase5.example.test', 'Unrelated bulletin', '', 'Synthetic bulletin'),
    syntheticMessage(6, address('ambiguous'), 'Re: Proposal without thread evidence', '', 'Please review.'),
  )
  await syncUi(page)
  const list = await invoke(page, 'inbox_messages', { input: { accountId, search: '', before: null, campaignId: null, classification: null } })
  assert.deepEqual(list.map((row) => row.classification).sort(), ['ambiguous', 'human_reply', 'opt_out', 'out_of_office', 'permanent_bounce', 'unrelated'])
  const enrollmentRows = async () => invoke(page, 'sequence_enrollments', { input: { sequenceId: sequence.id, initialJobId: null, search: '', after: null } })
  const state = (rows, name) => rows.find((row) => row.email === address(name)).state
  const enrollment = await enrollmentRows()
  assert.deepEqual(names.map((name) => state(enrollment, name)), ['replied', 'review_required', 'bounced', 'opted_out', 'review_required', 'waiting', 'waiting'])
  await page.getByRole('button', { name: /alternate@phase5.example.test/ }).click()
  await expect(page.getByText('Direct header alternate sender', { exact: true })).toBeVisible()
  const iframe = page.getByTitle('Incoming message HTML')
  await expect(iframe).toHaveAttribute('sandbox', '')
  assert(!/window\.__TAURI|outside\.example/.test((await iframe.getAttribute('srcdoc')) ?? ''))
  await expect(iframe.contentFrame().getByText('Received, thank you.', { exact: true })).toBeVisible()
  await shot(page, 'light-inbox-thread-and-recipient.png')
  report.checks.push('Created and launched a three-step sequence. Controlled IMAP classified a human reply from an alternate address, out-of-office, a permanent bounce, an opt-out, unrelated mail and ambiguous correlation.')
  await theme(page, 'Dark')
  await navigate(page, 'Sequences')
  await page.getByRole('button', { name: 'Controlled three-step sequence', exact: true }).click()
  await page.getByRole('button', { name: 'Enrollments', exact: true }).click()
  await expect(page.getByRole('button', { name: address('out-of-office'), exact: true })).toBeVisible()
  await shot(page, 'dark-sequence-enrollments.png')
  mailbox.offline = true
  await advance(86_400 + 30)
  await expect.poll(async () => (await invoke(page, 'inbox_status', { accountId })).state).toBe('failed')
  await delay(800)
  assert.equal(smtp.captures.length, names.length)
  await navigate(page, 'Inbox')
  await expect(page.getByText(/could not complete this mailbox snapshot/)).toBeVisible()
  await shot(page, 'dark-inbox-failure-hold.png')
  mailbox.offline = false
  await syncUi(page)
  await advance(40)
  await expect.poll(() => smtp.captures.length).toBe(names.length + 1)
  await advance(20)
  await captured(names.length + 2)
  await stop(page)
  await advance(2 * 86_400 + 30)
  page = await reopen()
  assert((await invoke(page, 'delivery_status')).suspended)
  assert.equal(smtp.captures.length, names.length + 2)
  await navigate(page, 'Sequences')
  await shot(page, 'dark-restarted-dispatch-suspended.png')
  await resume(page)
  await expect.poll(() => smtp.captures.length).toBe(names.length + 3)
  await advance(20)
  const inspected = await captured(names.length + 4)
  await stop(page)
  const wire = []
  for (const name of names) {
    const messages = inspected.filter((row) => row.recipient === address(name)).map((row) => row.parsed)
    const allowed = name.startsWith('eligible-')
    assert.equal(messages.length, allowed ? 3 : 1)
    for (const [index, parsed] of messages.entries()) {
      assert.deepEqual(parsed.to.value.map((entry) => entry.address), [address(name)])
      assert.equal(parsed.cc, undefined)
      assert.equal(parsed.bcc, undefined)
      const documents = parsed.attachments.filter(({ contentType }) => contentType === 'application/pdf')
      assert.equal(documents.length, index === 2 ? 0 : 1)
      assert(parsed.text?.includes('नमस्ते') && parsed.html?.includes('नमस्ते'))
      if (index !== 2) assert.equal(createHash('sha256').update(documents[0].content).digest('hex'), pdfSha256)
      if (professionalRun && index === 0) {
        const images = parsed.attachments.filter(({ contentType }) => contentType === 'image/png')
        assert.equal(images.length, 1)
        assert.equal(createHash('sha256').update(images[0].content).digest('hex'), inlineSha256)
        assert(parsed.html.includes('cid:' + images[0].cid))
        assert(parsed.html.includes('https://learning.example.test'))
        assert(parsed.html.includes('Demo Learning Studio'))
        assert(parsed.text.includes('Demo Learning Studio'))
      } else {
        assert.equal(parsed.attachments.length, index === 2 ? 0 : 1)
        if (professionalRun) assert(!parsed.text.includes('Demo Learning Studio'))
      }
      if (index) {
        assert.equal(parsed.inReplyTo, messages[index - 1].messageId)
        const refs = Array.isArray(parsed.references) ? parsed.references : String(parsed.references).split(/\s+/)
        assert.deepEqual(refs, messages.slice(0, index).map((item) => item.messageId))
        assert.equal(parsed.subject, 'Re: ' + messages[0].subject)
        assert(parsed.text?.includes('following up on our proposal'))
      }
      wire.push({ ordinal: index, messageId: parsed.messageId, inReplyTo: parsed.inReplyTo ?? null,
        references: parsed.references ?? [], attachmentCount: parsed.attachments.length })
    }
  }
  report.checks.push('The real delivery queue deferred due steps during an IMAP outage, resumed safely, recovered suspended across restart, and delivered only eligible follow-ups with the expected thread headers.')
  const final = await enrollmentRows()
  assert.equal(state(final, 'eligible-one'), 'completed')
  assert.equal(state(final, 'eligible-two'), 'completed')
  const metrics = await invoke(page, 'campaign_lifecycle_metrics', { campaignId: campaign.id })
  assert.deepEqual([metrics.initialAccepted, metrics.followUpsAccepted, metrics.uniqueContacted, metrics.humanReplies, metrics.bounces, metrics.optOuts],
    [7, 4, 7, 1, 1, 1])
  await navigate(page, 'Campaigns')
  await page.getByRole('button', { name: 'Controlled outreach lifecycle', exact: true }).click()
  await page.getByRole('button', { name: 'Delivery', exact: true }).click()
  await expect(page.getByRole('region', { name: 'Campaign outreach outcomes' })).toBeVisible()
  await shot(page, 'dark-outreach-outcomes.png')
  assert.deepEqual(report.pageErrors, [])
  assert.deepEqual(report.externalRequests, [])
  assert.equal(smtp.observed.forbidden, 0)
  assert.equal(smtp.observed.plaintextAuth, 0)
  assert.equal(imap.observed.unapproved, 0)
  assert.equal(imap.observed.mutations, 0)
  assert(!imap.observed.fetch.some((item) => !item.section))
  await assert.rejects(() => invoke(page, 'plugin:fs|read_text_file', { path: 'synthetic-denied.txt' }))
  await writeFile(path.join(out, 'protocol-verification.json'), JSON.stringify({
    metrics, wire, pdfSha256, inlineSha256, loopbackOnly: true, externalSubmissions: 0, smtp: smtp.observed,
    imap: { ...imap.observed, fetch: imap.observed.fetch.length }, finalStates: final.map((row) => row.state),
  }, null, 2) + '\n')
  report.checks.push('Compared captured MIME in an independent parser and verified inbox content could not execute scripts, request remote resources, or access filesystem IPC.')
  if (operationsRun) {
    const { verifyOperationsNative } = await import('./phase6-native.mjs')
    await verifyOperationsNative({ page, out, root, report, accountId, campaign, version,
      human: list.find((item) => item.classification === 'human_reply'),
      reopen, advance, resume, stop, shot, theme, smtp, pdfSha256, acceptanceRun })
  }
  if (professionalRun) {
    if (!operationsRun) await professionalLead(app.page, campaign, list.find((item) => item.classification === 'human_reply'))
    await publicScreens(app.page)
  }
} catch (error) {
  failure = error
  report.error = String(error)
  if (professionalRun && app) await shot(app.page, 'failure-private.png').catch(() => {})
} finally {
  capture = undefined
  recording = false
  if (app) {
    if (accountId) {
      try {
        const { accounts } = await invoke(app.page, 'accounts_list')
        const sender = accounts.find((item) => item.id === accountId && item.senderEmail === credentials.user)
        if (sender) {
          const remaining = await invoke(app.page, 'account_remove', { id: sender.id, revision: sender.revision, confirmed: true })
          assert.equal(remaining, 0)
          report.fixture.credentialCleanup = 'passed'
        }
      } catch { report.fixture.credentialCleanup = 'unverified' }
    }
    await app.close().catch(() => {})
  }
  await Promise.all([smtp.close(), imap.close(), recorder])
  if (!failure) {
    const db = new DatabaseSync(path.join(root, 'workspace.sqlite3'), { readOnly: true })
    report.persisted = {
      messages: db.prepare('SELECT count(*) AS n FROM inbox_messages').get().n,
      observations: db.prepare('SELECT count(*) AS n FROM inbox_observations').get().n,
      followups: db.prepare('SELECT count(*) AS n FROM sequence_followups').get().n,
      accounts: db.prepare('SELECT count(*) AS n FROM email_accounts').get().n,
      suspended: Boolean(db.prepare('SELECT suspended FROM dispatch_control').get().suspended),
    }
    const diagnostics = JSON.stringify(db.prepare('SELECT * FROM operational_events').all())
    assert(!diagnostics.includes('@phase5.example.test') && !diagnostics.includes('नमस्ते')
      && !diagnostics.includes(credentials.password) && !diagnostics.includes(mailboxLogin.password))
    db.close()
  }
  if (frames.length && process.env.PIGEON_FFMPEG) {
    const images = path.join(out, 'frames.jpg')
    try {
      await writeFile(images, Buffer.concat(frames))
      const video = hardenedMailRun ? 'pigeon-phase-7.1-mail.webm' : acceptanceRun ? 'pigeon-phase-7-native.webm'
        : operationsRun ? 'pigeon-phase-6-native.webm' : 'pigeon-phase-5-native.webm'
      await exec(process.env.PIGEON_FFMPEG, ['-y', '-f', 'image2pipe', '-framerate', '5', '-i', images,
        '-vf', 'scale=1428:870', '-an', '-c:v', 'libvpx-vp9', '-pix_fmt', 'yuv420p', path.join(out, video)])
      report.recording = { file: video, frames: frames.length }
    } catch (error) { report.recording = { error: String(error) } }
    finally { await unlink(images).catch(() => {}) }
  }
  if (acceptanceRun || hardenedMailRun || professionalRun) {
    try { await verifySecretExclusion() } catch (error) { failure ??= error; report.credentialScanError = String(error) }
  }
  await writeFile(path.join(out, 'report.json'), JSON.stringify(report, null, 2) + '\n')
}
if (failure) throw failure

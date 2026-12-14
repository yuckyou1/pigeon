import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'
import { mkdir, readFile, rename, unlink, writeFile } from 'node:fs/promises'
import path from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { setTimeout as delay } from 'node:timers/promises'
import { expect } from '@playwright/test'
import { fixture } from './synthetic-contacts.mjs'
import { exec, invoke, native, navigate } from './studio-native-support.mjs'

const exe = path.resolve(process.argv[2] ?? 'src-tauri/target/release/pigeon.exe')
const out = path.resolve(process.argv[3] ?? 'test-results/phase-3-native')
const resume = process.env.PIGEON_STUDIO_RESUME === '1'
const report = { executable: exe, sha256: createHash('sha256').update(await readFile(exe)).digest('hex'),
  checks: [], screenshots: [], externalRequests: [], pageErrors: [] }
const specimens = path.join(out, 'fixtures')
await mkdir(specimens, { recursive: true })
if (resume) {
  const prior = JSON.parse(await readFile(path.join(out, 'report.json'), 'utf8'))
  assert.equal(prior.sha256, report.sha256)
  assert(prior.checks.includes('Production XLSX picker, mapping, validation and new synthetic records'))
  report.checks.push(...prior.checks)
  report.screenshots.push(...prior.screenshots)
  report.earlierRecordings = prior.earlierRecordings ?? (prior.importRecording ? [prior.importRecording] : [])
  if (prior.recording?.file) {
    const segment = 'pigeon-phase-3-segment-' + (report.earlierRecordings.length + 1) + '.webm'
    await rename(path.join(out, 'pigeon-phase-3-native.webm'), path.join(out, segment))
    report.earlierRecordings.push(segment)
  }
}
const contacts = [
  ['office@phase3-alpha.example.test', 'Juniper Model School', 'Asha', '01-555-0131', 'काठमाडौँ'],
  ['admin@phase3-beta.example.test', 'Maple Learning Centre', 'Ravi', '01-555-0132', 'भक्तपुर'],
  ['office@phase3-gamma.example.test', '', 'Sam', '01-555-0133', 'ललितपुर'],
]
const { excel } = await fixture(specimens, 0, [
  ['Email Address', 'School Name', 'First Name', 'Phone', 'Location'],
  ...contacts, ['invalid-address', 'Reject this row', '', '', ''],
])
const pdf = path.join(specimens, 'synthetic-proposal.pdf')
const pdfObjects = [
  '<< /Type /Catalog /Pages 2 0 R >>',
  '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
  '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>',
  '<< /Length 0 >>\nstream\nendstream',
]
let document = '%PDF-1.4\n'
const offsets = pdfObjects.map((object, index) => {
  const offset = document.length
  document += (index + 1) + ' 0 obj\n' + object + '\nendobj\n'
  return offset
})
const xref = document.length
document += 'xref\n0 5\n0000000000 65535 f \n' + offsets.map((offset) => String(offset).padStart(10, '0') + ' 00000 n \n').join('')
document += 'trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n' + xref + '\n%%EOF\n'
await writeFile(pdf, document)

let app
let recording = true
let capture
let senderId
const frames = []
const vaultFixture = 'synthetic-phase3-' + randomUUID()
const recorder = (async () => {
  while (recording) {
    if (capture && process.env.PIGEON_FFMPEG) {
      const frame = await capture.screenshot({ type: 'jpeg', quality: 76, scale: 'css', timeout: 2400 }).catch(() => undefined)
      if (frame && frames.length < 1400) frames.push(frame)
    }
    await delay(200)
  }
})()

async function reopen() {
  capture = undefined
  if (app) await app.close()
  app = await native(exe, out)
  const page = app.page
  page.on('pageerror', (failure) => report.pageErrors.push(String(failure)))
  page.on('request', (request) => {
    const host = new URL(request.url()).hostname
    if (!['', 'tauri.localhost', 'ipc.localhost', 'localhost'].includes(host)) report.externalRequests.push(host)
  })
  await page.setViewportSize({ width: 1280, height: 800 })
  capture = page
  return page
}

async function screenshot(page, name) {
  await page.screenshot({ path: path.join(out, name), scale: 'css' })
  if (!report.screenshots.includes(name)) report.screenshots.push(name)
}

async function theme(page, value) {
  await navigate(page, 'Settings')
  await page.getByRole('radio', { name: value, exact: true }).click()
  await expect(page.getByRole('radio', { name: value, exact: true })).toBeChecked()
}

const readContacts = (page) => invoke(page, 'contacts_list', { input: { search: '', offset: 0, limit: 100, sort: 'email' } })
const openCampaign = async (page) => {
  await navigate(page, 'Campaigns')
  await page.getByRole('button', { name: 'Synthetic school campaign', exact: true }).click()
}

try {
  let page = await reopen()
  const before = await readContacts(page)
  const allowed = ['office@annapurna.example.test', 'principal@triveni.example.test', ...(resume ? contacts.map(([email]) => email) : [])]
  assert(before.total <= allowed.length && before.rows.every((row) => allowed.includes(row.email)), 'Run against the synthetic workspace')
  assert.equal((await invoke(page, 'accounts_list')).accounts.length, 0)
  const priorCampaigns = await invoke(page, 'campaigns_list', { search: '', archived: false, offset: 0 })
  assert(priorCampaigns.length === 0 || (resume && priorCampaigns.length === 1 &&
    priorCampaigns[0].name === 'Synthetic school campaign' && priorCampaigns[0].state !== 'Prepared'))
  await theme(page, 'Light')
  if (!resume) {
    await navigate(page, 'Contacts')
    await page.getByRole('button', { name: 'Import contacts', exact: true }).click()
    const importer = page.getByRole('dialog', { name: 'Import contacts' })
    await importer.getByRole('button', { name: 'Choose file' }).click()
    capture = undefined
    console.log('NATIVE_PICKER_WAIT XLSX ' + excel)
    await expect(importer.getByText(path.basename(excel), { exact: true })).toBeVisible({ timeout: 600000 })
    capture = page
    await importer.getByRole('button', { name: 'Read columns' }).click()
    await importer.getByRole('button', { name: 'Preview rows' }).click()
    await screenshot(page, 'light-school-import.png')
    await importer.getByRole('button', { name: 'Import options' }).click()
    await importer.getByRole('button', { name: 'Review import' }).click()
    await importer.getByRole('button', { name: 'Confirm import' }).click()
    await importer.getByRole('button', { name: 'Done' }).click()
    report.checks.push('Production XLSX picker, mapping, validation and new synthetic records')
  }
  const after = resume ? before : await readContacts(page)
  if (!resume) assert.equal(after.total, before.total + 3)
  const people = contacts.map(([email]) => after.rows.find((row) => row.email === email))
  assert(people.every(Boolean))
  if (!resume) {
    const createCatalog = (kind, label, fieldType) => invoke(page, 'catalog_save', { input: { kind, label, fieldType } })
    const listA = await createCatalog('list', 'Synthetic schools A')
    const listB = await createCatalog('list', 'Synthetic schools B')
    const district = await createCatalog('field', 'Synthetic district', 'text')
    await invoke(page, 'contacts_assign', { ids: [people[0].id, people[1].id], listId: listA, tagIds: [] })
    await invoke(page, 'contacts_assign', { ids: [people[0].id, people[2].id], listId: listB, tagIds: [] })
    await invoke(page, 'contact_save', { input: { ...people[0], values: [{ fieldId: district, value: 'काठमाडौं' }] } })
    await invoke(page, 'suppression_add', { email: people[1].email, reason: 'Synthetic suppression test' })
  }
  const endpoint = { host: 'localhost', username: 'synthetic', port: 465, security: 'tls' }
  senderId = await invoke(page, 'account_save', { input: { displayName: 'Synthetic sender', senderName: 'School Partnerships',
    senderEmail: 'sender@phase3.example.test', replyTo: '', preset: 'custom', smtp: endpoint,
    imap: { ...endpoint, port: 993 }, smtpPassword: vaultFixture, imapPassword: vaultFixture,
  } })
  await navigate(page, 'Templates')
  await page.getByRole('button', { name: 'Sender signatures', exact: true }).click()
  await page.getByRole('button', { name: 'New signature' }).click()
  await page.getByLabel('Signature name').fill('Synthetic closing')
  await page.getByRole('textbox', { name: 'Rich-text signature' }).fill('Regards, {{sender_name}}')
  await page.getByLabel('Default for this sender').check()
  await page.getByRole('button', { name: 'Save signature' }).click()
  await expect(page.getByRole('button', { name: 'Synthetic closing', exact: true })).toBeVisible()

  await page.getByRole('button', { name: 'Templates', exact: true }).click()
  if (resume) {
    await page.getByRole('button', { name: 'Synthetic school proposal', exact: true }).click()
  } else {
    await page.getByRole('button', { name: 'New template' }).click()
    await page.getByLabel('Template name').fill('Synthetic school proposal')
    await page.getByRole('textbox', { name: 'Subject', exact: true }).fill('Proposal for {{organization}}')
    await page.getByRole('textbox', { name: 'Rich-text body' }).fill('नमस्ते, district ')
    await page.getByText('Insert variable', { exact: true }).click()
    await page.getByLabel('Search variables').fill('Synthetic district')
    await page.getByLabel('Fallback for this insertion').fill('School district')
    await page.getByRole('button', { name: /Synthetic district Contact custom field/ }).click()
    await page.getByText('Insert variable', { exact: true }).click()
  }
  await page.getByLabel('Sender signature').selectOption({ label: 'Synthetic closing · Synthetic sender' })
  if (!resume) {
    await page.getByRole('button', { name: 'Add attachments' }).click()
    capture = undefined
    console.log('NATIVE_PICKER_WAIT PDF ' + pdf)
  }
  await expect(page.getByText(path.basename(pdf), { exact: true })).toBeVisible({ timeout: resume ? 10000 : 600000 })
  capture = page
  const extra = page.getByRole('button', { name: 'Remove synthetic-schools.xlsx', exact: true })
  if (await extra.isVisible()) await extra.click()
  await page.locator('.studio-contact-picker select').selectOption(String(people[0].id))
  await expect(page.locator('iframe[title="Message preview HTML"]').contentFrame().getByText(/काठमाडौं/)).toBeVisible()
  await screenshot(page, 'light-template-studio.png')
  const priorTemplates = await invoke(page, 'templates_list', { search: 'Synthetic school proposal', archived: false, offset: 0 })
  const nextVersion = (priorTemplates[0].latestVersion ?? 0) + 1
  await page.getByRole('button', { name: 'Create version' }).click()
  await expect(page.getByText('Version ' + nextVersion + ' saved.')).toBeVisible()
  const templated = 'Rich template with custom variable, fallback, sender signature and managed native PDF attachment'
  if (!report.checks.includes(templated)) report.checks.push(templated)
  console.log('Native template and managed PDF verified')

  await navigate(page, 'Campaigns')
  await page.getByRole('button', { name: priorCampaigns.length ? 'Synthetic school campaign' : 'New campaign', exact: true }).click()
  const steps = page.getByRole('navigation', { name: 'Campaign steps' })
  await steps.getByRole('button', { name: /Details/ }).click()
  await page.getByLabel('Campaign name').fill('Synthetic school campaign')
  await page.getByLabel('Sender account').selectOption(String(senderId))
  await steps.getByRole('button', { name: /Audience/ }).click()
  await page.getByLabel(/Synthetic schools A/).check()
  await page.getByLabel(/Synthetic schools B/).check()
  await expect(page.getByText('Globally suppressed', { exact: true })).toBeVisible()
  await expect(page.getByText('Selected 2 times', { exact: true })).toBeVisible()
  await screenshot(page, 'light-overlap-and-suppression.png')
  await steps.getByRole('button', { name: /Content/ }).click()
  const content = page.getByRole('complementary', { name: 'Campaign content settings' })
  await content.locator('select').nth(0).selectOption({ label: 'Synthetic school proposal' })
  await content.locator('select').nth(1).selectOption({ label: 'Version ' + nextVersion })
  await page.getByRole('button', { name: 'Use template version' }).click()
  await expect(page.getByRole('textbox', { name: 'Subject', exact: true })).toHaveValue('Proposal for {{organization}}')
  await steps.getByRole('button', { name: /Sending settings/ }).click()
  await page.getByLabel('Campaign timezone').fill('Asia/Kathmandu')
  await page.getByLabel('Campaign daily limit').fill('24')
  await page.getByLabel('Campaign hourly limit').fill('6')
  await page.getByLabel('Campaign minimum interval (seconds)').fill('120')
  await steps.getByRole('button', { name: /Preview and validate/ }).click()
  await page.getByRole('button', { name: 'Run validation' }).click()
  await expect(page.getByRole('heading', { name: 'Needs attention', exact: true })).toBeVisible()
  await expect(page.getByText(/Resolve message errors/)).toBeVisible()
  await screenshot(page, 'light-preflight-blocked.png')
  await steps.getByRole('button', { name: /Content/ }).click()
  await page.getByText('Variable fallbacks', { exact: true }).click()
  await page.locator('.studio-compose-fields details').filter({ hasText: 'Variable fallbacks' }).locator('select').selectOption('organization')
  await page.getByLabel('Fallback', { exact: true }).fill('School office')
  await page.getByRole('button', { name: 'Set fallback' }).click()
  await steps.getByRole('button', { name: /Preview and validate/ }).click()
  await page.getByRole('button', { name: 'Run validation' }).click()
  await expect(page.getByRole('heading', { name: 'Ready for preparation', exact: true })).toBeVisible()
  await page.getByRole('button', { name: people[2].email, exact: true }).click()
  await expect(page.getByText('Proposal for School office', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Plain text', exact: true }).click()
  await expect(page.locator('.studio-plain')).toContainText('School district')
  await expect(page.locator('.studio-plain')).toContainText('Regards, School Partnerships')
  await screenshot(page, 'light-personalized-plain-text.png')
  await page.getByRole('button', { name: people[0].email, exact: true }).click()
  await expect(page.getByText('Proposal for Juniper Model School', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Review preparation' }).click()
  await page.getByLabel('Confirm this audience and message revision').check()
  await page.getByRole('button', { name: 'Prepare campaign', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Prepared revision 1' })).toBeVisible()
  await expect(page.getByText('Proposal for Juniper Model School', { exact: true })).toBeVisible()
  await screenshot(page, 'light-prepared-revision.png')
  await unlink(pdf)
  report.checks.push('Overlapping audience, suppression, schedule, blocked preflight, fallback repair, recipient previews and explicit preparation')

  await navigate(page, 'Templates')
  await page.getByRole('button', { name: 'Synthetic school proposal', exact: true }).click()
  await page.getByRole('textbox', { name: 'Subject', exact: true }).fill('Edited template after preparation')
  await expect(page.getByText('Draft saved', { exact: true })).toBeVisible()
  const changed = await invoke(page, 'contact_detail', { id: people[0].id })
  await invoke(page, 'contact_save', { input: { ...changed, organization: 'Edited school after preparation' } })
  await theme(page, 'Dark')
  await openCampaign(page)
  await expect(page.getByText('Proposal for Juniper Model School', { exact: true })).toBeVisible()
  await screenshot(page, 'dark-prepared-revision.png')
  page = await reopen()
  await openCampaign(page)
  await expect(page.getByRole('heading', { name: 'Prepared revision 1' })).toBeVisible()
  await expect(page.getByText('Proposal for Juniper Model School', { exact: true })).toBeVisible()
  await expect(page.getByText('synthetic-proposal.pdf', { exact: true })).toBeVisible()
  await screenshot(page, 'dark-prepared-after-restart.png')
  await navigate(page, 'Templates')
  await page.getByRole('button', { name: 'Synthetic school proposal', exact: true }).click()
  await expect(page.getByRole('textbox', { name: 'Subject', exact: true })).toHaveValue('Edited template after preparation')
  await screenshot(page, 'dark-template-studio.png')
  await assert.rejects(() => invoke(page, 'plugin:fs|read_text_file', { path: 'synthetic-denied.txt' }))
  report.checks.push('Prepared content and attachment survived source deletion, template and contact editing, and restart')
  report.checks.push('Unauthorized file IPC rejected')
  assert.deepEqual(report.externalRequests, [])
  assert.deepEqual(report.pageErrors, [])
} catch (error) {
  report.error = String(error)
  throw error
} finally {
  recording = false
  capture = undefined
  if (app) {
    if (senderId) {
      try {
        const { accounts } = await invoke(app.page, 'accounts_list')
        const sender = accounts.find((account) => account.id === senderId && account.senderEmail === 'sender@phase3.example.test')
        if (sender) assert.equal(await invoke(app.page, 'account_remove', { id: sender.id, revision: sender.revision, confirmed: true }), 0)
      } catch { report.credentialCleanup = 'Synthetic account cleanup needs verification' }
    }
    await app.close()
  }
  if (!report.error) {
    const db = new DatabaseSync(path.join(process.env.APPDATA, 'io.github.yuckyou1.pigeon', 'workspace.sqlite3'), { readOnly: true })
    assert(!db.prepare("SELECT 1 FROM sqlite_schema WHERE name IN ('send_jobs','message_snapshots','enrollments')").get())
    assert.equal(db.prepare('SELECT count(*) AS count FROM campaign_revisions WHERE sealed=1').get().count, 1)
    const snapshots = db.prepare('SELECT frozen,validation FROM campaign_revisions').all()
    assert(!JSON.stringify(snapshots).includes(vaultFixture))
    assert(!JSON.stringify(snapshots).includes('credential_slot'))
    db.close()
    report.checks.push('One immutable revision, no queue tables, and no credential material in snapshots')
  }
  await recorder
  if (frames.length && process.env.PIGEON_FFMPEG) {
    const sequence = path.join(out, 'frames.jpg')
    try {
      await writeFile(sequence, Buffer.concat(frames))
      await exec(process.env.PIGEON_FFMPEG, ['-y', '-f', 'image2pipe', '-framerate', '5', '-i', sequence,
        '-vf', 'scale=1280:800', '-an', '-c:v', 'libvpx-vp9', '-pix_fmt', 'yuv420p', path.join(out, 'pigeon-phase-3-native.webm')])
      report.recording = { file: 'pigeon-phase-3-native.webm', frames: frames.length }
    } catch (error) { report.recording = { error: String(error) } }
    finally { await unlink(sequence).catch(() => {}) }
  }
  await writeFile(path.join(out, 'report.json'), JSON.stringify(report, null, 2) + '\n')
}

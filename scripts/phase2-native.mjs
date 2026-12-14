import assert from 'node:assert/strict'
import { execFile, spawn } from 'node:child_process'
import { access, copyFile, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { createServer } from 'node:net'
import os from 'node:os'
import path from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { promisify } from 'node:util'
import { chromium, expect } from '@playwright/test'
import { controlledMail, smtpFixture, imapFixture } from './controlled-mail.mjs'
import { fixture } from './synthetic-contacts.mjs'

if (process.platform !== 'win32') throw new Error('Run the native Phase 2 workflow on Windows.')
const exec = promisify(execFile)
const exe = path.resolve(process.argv[2] ?? '.tooling/pigeon-phase2-qa.exe')
const output = path.resolve(process.argv[3] ?? 'test-results/phase-2-native')
const root = await mkdtemp(path.join(os.tmpdir(), 'pigeon-phase2-'))
await mkdir(output, { recursive: true })
const schools = await fixture(root)
const mail = await controlledMail(root)
const nativePicker = process.env.PIGEON_NATIVE_PICKER === '1'
const ffmpeg = process.env.PIGEON_FFMPEG
const report = { executable: exe, checks: [], benchmarks: [], screenshots: [], errors: [], externalRequests: [] }
const live = new Set()
const frames = []
let recording = Boolean(ffmpeg), recordingPage
const recorder = (async () => {
  while (recording) {
    if (recordingPage && !recordingPage.isClosed()) {
      const frame = await recordingPage.screenshot({ type: 'jpeg', quality: 75, scale: 'css', timeout: 2400 }).catch(() => null)
      if (frame) frames.push(frame)
    }
    await delay(175)
  }
})()

async function open(sheet) {
  const portServer = createServer()
  await new Promise((resolve, reject) => portServer.once('error', reject).listen(0, '127.0.0.1', resolve))
  const { port } = portServer.address()
  await new Promise((resolve) => portServer.close(resolve))
  const env = {
    ...process.env,
    PIGEON_QA_PROFILE: root,
    PIGEON_QA_CA: mail.ca,
    PIGEON_QA_AUTO_SAVE: '1',
    WEBVIEW2_USER_DATA_FOLDER: await mkdtemp(path.join(root, 'edge-')),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: [
      '--remote-debugging-port=' + port, '--remote-debugging-address=127.0.0.1',
      '--disable-background-networking', '--proxy-server=http://127.0.0.1:9',
      '--proxy-bypass-list=127.0.0.1;localhost;tauri.localhost;ipc.localhost',
    ].join(' '),
  }
  delete env.PIGEON_QA_SHEET
  if (sheet) env.PIGEON_QA_SHEET = sheet
  const child = spawn(exe, [], { env, stdio: 'ignore' })
  live.add(child)
  const closed = new Promise((resolve) => { child.once('error', resolve); child.once('exit', resolve) })
  const endpoint = 'http://127.0.0.1:' + port
  await expect.poll(() => fetch(endpoint + '/json/version').then((response) => response.ok, () => false),
    { timeout: 20000, message: 'compiled Pigeon must open WebView2' }).toBe(true)
  const browser = await chromium.connectOverCDP(endpoint)
  const context = browser.contexts()[0]
  const page = context.pages()[0] ?? await context.waitForEvent('page')
  page.on('pageerror', (error) => report.errors.push(error.message))
  page.on('console', (entry) => { if (entry.type() === 'error') report.errors.push(entry.text()) })
  page.on('request', (request) => {
    const host = new URL(request.url()).hostname
    if (!['tauri.localhost', 'ipc.localhost', 'localhost', ''].includes(host)) report.externalRequests.push(host)
  })
  await page.setViewportSize({ width: 1280, height: 760 })
  await expect(page.getByRole('status', { name: '' }).first()).toHaveText('Workspace ready')
  await access(path.join(root, 'workspace.sqlite3'))
  return {
    child, page,
    async close() {
      if (recordingPage === page) recordingPage = undefined
      await exec('taskkill.exe', ['/PID', String(child.pid)])
      assert.equal(await Promise.race([closed, delay(6000, 'timeout', { ref: false })]), 0, 'graceful native process exit')
      live.delete(child)
      await browser.close().catch(() => {})
    },
  }
}

async function navigate(page, name) {
  await page.getByRole('navigation').getByRole('link', { name, exact: true }).click()
  await expect(page.getByRole('heading', { level: 1, name, exact: true })).toBeVisible()
}
async function screenshot(page, name) {
  await page.screenshot({ path: path.join(output, name), scale: 'css' })
  report.screenshots.push(name)
}
async function theme(page, name) {
  await navigate(page, 'Settings')
  const option = page.getByRole('radio', { name, exact: true })
  await option.click()
  await expect(option).toBeChecked()
}
async function prepareImport(page, name, manual) {
  await page.getByRole('button', { name: 'Import contacts', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Import contacts' })
  await dialog.getByRole('button', { name: 'Choose file' }).click()
  if (manual) console.log('NATIVE_PICKER_WAIT ' + schools.excel)
  await expect(dialog.getByText(name, { exact: true })).toBeVisible({ timeout: manual ? 150000 : 15000 })
  await dialog.getByRole('button', { name: 'Read columns' }).click()
  await expect(dialog.getByRole('button', { name: 'Preview rows' })).toBeEnabled()
  return dialog
}
async function finishImport(dialog, list) {
  await dialog.getByRole('button', { name: 'Preview rows' }).click()
  await dialog.getByRole('button', { name: 'Import options' }).click()
  if (list) await dialog.getByLabel('Contact list').selectOption({ label: list })
  await dialog.getByRole('button', { name: 'Review import' }).click()
  await expect(dialog.getByRole('button', { name: 'Confirm import' })).toBeEnabled({ timeout: 15000 })
}
const stat = (dialog, label) => dialog.locator('.import-stats').getByText(label, { exact: true }).locator('..').locator('strong')

async function guardOutput() {
  const secrets = [smtpFixture.password, imapFixture.password]
  for (const filename of ['workspace.sqlite3', 'workspace.sqlite3-wal', 'pigeon-import-errors.csv', 'pigeon-suppression.csv']) {
    const bytes = await readFile(path.join(root, filename)).catch(() => null)
    if (bytes) for (const secret of secrets) assert(!bytes.includes(Buffer.from(secret)), 'synthetic credential leak in a persisted artifact')
  }
  for (const entry of report.errors) for (const secret of secrets) assert(!entry.includes(secret), 'synthetic credential leak in renderer diagnostics')
}

try {
  let app = await open(nativePicker ? undefined : schools.excel)
  let page = app.page
  recordingPage = page
  await theme(page, 'Light')
  await navigate(page, 'Contacts')
  await page.getByRole('button', { name: 'Manage', exact: true }).click()
  let modal = page.getByRole('dialog')
  await modal.getByLabel('New list').fill('Schools — Kathmandu')
  await modal.getByRole('button', { name: 'Create list' }).click()
  await expect(modal.getByText('Schools — Kathmandu', { exact: true })).toBeVisible()
  await modal.getByRole('button', { name: 'Tags', exact: true }).click()
  await modal.getByLabel('New tag').fill('School outreach')
  await modal.getByRole('button', { name: 'Create tag' }).click()
  await expect(modal.getByText('School outreach', { exact: true })).toBeVisible()
  await modal.getByRole('button', { name: 'Custom fields', exact: true }).click()
  await modal.getByLabel('New custom field').fill('Pupil count')
  await modal.locator('select[name="fieldType"]').selectOption('number')
  await modal.getByRole('button', { name: 'Create custom field' }).click()
  await expect(modal.getByText('Pupil count', { exact: true })).toBeVisible()
  await screenshot(page, 'light-lists-tags-fields.png')
  await modal.getByRole('button', { name: 'Close dialog' }).click()

  modal = await prepareImport(page, 'synthetic-schools.xlsx', nativePicker)
  await modal.getByLabel('Map column 2 School Name').selectOption('')
  await modal.getByLabel('Map column 2 School Name').selectOption('organization')
  await screenshot(page, 'light-import-mapping.png')
  await finishImport(modal, 'Schools — Kathmandu')
  await expect(stat(modal, 'Duplicates in file')).toHaveText('1')
  await expect(stat(modal, 'Invalid email')).toHaveText('1')
  await expect(stat(modal, 'Missing email')).toHaveText('1')
  await screenshot(page, 'light-import-reviewed.png')
  await modal.getByRole('button', { name: 'Confirm import' }).click()
  await expect(stat(modal, 'Created')).toHaveText('2')
  await modal.getByRole('button', { name: 'Save error report' }).click()
  await expect.poll(() => access(path.join(root, 'pigeon-import-errors.csv')).then(() => true, () => false)).toBe(true)
  await copyFile(path.join(root, 'pigeon-import-errors.csv'), path.join(output, 'synthetic-import-errors.csv'))
  await modal.getByRole('button', { name: 'Done', exact: true }).click()
  report.checks.push('XLSX mapped, validated and committed with duplicate and invalid rows; CSV error report saved')
  report.picker = nativePicker ? 'Windows native open dialog' : 'QA fixture chooser with production import parser'

  await page.getByLabel('Filter by list').selectOption({ label: 'Schools — Kathmandu' })
  await page.getByRole('searchbox', { name: 'Search contacts' }).fill('Annapurna')
  await expect(page.getByRole('button', { name: 'Asha', exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Asha', exact: true }).click()
  await page.getByRole('button', { name: 'Edit contact' }).click()
  modal = page.getByRole('dialog', { name: 'Edit contact' })
  await modal.getByLabel('First name').fill('Asha Maya')
  await modal.getByLabel('Pupil count').fill('325')
  await modal.getByRole('button', { name: 'Save contact' }).click()
  await expect(page.locator('#contact-detail-title')).toHaveText('Asha Maya')
  await page.getByLabel('Select Asha Maya', { exact: true }).check()
  await page.getByRole('button', { name: 'Assign lists or tags' }).click()
  modal = page.getByRole('dialog')
  await modal.getByLabel('School outreach').check()
  await modal.getByRole('button', { name: 'Assign contacts' }).click()
  await expect(page.locator('.contact-chips')).toContainText('School outreach')
  await screenshot(page, 'light-contact-detail.png')
  await page.getByRole('button', { name: 'New contact', exact: true }).click()
  modal = page.getByRole('dialog', { name: 'New contact' })
  await modal.getByLabel('Email address').fill('temporary@example.test')
  await modal.getByRole('button', { name: 'Save contact' }).click()
  await expect(page.locator('#contact-detail-title')).toHaveText('temporary@example.test')
  await page.getByRole('button', { name: 'Delete contact', exact: true }).click()
  await page.getByRole('dialog').getByRole('button', { name: 'Confirm delete' }).click()
  await expect(page.locator('#contact-detail-title')).toHaveCount(0)
  report.checks.push('Native create, edit, search, filter, bulk tag assignment and contact deletion')

  await page.getByRole('button', { name: 'Do not contact', exact: true }).click()
  modal = page.getByRole('dialog', { name: 'Do not contact' })
  await modal.getByLabel('Email address').fill('office@annapurna.example.test')
  await modal.getByLabel('Reason', { exact: true }).fill('Synthetic opt-out request')
  await modal.getByRole('button', { name: 'Add suppression' }).click()
  await expect(modal.getByRole('cell', { name: /^office@annapurna\.example\.test/ })).toBeVisible()
  await screenshot(page, 'light-suppression.png')
  await modal.getByRole('button', { name: 'Export CSV' }).click()
  await expect.poll(() => access(path.join(root, 'pigeon-suppression.csv')).then(() => true, () => false)).toBe(true)
  await copyFile(path.join(root, 'pigeon-suppression.csv'), path.join(output, 'synthetic-suppression.csv'))
  await modal.getByRole('button', { name: 'Done', exact: true }).click()

  await navigate(page, 'Email Accounts')
  await page.getByRole('button', { name: 'Add account' }).click()
  modal = page.getByRole('dialog', { name: 'Add email account' })
  await modal.getByRole('button', { name: 'Configure account' }).click()
  await modal.getByLabel('Account name').fill('Controlled school mailbox')
  await modal.getByLabel('Sender email').fill('school-office@example.test')
  await modal.getByLabel('Sender display name').fill('Synthetic school office')
  await modal.getByLabel('SMTP hostname').fill('localhost')
  await modal.getByLabel('SMTP port').fill(String(mail.smtp))
  await modal.getByLabel('SMTP username').fill(smtpFixture.user)
  await modal.getByLabel('IMAP hostname').fill('localhost')
  await modal.getByLabel('IMAP port').fill(String(mail.imap))
  await modal.getByLabel('IMAP security').selectOption('start_tls')
  await modal.getByLabel('IMAP username').fill(imapFixture.user)
  await screenshot(page, 'light-account-configuration.png')
  recordingPage = undefined
  await delay(300)
  await modal.getByRole('button', { name: 'Continue to credentials' }).click()
  await modal.getByLabel('SMTP password').fill(smtpFixture.password)
  await modal.getByLabel('IMAP password').fill(imapFixture.password)
  await modal.getByRole('button', { name: 'Save account' }).click()
  await expect(modal).toHaveCount(0)
  recordingPage = page
  await page.getByRole('button', { name: 'Test SMTP' }).click()
  await expect(page.locator('[aria-label="SMTP health"]')).toContainText('Verified')
  await expect(page.locator('[aria-label="IMAP health"]')).toContainText('Configured')
  await page.getByRole('button', { name: 'Test IMAP' }).click()
  await expect(page.locator('[aria-label="IMAP health"]')).toContainText('Verified')
  await screenshot(page, 'light-account-verified.png')
  const authorized = await page.evaluate(async () => {
    const api = window.__TAURI_INTERNALS__.invoke
    const meta = await api('accounts_list')
    const denied = await Promise.allSettled([api('plugin:dialog|open', { options: {} }),
      api('plugin:fs|read_text_file', { path: 'synthetic-denied.txt' })])
    return { meta, denied: denied.map((item) => item.status === 'rejected' && /not allowed|denied|permission/i.test(String(item.reason))) }
  })
  assert.deepEqual(authorized.denied, [true, true])
  const publicView = JSON.stringify(authorized.meta)
  for (const value of [smtpFixture.password, imapFixture.password, 'credentialSlot']) assert(!publicView.includes(value))
  await guardOutput()
  report.checks.push('Windows Credential Manager and verified SMTP implicit TLS / IMAP STARTTLS; forbidden plugin IPC denied')
  await theme(page, 'Dark')
  await navigate(page, 'Email Accounts')
  await screenshot(page, 'dark-account-verified.png')
  await delay(650)
  await app.close()

  const workingCsv = path.join(root, 'working.csv')
  await copyFile(schools.csv, workingCsv)
  app = await open(workingCsv)
  page = app.page
  recordingPage = page
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
  await navigate(page, 'Email Accounts')
  await expect(page.locator('[aria-label="SMTP health"]')).toContainText('Verified')
  await expect(page.locator('[aria-label="IMAP health"]')).toContainText('Verified')
  await page.getByRole('button', { name: 'Remove', exact: true }).click()
  await page.getByRole('dialog').getByRole('button', { name: 'Confirm removal' }).click()
  await expect(page.getByText('No email accounts yet')).toBeVisible()
  assert.equal((await page.evaluate(() => window.__TAURI_INTERNALS__.invoke('accounts_list'))).cleanupPending, 0)
  await navigate(page, 'Contacts')
  await page.getByLabel('Filter by tag').selectOption({ label: 'School outreach' })
  await expect(page.getByRole('button', { name: 'Asha Maya', exact: true })).toBeVisible()
  await screenshot(page, 'dark-contact-persisted.png')
  await page.getByRole('button', { name: 'Asha Maya', exact: true }).click()
  await expect(page.locator('.contact-detail')).toContainText('325')
  await page.getByRole('button', { name: 'Delete contact', exact: true }).click()
  await page.getByRole('dialog').getByRole('button', { name: 'Confirm delete' }).click()
  await expect(page.getByRole('button', { name: 'Asha Maya', exact: true })).toHaveCount(0)
  modal = await prepareImport(page, 'working.csv', false)
  await finishImport(modal)
  await expect(stat(modal, 'Suppressed')).toHaveText('1')
  await modal.getByRole('button', { name: 'Confirm import' }).click()
  await expect(stat(modal, 'Created')).toHaveText('0')
  await screenshot(page, 'dark-suppressed-reimport.png')
  await modal.getByRole('button', { name: 'Done', exact: true }).click()
  report.checks.push('Restart preserved email verification, theme, lists, tags and custom values; deleted contact stayed suppressed on CSV reimport')
  await delay(650)
  recordingPage = undefined

  for (const count of [100, 1000, 10000, 50000]) {
    const rows = Array.from({ length: count }, (_, i) => 'bench-' + count + '-' + i + '@example.test,School ' + i)
    await writeFile(workingCsv, 'Email,Organization\n' + rows.join('\n') + '\n')
    modal = await prepareImport(page, 'working.csv', false)
    await finishImport(modal)
    await page.bringToFront()
    await page.evaluate(() => {
      const activity = { active: true, frames: 0, maximumGapMs: 0, previous: 0 }
      window.pigeonBenchmark = activity
      const tick = (time) => {
        if (!activity.active) return
        if (activity.previous) activity.maximumGapMs = Math.max(activity.maximumGapMs, time - activity.previous)
        activity.previous = time; activity.frames++
        requestAnimationFrame(tick)
      }
      requestAnimationFrame(tick)
    })
    const start = performance.now()
    await modal.getByRole('button', { name: 'Confirm import' }).click()
    await expect(stat(modal, 'Created')).toHaveText(count.toLocaleString('en-US'), { timeout: 30000 })
    const elapsedMs = performance.now() - start
    const activity = await page.evaluate(() => {
      const frame = window.pigeonBenchmark
      frame.active = false
      return { frames: frame.frames, maximumGapMs: frame.maximumGapMs }
    })
    report.benchmarks.push({ rows: count, elapsedMs, ...activity })
    await modal.getByRole('button', { name: 'Done', exact: true }).click()
  }
  await guardOutput()
  assert.equal(mail.observed.forbidden, 0)
  assert(mail.observed.smtpAuth >= 1 && mail.observed.imapAuth >= 1 && mail.observed.examine >= 1)
  assert.deepEqual(report.errors, [])
  assert.deepEqual(report.externalRequests, [])
  await app.close()

  recording = false
  await recorder
  if (ffmpeg && frames.length) {
    const input = path.join(root, 'recording-input.mjpeg')
    const movie = path.join(output, 'pigeon-phase-2-native.webm')
    await writeFile(input, Buffer.concat(frames))
    try {
      await exec(ffmpeg, ['-y', '-loglevel', 'error', '-f', 'image2pipe', '-framerate', '5', '-vcodec', 'mjpeg', '-i', input,
        '-an', '-c:v', 'libvpx-vp9', '-pix_fmt', 'yuv420p', '-b:v', '1000k', movie], { windowsHide: true })
    } finally { await rm(input) }
    report.recording = { file: path.basename(movie), frames: frames.length, credentialsStepExcluded: true }
  }
  report.controlledMail = mail.observed
  console.log('Native Phase 2 workflow passed. Evidence in ' + output)
} catch (error) {
  const detail = [smtpFixture.password, imapFixture.password].reduce((text, value) => text.replaceAll(value, '[redacted]'),
    String(error?.message ?? error).split('\n').slice(0, 8).join('\n'))
  report.failure = detail
  console.error(detail)
  process.exitCode = 1
} finally {
  recording = false
  for (const child of live) child.kill()
  await mail.close()
  await writeFile(path.join(output, 'report.json'), JSON.stringify(report, null, 2) + '\n')
}

import assert from 'node:assert/strict'
import { execFile, spawn } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdir, mkdtemp, readFile, writeFile } from 'node:fs/promises'
import { createServer } from 'node:net'
import path from 'node:path'
import { promisify } from 'node:util'
import { chromium, expect } from '@playwright/test'
import { fixture } from './synthetic-contacts.mjs'

const run = promisify(execFile)
const exe = path.resolve(process.argv[2] ?? 'src-tauri/target/release/pigeon.exe')
const out = path.resolve(process.argv[3] ?? 'test-results/production-picker')
const address = 'office@annapurna.example.test'
await mkdir(out, { recursive: true })
const { excel } = await fixture(path.join(out, 'fixtures'))
const browserProfiles = await mkdtemp(path.join(out, 'webview-'))

async function open() {
  const server = createServer()
  await new Promise((resolve, reject) => server.once('error', reject).listen(0, '127.0.0.1', resolve))
  const { port } = server.address()
  await new Promise((resolve) => server.close(resolve))
  const env = { ...process.env,
    WEBVIEW2_USER_DATA_FOLDER: await mkdtemp(path.join(browserProfiles, 'run-')),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: [
      '--remote-debugging-port=' + port, '--remote-debugging-address=127.0.0.1',
      '--disable-background-networking', '--proxy-server=http://127.0.0.1:9',
      '--proxy-bypass-list=127.0.0.1;localhost;tauri.localhost;ipc.localhost',
    ].join(' '),
  }
  for (const key of Object.keys(env)) if (key.startsWith('PIGEON_QA_')) delete env[key]
  const child = spawn(exe, [], { env, stdio: 'ignore' })
  const endpoint = 'http://127.0.0.1:' + port
  try {
    await expect.poll(() => fetch(endpoint + '/json/version').then((r) => r.ok, () => false),
      { timeout: 25000 }).toBe(true)
    const browser = await chromium.connectOverCDP(endpoint)
    const context = browser.contexts()[0]
    const page = context.pages()[0] ?? await context.waitForEvent('page')
    await expect(page.getByText('Workspace ready', { exact: true })).toBeVisible()
    return { child, browser, page }
  } catch (error) {
    await run('taskkill.exe', ['/PID', String(child.pid)]).catch(() => {})
    throw error
  }
}

async function close(app) {
  const exited = new Promise((resolve) => app.child.once('exit', resolve))
  await run('taskkill.exe', ['/PID', String(app.child.pid)])
  await exited
  await app.browser.close().catch(() => {})
}

const report = { executable: exe, sha256: createHash('sha256').update(await readFile(exe)).digest('hex'),
  specimen: path.basename(excel), checks: [] }
let app
try {
  app = await open()
  const page = app.page
  const contactLink = page.getByRole('navigation').getByRole('link', { name: 'Contacts', exact: true })
  await contactLink.click()
  await expect(page.getByText(address, { exact: true })).toHaveCount(0)
  await page.getByRole('button', { name: 'Import contacts', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Import contacts' })
  await dialog.getByRole('button', { name: 'Choose file' }).click()
  console.log('NATIVE_PICKER_WAIT ' + excel)
  await expect(dialog.getByText(path.basename(excel), { exact: true })).toBeVisible({ timeout: 300000 })
  report.checks.push('Production native picker returned the synthetic worksheet')
  await dialog.getByRole('button', { name: 'Read columns' }).click()
  await expect(dialog.getByRole('button', { name: 'Preview rows' })).toBeEnabled()
  await dialog.getByRole('button', { name: 'Preview rows' }).click()
  await page.screenshot({ path: path.join(out, 'production-mapped-worksheet.png') })
  await dialog.getByRole('button', { name: 'Import options' }).click()
  await dialog.getByRole('button', { name: 'Review import' }).click()
  await expect(dialog.getByRole('button', { name: 'Confirm import' })).toBeEnabled()
  await page.screenshot({ path: path.join(out, 'production-import-validation.png') })
  await dialog.getByRole('button', { name: 'Confirm import' }).click()
  await expect(dialog.getByRole('button', { name: 'Done' })).toBeVisible()
  await dialog.getByRole('button', { name: 'Done' }).click()
  await expect(page.getByText(address, { exact: true })).toBeVisible()
  report.checks.push('Mapped, previewed, validated and imported synthetic records')
  await close(app)
  app = await open()
  await app.page.getByRole('navigation').getByRole('link', { name: 'Contacts', exact: true }).click()
  await expect(app.page.getByText(address, { exact: true })).toBeVisible()
  await expect(app.page.getByText('principal@triveni.example.test', { exact: true })).toBeVisible()
  await app.page.screenshot({ path: path.join(out, 'production-persisted-contacts.png') })
  report.checks.push('Both valid synthetic addresses persisted across restart')
  assert.equal(report.checks.length, 3)
} catch (err) {
  report.error = String(err)
  throw err
} finally {
  if (app?.child.exitCode === null) await close(app)
  await writeFile(path.join(out, 'picker-report.json'), JSON.stringify(report, null, 2) + '\n')
}

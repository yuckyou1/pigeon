import { execFile, spawn } from 'node:child_process'
import { mkdtemp } from 'node:fs/promises'
import { createServer } from 'node:net'
import path from 'node:path'
import { promisify } from 'node:util'
import { chromium, expect } from '@playwright/test'

export const exec = promisify(execFile)

export async function native(exe, folder, profile, spreadsheet, controlled = false) {
  const server = createServer()
  await new Promise((resolve, reject) => server.once('error', reject).listen(0, '127.0.0.1', resolve))
  const { port } = server.address()
  await new Promise((resolve) => server.close(resolve))
  const env = { ...process.env,
    WEBVIEW2_USER_DATA_FOLDER: await mkdtemp(path.join(folder, 'webview-')),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: [
      '--remote-debugging-port=' + port, '--remote-debugging-address=127.0.0.1',
      '--disable-background-networking', '--proxy-server=http://127.0.0.1:9',
      '--proxy-bypass-list=127.0.0.1;localhost;tauri.localhost;ipc.localhost',
    ].join(' '),
  }
  for (const key of Object.keys(env)) if (key.startsWith('PIGEON_QA_')) delete env[key]
  if (profile && !controlled) env.PIGEON_QA_PROFILE = profile
  if (profile && spreadsheet && !controlled) env.PIGEON_QA_SHEET = spreadsheet
  const processHandle = spawn(exe, controlled ? ['--controlled-workspace', profile] : [], { env, stdio: 'ignore' })
  const endpoint = 'http://127.0.0.1:' + port
  try {
    await expect.poll(() => fetch(endpoint + '/json/version').then((r) => r.ok, () => false), { timeout: 25000 }).toBe(true)
    const browser = await chromium.connectOverCDP(endpoint)
    const context = browser.contexts()[0]
    const page = context.pages()[0] ?? await context.waitForEvent('page')
    await expect(page.getByText('Workspace ready', { exact: true })).toBeVisible()
    return { page, pid: processHandle.pid, async close() {
      if (processHandle.exitCode === null) {
        const exit = new Promise((resolve) => processHandle.once('exit', resolve))
        await exec('taskkill.exe', ['/PID', String(processHandle.pid)])
        await exit
      }
      await browser.close().catch(() => {})
    } }
  } catch (error) {
    await exec('taskkill.exe', ['/PID', String(processHandle.pid)]).catch(() => {})
    throw error
  }
}

export const invoke = (page, command, args = {}) => page.evaluate(({ command, args }) =>
  window.__TAURI_INTERNALS__.invoke(command, args), { command, args })

export async function navigate(page, name) {
  await page.getByRole('navigation').getByRole('link', { name, exact: true }).click()
  await expect(page.getByRole('heading', { level: 1, name, exact: true })).toBeVisible()
}

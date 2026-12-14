import assert from 'node:assert/strict'
import { spawn, execFile } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { createServer } from 'node:net'
import path from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { promisify } from 'node:util'
import { chromium, expect } from '@playwright/test'

if (process.platform !== 'win32') throw new Error('The native smoke test requires Windows and WebView2.')
const run = promisify(execFile)
const exe = path.resolve(process.argv[2] ?? 'src-tauri/target/release/pigeon.exe')
const output = path.resolve(process.argv[3] ?? 'test-results/phase-1-native')
const ffmpeg = process.env.PIGEON_FFMPEG
const routes = ['Overview', 'Contacts', 'Campaigns', 'Sequences', 'Inbox', 'Templates', 'Leads', 'Email Accounts', 'Activity', 'Settings']
const report = { executable: exe, executableSha256: createHash('sha256').update(await readFile(exe)).digest('hex'),
  routes: [], dimensions: [], checks: [], consoleErrors: [], unexpectedRequests: [], launchMs: [] }
const live = new Set()
const frames = []
let probeUrl
let recording = false
let appForRestore
let originalTheme

await mkdir(output, { recursive: true })
const browserProfiles = await mkdtemp(path.join(output, 'webview-test-'))

async function openApp() {
  const started = performance.now()
  const server = createServer()
  await new Promise((resolve, reject) => server.once('error', reject).listen(0, '127.0.0.1', resolve))
  const { port } = server.address()
  await new Promise((resolve) => server.close(resolve))
  const child = spawn(exe, [], {
    stdio: 'ignore',
    env: {
      ...process.env,
      WEBVIEW2_USER_DATA_FOLDER: await mkdtemp(path.join(browserProfiles, 'run-')),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: [
        `--remote-debugging-port=${port}`,
        '--remote-debugging-address=127.0.0.1',
        '--disable-background-networking',
        '--proxy-server=http://127.0.0.1:9',
        '--proxy-bypass-list=127.0.0.1;localhost;tauri.localhost;ipc.localhost',
      ].join(' '),
    },
  })
  const exit = new Promise((resolve) => {
    child.once('error', resolve)
    child.once('exit', resolve)
  })
  live.add(child)
  const endpoint = `http://127.0.0.1:${port}`
  await expect.poll(async () => {
    if (child.exitCode !== null) throw new Error(`Pigeon closed during startup (${child.exitCode}).`)
    return fetch(`${endpoint}/json/version`).then((response) => response.ok, () => false)
  }, { timeout: 20_000, message: 'the packaged WebView2 must expose the test-only loopback session' }).toBe(true)
  const browser = await chromium.connectOverCDP(endpoint)
  const context = browser.contexts()[0]
  const page = context.pages()[0] ?? await context.waitForEvent('page', { timeout: 15_000 })
  report.launchMs.push(Math.round(performance.now() - started))
  page.on('pageerror', (error) => report.consoleErrors.push(error.message))
  page.on('console', (message) => {
    if (message.type() === 'error') report.consoleErrors.push(message.text())
  })
  page.on('request', (request) => {
    const url = new URL(request.url())
    if (request.url() === probeUrl) return
    if (!['tauri.localhost', 'ipc.localhost', 'localhost', ''].includes(url.hostname)) {
      report.unexpectedRequests.push(url.hostname)
    }
  })
  return { child, exit, browser, page }
}

async function closeApp(app) {
  await run('taskkill.exe', ['/PID', String(app.child.pid)])
  assert.equal(await Promise.race([app.exit, delay(6000, 'timeout', { ref: false })]), 0, 'graceful process exit')
  live.delete(app.child)
  await app.browser.close().catch(() => {})
}

async function navigate(page, name) {
  const link = page.getByRole('navigation').getByRole('link', { name, exact: true })
  await link.click()
  await expect(link).toHaveAttribute('aria-current', 'page')
  await expect(page.getByRole('heading', { level: 1, name, exact: true })).toBeVisible()
}

async function setTheme(page, theme) {
  const control = page.getByRole('radio', { name: theme, exact: true })
  await control.click()
  await expect(control).toBeChecked()
}

async function captureFrames(page) {
  while (recording && !page.isClosed()) {
    const frame = await page.screenshot({ type: 'jpeg', quality: 75, timeout: 2500 }).catch(() => null)
    if (frame) frames.push(frame)
    await delay(165)
  }
}

async function checkFits(page) {
  const width = await page.evaluate(() => {
    const main = document.querySelector('main')
    return Math.max(document.documentElement.scrollWidth - innerWidth, main.scrollWidth - main.clientWidth)
  })
  assert(width <= 1, `horizontal overflow ${width}px`)
}

try {
  let app = await openApp()
  appForRestore = app
  const page = app.page
  await expect(page.getByRole('status')).toHaveText('Workspace ready')
  report.workspace = await page.evaluate(() => window.__TAURI_INTERNALS__.invoke('workspace_status'))
  originalTheme = await page.evaluate(async () => {
    const prefs = await window.__TAURI_INTERNALS__.invoke('get_preferences')
    return prefs.theme
  })
  report.checks.push('Packaged startup with external renderer networking blocked')
  report.window = await page.evaluate(() => ({ width: innerWidth, height: innerHeight, scale: devicePixelRatio }))
  await page.setViewportSize({ width: 1280, height: 720 })

  recording = Boolean(ffmpeg)
  const firstClip = captureFrames(page)
  try {
    await delay(1400)
    await navigate(page, 'Contacts')
    await delay(1050)
    await navigate(page, 'Settings')
    await setTheme(page, 'Light')
    await delay(1050)
    await setTheme(page, 'Dark')
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
    await delay(1250)
  } finally {
    recording = false
    await firstClip
  }

  const rejected = await page.evaluate(async () => {
    const invoke = window.__TAURI_INTERNALS__.invoke
    const results = await Promise.allSettled([
      invoke('set_theme', { theme: 'invalid' }),
      invoke('plugin:window|set_title', { label: 'main', value: 'Unauthorized title' }),
      invoke('plugin:window-state|save_window_state', { flags: 1 }),
      invoke('set_theme', { theme: 'a'.repeat(128 * 1024) }),
    ])
    return results.map((result) => result.status === 'rejected' ? result.reason : null)
  })
  assert.deepEqual(rejected[0], { code: 'invalid_input' })
  assert.match(String(rejected[1]), /not allowed|denied|permission/i)
  assert.match(String(rejected[2]), /not allowed|denied|permission/i)
  assert.deepEqual(rejected[3], { code: 'invalid_input' })
  report.checks.push('Malformed and oversized theme inputs and two unauthorized native commands rejected')
  let probeConnections = 0
  const probe = createServer((connection) => { probeConnections++; connection.destroy() })
  await new Promise((resolve, reject) => probe.once('error', reject).listen(0, '127.0.0.1', resolve))
  try {
    probeUrl = `http://127.0.0.1:${probe.address().port}/`
    await page.evaluate((url) => { window.open(url, '_blank'); window.location.assign(url) }, probeUrl)
    await delay(400)
    assert.equal(new URL(page.url()).hostname, 'tauri.localhost')
    assert.equal(page.context().pages().length, 1)
    report.navigationProbe = { navigationCommitted: false, childWindowCreated: false, tcpConnections: probeConnections }
  } finally { await new Promise((resolve) => probe.close(resolve)) }
  report.checks.push('Packaged WebView denied navigation and a new window to an untrusted loopback origin')

  const competing = await openApp()
  await expect(competing.page.getByRole('alert')).toContainText('Workspace is already open')
  await closeApp(competing)
  report.checks.push('Second native process entered profile recovery without a writer')

  for (const theme of ['Light', 'Dark']) {
    await navigate(page, 'Settings')
    await setTheme(page, theme)
    for (const route of routes) {
      await navigate(page, route)
      await checkFits(page)
      const name = `${theme.toLowerCase()}-${route.toLowerCase().replaceAll(' ', '-')}.png`
      await page.screenshot({ path: path.join(output, name) })
      report.routes.push({ theme, route, file: name })
    }
  }

  const cdp = await page.context().newCDPSession(page)
  for (const [width, height, scale] of [
    [1280, 720, 1], [1366, 768, 1], [1920, 1080, 1], [2560, 1440, 1],
    [1024, 576, 1.25], [853, 480, 1.5],
  ]) {
    await page.setViewportSize({ width, height })
    await cdp.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: scale, mobile: false })
    const viewport = await page.evaluate(() => ({ width: innerWidth, height: innerHeight, scale: devicePixelRatio }))
    assert(Math.abs(viewport.width - width) <= 1 && Math.abs(viewport.height - height) <= 1, 'effective WebView2 viewport')
    assert(Math.abs(viewport.scale - scale) < 0.001, 'effective WebView2 scale')
    for (const route of routes) {
      await navigate(page, route)
      await checkFits(page)
    }
    const name = `layout-${width}x${height}-scale-${scale}.png`
    const screenshot = await page.screenshot({ path: path.join(output, name), scale: 'css' })
    const pixels = { width: screenshot.readUInt32BE(16), height: screenshot.readUInt32BE(20) }
    assert(Math.abs(pixels.width - width) <= 1 && Math.abs(pixels.height - height) <= 1, 'screenshot dimensions')
    report.dimensions.push({ width, height, scale, viewport, pixels, file: name })
  }
  await cdp.detach()
  await page.setViewportSize({ width: 1280, height: 720 })

  await setTheme(page, 'System')
  const selectedSystemTheme = await page.evaluate(() => matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light')
  await expect(page.locator('html')).toHaveAttribute('data-theme', selectedSystemTheme)
  const system = page.getByRole('radio', { name: 'System', exact: true })
  await system.focus()
  await system.press('ArrowRight')
  await expect(page.getByRole('radio', { name: 'Light', exact: true })).toBeChecked()
  report.checks.push('Native keyboard focus and arrow selection update the theme')
  await setTheme(page, 'Dark')
  const exitCard = ffmpeg && await page.evaluate(() => {
    const canvas = document.createElement('canvas')
    canvas.width = 1280
    canvas.height = 720
    const context = canvas.getContext('2d')
    context.fillStyle = '#13161c'
    context.fillRect(0, 0, canvas.width, canvas.height)
    context.textAlign = 'center'
    context.fillStyle = '#e6eaf2'
    context.font = '24px Segoe UI, sans-serif'
    context.fillText('Pigeon closed cleanly', 640, 348)
    context.fillStyle = '#b1bbcc'
    context.font = '16px Segoe UI, sans-serif'
    context.fillText('Reopening the workspace', 640, 381)
    return canvas.toDataURL('image/jpeg', 0.8).split(',')[1]
  })
  await closeApp(app)
  if (exitCard) frames.push(...Array(8).fill(Buffer.from(exitCard, 'base64')))
  appForRestore = undefined
  report.checks.push('Closed original native process cleanly with dark preference persisted')

  app = await openApp()
  appForRestore = app
  await app.page.setViewportSize({ width: 1280, height: 720 })
  recording = Boolean(ffmpeg)
  const restartClip = captureFrames(app.page)
  try {
    await expect(app.page.getByRole('status')).toHaveText('Workspace ready')
    await expect(app.page.locator('html')).toHaveAttribute('data-theme', 'dark')
    await delay(1300)
    await navigate(app.page, 'Settings')
    await expect(app.page.getByRole('radio', { name: 'Dark' })).toBeChecked()
    await delay(1650)
  } finally {
    recording = false
    await restartClip
  }
  report.checks.push('Fresh Windows process loaded the saved dark preference through SQLite')
  await setTheme(app.page, originalTheme[0].toUpperCase() + originalTheme.slice(1))
  await closeApp(app)
  appForRestore = undefined

  assert.deepEqual(report.unexpectedRequests, [])
  assert.deepEqual(report.consoleErrors, [])
  if (ffmpeg && frames.length) {
    const movie = path.join(output, 'pigeon-native-workflow.webm')
    const source = path.join(browserProfiles, 'recording-input.mjpeg')
    await writeFile(source, Buffer.concat(frames))
    try {
      await run(ffmpeg, [
        '-y', '-loglevel', 'error', '-f', 'image2pipe', '-framerate', '5', '-vcodec', 'mjpeg', '-i', source,
        '-an', '-c:v', 'libvpx-vp9', '-pix_fmt', 'yuv420p', '-b:v', '1000k', movie,
      ], { windowsHide: true })
    } finally {
      await rm(source)
    }
    report.recording = { file: path.basename(movie), capturedFrames: frames.length }
  }
  console.log(`Native smoke passed. ${report.routes.length} route screenshots and ${report.dimensions.length} layout screenshots in ${output}`)
} finally {
  recording = false
  if (appForRestore && originalTheme && !appForRestore.page.isClosed()) {
    await appForRestore.page.evaluate(
      (theme) => window.__TAURI_INTERNALS__.invoke('set_theme', { theme }), originalTheme,
    ).catch(() => {})
  }
  for (const child of live) child.kill()
  await writeFile(path.join(output, 'report.json'), JSON.stringify(report, null, 2) + '\n')
}

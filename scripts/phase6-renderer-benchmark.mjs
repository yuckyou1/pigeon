import assert from 'node:assert/strict'
import { randomUUID, createHash } from 'node:crypto'
import { cp, mkdir, readFile, writeFile } from 'node:fs/promises'
import os from 'node:os'
import path from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { expect } from '@playwright/test'
import { controlledCertificate } from './controlled-mail.mjs'
import { native, navigate } from './studio-native-support.mjs'

const exe = path.resolve(process.argv[2] ?? 'src-tauri/target/release/pigeon.exe')
const out = path.resolve(process.argv[3] ?? 'test-results/phase-6-renderer')
await mkdir(out, { recursive: true })
const tls = await controlledCertificate(path.join(out, 'fixture-tls'))
const results = []

async function measure(page, action) {
  await page.evaluate(() => {
    const sample = window.pigeonFrames = { times: [], done: false }
    const frame = (value) => { sample.times.push(value); if (!sample.done) requestAnimationFrame(frame) }
    requestAnimationFrame(frame)
  })
  const start = performance.now()
  await action()
  const elapsedMs = performance.now() - start
  const sample = await page.evaluate(() => {
    const state = window.pigeonFrames
    state.done = true
    return { frames: state.times.length,
      maxFrameGapMs: Math.max(0, ...state.times.slice(1).map((value, index) => value-state.times[index])) }
  })
  return { elapsedMs, ...sample }
}

for (const count of [100, 1000, 10000, 50000]) {
  const root = path.join(os.tmpdir(), 'pigeon-delivery-' + randomUUID())
  await mkdir(root)
  await cp(tls.ca, path.join(root, 'smtp-fixture-ca.pem'))
  const now = Date.now()
  await writeFile(path.join(root, 'fixture-clock-ms.txt'), String(now))
  const initialized = await native(exe, out, root, undefined, true)
  await initialized.close()
  const db = new DatabaseSync(path.join(root, 'workspace.sqlite3'))
  try {
    db.prepare("WITH RECURSIVE items(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM items WHERE n<?) " +
      "INSERT INTO leads(id,email_key,manual_name,manual_organization,title,opportunity_key,stage_id,created_ms,updated_ms) " +
      "SELECT n,printf('synthetic-%06d@renderer.example.test',n),'Fixture contact','Synthetic school', " +
      "printf('School opportunity %06d',n),'synthetic',n%11+1,?,?+n FROM items").run(count,now,now)
    db.exec('PRAGMA wal_checkpoint(TRUNCATE)')
  } finally { db.close() }
  const app = await native(exe, out, root, undefined, true)
  try {
    const page = app.page
    await page.setViewportSize({ width: 1430, height: 870 })
    await page.bringToFront()
    const board = await measure(page, async () => {
      await navigate(page,'Leads')
      await expect(page.getByRole('region',{name:'New',exact:true})).toBeVisible()
      await expect(page.getByRole('region',{name:'New',exact:true}).locator('article').first()).toBeVisible()
    })
    const boardCards = await page.locator('.ops-card').count()
    assert(boardCards <= 165)
    const table = await measure(page, async () => {
      await page.getByRole('button',{name:'Table',exact:true}).click()
      await expect(page.getByRole('table').locator('tbody tr')).toHaveCount(40)
    })
    const search = await measure(page, async () => {
      await page.getByLabel('Find leads').fill('School opportunity 000001')
      await expect(page.getByRole('table').locator('tbody tr')).toHaveCount(1)
      await expect(page.getByRole('table').getByRole('link',{name:'School opportunity 000001'})).toBeVisible()
    })
    const move = await measure(page, async () => {
      await page.getByLabel('Stage for School opportunity 000001').selectOption({label:'Interested'})
      await expect(page.getByLabel('Stage for School opportunity 000001')).toHaveValue('4')
    })
    results.push({ leads:count, boardCards, tableRows:40, board, table, search, move })
    if (count === 50000) await page.screenshot({ path:path.join(out,'light-50000-leads-table.png') })
    console.log('PIGEON_RENDERER ' + JSON.stringify(results.at(-1)))
  } finally { await app.close() }
}

await writeFile(path.join(out,'renderer-benchmark.json'),JSON.stringify({
  measuredAt:new Date().toISOString(),
  executableSha256:createHash('sha256').update(await readFile(exe)).digest('hex'),
  platform:process.platform,
  results,
},null,2)+'\n')

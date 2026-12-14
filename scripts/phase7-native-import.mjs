import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'
import { cp, mkdir, readFile, writeFile } from 'node:fs/promises'
import os from 'node:os'
import path from 'node:path'
import { expect } from '@playwright/test'
import { controlledCertificate } from './controlled-mail.mjs'
import { invoke, native, navigate } from './studio-native-support.mjs'

const [exePath, output] = process.argv.slice(2)
const exe = path.resolve(exePath)
const out = path.resolve(output)
const profile = path.join(os.tmpdir(), 'pigeon-delivery-' + randomUUID())
await mkdir(profile)
const tls = await controlledCertificate(path.join(profile, 'tls'))
await cp(tls.ca, path.join(profile, 'smtp-fixture-ca.pem'))
await writeFile(path.join(profile, 'fixture-clock-ms.txt'), String(Date.now()))
await mkdir(out, { recursive: true })
const app = await native(exe, out, profile, undefined, true)
const { page } = app
const actor = 'registrar@phase7.example.test'
const suppressed = 'suppressed@phase7.example.test'
const csv = path.join(out, 'synthetic-contacts.csv')
const report = { sha256: createHash('sha256').update(await readFile(exe)).digest('hex'), csvImported: false }
try {
  await navigate(page, 'Contacts')
  await page.getByRole('button', { name: 'Do not contact', exact: true }).click()
  const registry = page.getByRole('dialog', { name: 'Do not contact' })
  await registry.getByLabel('Email address').fill(suppressed)
  await registry.getByLabel('Reason').fill('Synthetic operator opt-out')
  await registry.getByRole('button', { name: 'Add suppression' }).click()
  await expect(registry.getByText(suppressed, { exact: true })).toBeVisible()
  await registry.getByRole('button', { name: 'Done' }).click()
  await writeFile(csv, 'Email Address,School Name,First Name\r\n' + actor + ',Synthetic Academy,आशा\r\n'
    + actor.toUpperCase() + ',Synthetic Academy,आशा\r\n' + suppressed + ',Suppressed School,Fixture\r\n')
  await page.getByRole('button', { name: 'Import contacts' }).click()
  const importer = page.getByRole('dialog', { name: 'Import contacts' })
  console.log('PHASE7 native-open ' + csv)
  await importer.getByRole('button', { name: 'Choose file' }).click()
  await expect(importer.getByRole('button', { name: 'Read columns', exact: true })).toBeEnabled({ timeout: 240_000 })
  for (const name of ['Read columns', 'Preview rows', 'Import options', 'Review import', 'Confirm import']) {
    await importer.getByRole('button', { name, exact: true }).click()
  }
  await expect(importer.getByRole('button', { name: 'Done', exact: true })).toBeVisible()
  await page.screenshot({ path: path.join(out, 'native-csv-import-receipt.png') })
  await importer.getByRole('button', { name: 'Done', exact: true }).click()
  const { rows, total } = await invoke(page, 'contacts_list', { input: { search: '', offset: 0, limit: 50, sort: 'name' } })
  assert.equal(total, 1)
  assert.deepEqual(rows.map((row) => row.email), [actor])
  assert((await invoke(page, 'delivery_status')).suspended)
  report.csvImported = true
  report.sourceRows = 3
  report.committed = total
  report.deduplicated = 1
  report.suppressed = 1
  report.dispatchSuspended = true
} catch (error) {
  report.error = String(error)
  throw error
} finally {
  await writeFile(path.join(out, 'import-report.json'), JSON.stringify(report, null, 2) + '\n')
  await app.close()
}

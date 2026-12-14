import assert from 'node:assert/strict'
import { mkdir, readFile, writeFile } from 'node:fs/promises'
import path from 'node:path'
import { expect } from '@playwright/test'
import { invoke, native, navigate } from './studio-native-support.mjs'

const axeSource = await readFile(process.env.PIGEON_AXE_CORE, 'utf8')
const [binary, folder] = process.argv.slice(2)
const out = path.resolve(folder)
await mkdir(out, { recursive: true })
const app = await native(path.resolve(binary), out)
const { page } = app
const initial = await invoke(page, 'get_preferences')
const dispatch = await invoke(page, 'delivery_status')
assert.equal(dispatch.suspended, true)
const results = []
const keyboardTree = []
const names = ['Overview','Contacts','Campaigns','Sequences','Inbox','Templates','Leads','Email Accounts','Activity','Settings']
const cdp = await page.context().newCDPSession(page)
try {
  await page.setViewportSize({ width: 1280, height: 800 })
  const loaded = await cdp.send('Runtime.evaluate', { expression: axeSource })
  assert(!loaded.exceptionDetails, 'axe could not run in the test debugger context')
  const engine = await page.evaluate(() => window.axe.version)
  const audit = async (surface, theme) => {
    const scan = await page.evaluate(() => window.axe.run({
      runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'] },
      resultTypes: ['violations', 'incomplete', 'passes'],
    }))
    results.push({ surface, theme, engine, passedRules: scan.passes.length,
      incomplete: scan.incomplete.map(({ id }) => id), violations: scan.violations.map(({ id, impact, nodes }) => ({
        id, impact, targets: nodes.map(({ target }) => target),
      })) })
  }
  for (const theme of ['light', 'dark']) {
    await navigate(page, 'Settings')
    await page.getByRole('radio', { name: new RegExp(`^${theme}$`, 'i') }).click()
    await expect(page.locator('html')).toHaveAttribute('data-theme', theme)
    for (const route of names) {
      await navigate(page, route)
      await audit(route, theme)
    }
    await navigate(page, 'Contacts')
    const openImport = page.getByRole('button', { name: 'Import contacts' })
    await openImport.focus()
    await page.keyboard.press('Enter')
    const dialog = page.getByRole('dialog', { name: 'Import contacts' })
    await expect(dialog).toBeVisible()
    await expect(dialog.getByRole('button', { name: 'Close dialog' })).toBeFocused()
    await page.keyboard.press('Tab')
    await expect(dialog.getByRole('button', { name: 'Choose file' })).toBeFocused()
    const tree = await cdp.send('Accessibility.getFullAXTree')
    const controls = tree.nodes.filter(node => !node.ignored &&
      ((node.role?.value === 'dialog' && node.name?.value === 'Import contacts') ||
        (node.role?.value === 'button' && ['Close dialog', 'Choose file'].includes(node.name?.value))))
      .map(node => ({ role: node.role.value, name: node.name.value,
        focused: node.properties?.find(property => property.name === 'focused')?.value.value === true }))
    assert(controls.some(node => node.role === 'dialog'))
    assert(controls.some(node => node.name === 'Choose file' && node.focused))
    keyboardTree.push({ theme, controls })
    await audit('Import contacts dialog', theme)
    await page.screenshot({ path: path.join(out, `import-keyboard-${theme}.png`) })
    await page.keyboard.press('Escape')
    await expect(openImport).toBeFocused()
  }
} finally {
  await writeFile(path.join(out, 'axe-results.json'), JSON.stringify(results, null, 2) + '\n')
  await writeFile(path.join(out, 'keyboard-accessibility-tree.json'), JSON.stringify(keyboardTree, null, 2) + '\n')
  await cdp.detach()
  await invoke(page, 'set_theme', { theme: initial.theme }).catch(() => {})
  await app.close()
}
console.log(`Scanned ${results.length} native surfaces. Violations: ${results.reduce((count, entry) => count + entry.violations.length, 0)}.`)

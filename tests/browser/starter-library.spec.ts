import { expect, test } from '@playwright/test'
import type { TemplateDraft } from '../../src/studio/model'

test('a starter can be searched, previewed and copied as an editable template', async ({ page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(window, '__TAURI_INTERNALS__', {
      value: { invoke: (command: string, args: { input?: TemplateDraft }) => {
        switch (command) {
          case 'workspace_status': return Promise.resolve({ state: 'ready', appVersion: '0.2.0-beta.1', sqliteVersion: '3.54.1', schemaVersion: 10 })
          case 'get_preferences': return Promise.resolve({ theme: 'dark' })
          case 'delivery_status': return Promise.resolve({ suspended: true, workerFault: false })
          case 'templates_list': case 'signatures_list': return Promise.resolve([])
          case 'accounts_list': return Promise.resolve({ accounts: [] })
          case 'contacts_list': return Promise.resolve({ rows: [], total: 0 })
          case 'attachment_limits': return Promise.resolve({ fileBytes: 10485760, messageBytes: 20971520 })
          case 'studio_variables': return Promise.resolve([])
          case 'template_save': return Promise.resolve({ id: 1, revision: 1, archived: false, draft: args.input!, assets: [], versions: [] })
          case 'studio_preview': return Promise.resolve({ subject: 'Fixture', html: '', plain: '', signatureHtml: '', signaturePlain: '', issues: [] })
          default: return Promise.reject('invalid_input')
        }
      } },
    })
  })
  await page.goto('/#/templates')
  await page.getByRole('button', { name: 'Starter library' }).click()
  await page.getByRole('searchbox', { name: 'Search starter templates' }).fill('partnership')
  const preview = page.getByRole('region', { name: 'Starter preview' })
  await expect(preview).toContainText('A potential partnership')
  await preview.getByLabel('Composition style').selectOption('professional')
  await expect(preview.getByRole('heading', { name: 'Partnership inquiry' })).toBeVisible()
  await preview.getByRole('button', { name: 'Create editable copy' }).click()
  await expect(page.getByLabel('Template name')).toHaveValue('Partnership inquiry')
  await expect(page.getByRole('textbox', { name: 'Subject', exact: true })).toHaveValue(/A potential partnership/)
})

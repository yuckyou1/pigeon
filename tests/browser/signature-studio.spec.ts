import { expect, test } from '@playwright/test'

for (const theme of ['light', 'dark'] as const) {
  test(`Signature Studio saves a reusable brand and an account signature in ${theme}`, async ({ page }) => {
    await page.addInitScript((themeName) => {
      let profiles: unknown[] = []
      let signatures: unknown[] = []
      Object.defineProperty(window, '__TAURI_INTERNALS__', {
        value: { invoke: (command: string, args: { input?: { name?: string; signature?: object; design?: { brandId: number | null; preset: string } } }) => {
          switch (command) {
            case 'workspace_status': return Promise.resolve({ state: 'ready', appVersion: '0.2.0-beta.1', sqliteVersion: '3.54.1', schemaVersion: 10 })
            case 'get_preferences': return Promise.resolve({ theme: themeName })
            case 'delivery_status': return Promise.resolve({ suspended: true, workerFault: false })
            case 'accounts_list': return Promise.resolve({ accounts: [{ id: 1, displayName: 'Synthetic sender',
              senderEmail: 'studio@example.test', senderName: 'Example Person', defaultSender: true }] })
            case 'studio_variables': return Promise.resolve([])
            case 'contacts_list': return Promise.resolve({ rows: [], total: 0 })
            case 'brand_profiles_list': return Promise.resolve(profiles)
            case 'brand_profile_save': {
              const profile = { ...args.input, id: 1, revision: 1 }
              profiles = [profile]; return Promise.resolve(profile)
            }
            case 'signature_studio_list': return Promise.resolve(signatures)
            case 'signature_studio_preview': return Promise.resolve({ subject: '', plain: 'Signature preview', signaturePlain: 'Signature preview', issues: [],
              html: args.input?.design?.brandId === 1 ? '<p>Example Company</p>' : '<p>Signature preview</p>', signatureHtml: '' })
            case 'signature_studio_save': {
              if (args.input?.design?.brandId !== 1 || args.input.design.preset !== 'modern') return Promise.reject('invalid_input')
              const record = { signature: { ...args.input.signature, id: 4, revision: 1 }, design: args.input.design }
              signatures = [record]; return Promise.resolve(record)
            }
            default: return Promise.reject('invalid_input')
          }
        } },
      })
    }, theme)
    await page.goto('/#/settings?view=branding')
    await page.getByRole('button', { name: 'New profile' }).click()
    await page.getByLabel('Profile name').fill('Example brand')
    await page.getByLabel('Company name').fill('Example Company')
    await expect(page.getByRole('complementary', { name: 'Brand profile preview' })).toContainText('Example Company')
    await page.getByRole('button', { name: 'Save profile' }).click()
    await expect(page.getByRole('button', { name: 'Example brand', exact: true })).toBeVisible()
    await page.getByRole('navigation', { name: 'Settings sections' }).getByRole('link', { name: 'Signature Studio' }).click()
    await page.getByRole('button', { name: 'New signature' }).click()
    await page.getByLabel('Signature name').fill('Personal sign-off')
    await page.getByLabel('Signature preset').selectOption('modern')
    await page.getByLabel('Brand profile').selectOption({ label: 'Example brand' })
    await page.getByLabel('Default for this sender').check()
    const preview = page.frameLocator('iframe[title="Signature preview HTML"]')
    await expect(preview.getByText('Example Company')).toBeVisible()
    await page.getByRole('button', { name: 'Save signature' }).click()
    await expect(page.getByRole('row', { name: /Personal sign-off.*Account default/ })).toBeVisible()
    await page.getByRole('button', { name: 'Personal sign-off', exact: true }).click()
    await expect(page.getByLabel('Brand profile')).toHaveValue('1')
    await expect(page.getByLabel('Signature preset')).toHaveValue('modern')
  })
}

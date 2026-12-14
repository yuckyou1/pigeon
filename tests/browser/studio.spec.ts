import { expect, test, type Page } from '@playwright/test'
import type { TemplateDraft, TemplateRecord } from '../../src/studio/model'

async function installStudioFixture(page: Page) {
  await page.addInitScript(() => {
    let current: TemplateRecord | undefined
    const imageDigest = 'a'.repeat(64)
    const image = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII='
    Object.defineProperty(window, '__TAURI_INTERNALS__', {
      value: { invoke: (command: string, args: { input?: TemplateDraft; source?: TemplateDraft['source'] }) => {
        switch (command) {
          case 'workspace_status': return Promise.resolve({ state: 'ready', appVersion: '0.1.0-dev', sqliteVersion: '3.54.1', schemaVersion: 5 })
          case 'get_preferences': return Promise.resolve({ theme: 'light' })
          case 'delivery_status': return Promise.resolve({ suspended: true, workerFault: false })
          case 'templates_list': return Promise.resolve(current ? [{ id: current.id, name: current.draft.name,
            category: current.draft.category, tags: current.draft.tags, archived: current.archived, revision: current.revision,
            latestVersion: null, latestVersionId: null, updatedAtMs: 1000 }] : [])
          case 'template_detail': return Promise.resolve(current)
          case 'signatures_list': return Promise.resolve([])
          case 'brand_profiles_list': return Promise.resolve([{ id: 1, name: 'Synthetic studio', details: {
            fields: { company: 'Synthetic studio', tagline: 'Made for testing', website: 'https://example.test' },
            accent: '#334d9e', secondary: '#505a6b', logo: { digest: imageDigest, alt: 'Synthetic logo', width: 1, height: 1 },
          } }])
          case 'attachment_inline_preview': return Promise.resolve(image)
          case 'accounts_list': return Promise.resolve({ accounts: [] })
          case 'contacts_list': return Promise.resolve({ rows: [], total: 0 })
          case 'attachment_limits': return Promise.resolve({ fileBytes: 10485760, messageBytes: 20971520 })
          case 'studio_variables': return Promise.resolve([{ key: 'organization', label: 'Organization', description: 'Recipient school' }])
          case 'template_save':
            current = { id: 1, revision: (current?.revision ?? 0) + 1, archived: false, draft: args.input!, assets: [], versions: current?.versions ?? [] }
            return Promise.resolve(current)
          case 'template_create_version':
            current = { ...current!, versions: [{ id: 1, version: 1, createdAtMs: 1000 }] }
            return Promise.resolve(current)
          case 'studio_preview': return Promise.resolve({
            subject: 'Synthetic proposal', html: '<p>Preview body</p><img src="https://tracking.example.test/pixel"><script>parent.postMessage("unsafe","*")</script>'
              + (JSON.stringify(args.source ?? {}).includes(imageDigest) ? `<img alt="Synthetic logo" src="cid:pigeon-${imageDigest}@inline.pigeon">` : ''),
            plain: 'Preview body', signatureHtml: '', signaturePlain: '', issues: [],
          })
          default: return Promise.reject('invalid_input')
        }
      } },
    })
    window.addEventListener('message', (event) => {
      if (event.data === 'unsafe') document.documentElement.dataset.previewRan = 'true'
    })
  })
}

test('template tools insert variables, save an immutable version, and isolate the HTML preview', async ({ page }) => {
  test.setTimeout(90_000)
  const external: string[] = []
  await page.route('https://tracking.example.test/**', (route) => {
    external.push(route.request().url())
    return route.abort()
  })
  await installStudioFixture(page)
  await page.goto('/#/templates', { waitUntil: 'domcontentloaded' })
  await page.getByRole('button', { name: 'New template' }).click()
  await page.getByLabel('Template name').fill('Proposal library test')
  await page.getByRole('textbox', { name: 'Subject', exact: true }).fill('Synthetic proposal')
  await page.getByRole('textbox', { name: 'Rich-text body' }).fill('Greetings ')
  await page.getByText('Insert variable', { exact: true }).click()
  await page.getByLabel('Search variables').fill('organization')
  await page.getByLabel('Fallback for this insertion').fill('School office')
  await page.getByRole('button', { name: /Organization Recipient school/ }).click()
  await expect(page.locator('.studio-document .studio-variable')).toHaveText('{{organization | default: "School office"}}')
  await page.getByRole('button', { name: 'Create version' }).click()
  await expect(page.getByText('Version 1 saved.')).toBeVisible()
  const iframe = page.locator('iframe[title="Message preview HTML"]')
  await expect(iframe).toHaveAttribute('sandbox', '')
  await expect(iframe.contentFrame().getByText('Preview body')).toBeVisible()
  await expect(page.locator('html')).not.toHaveAttribute('data-preview-ran', 'true')
  expect(external).toEqual([])
  await page.getByRole('button', { name: 'Plain text', exact: true }).click()
  await expect(page.locator('.studio-plain')).toHaveText('Preview body')
})

test('professional layout tools and sanitized HTML source save as an editable draft', async ({ page }) => {
  test.setTimeout(90_000)
  await installStudioFixture(page)
  await page.goto('/#/templates', { waitUntil: 'domcontentloaded' })
  await page.getByRole('button', { name: 'New template' }).click()
  await page.getByLabel('Template name').fill('Professional source example')
  await page.getByLabel('Composition style').selectOption('professional')
  await expect(page.getByRole('button', { name: 'Strikethrough', exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Insert layout' }).click()
  await expect(page.locator('.studio-document h2')).toHaveText(['Overview', 'Next steps'])
  const composer = page.getByRole('region', { name: 'Compose template' })
  await composer.getByRole('button', { name: 'HTML source', exact: true }).click()
  await composer.getByRole('textbox', { name: 'HTML source', exact: true }).fill(
    '<h1>नमस्ते &amp; hello</h1><p style="text-align:right"><span style="font-family:Georgia;font-size:18px;color:#334d9e">Agenda</span><s>Previous</s></p>' +
    '<style>h1 { display:none }</style><img src="https://tracking.example.test/clipboard"><a href="https://example.test/agenda">Read agenda</a>',
  )
  await composer.getByRole('button', { name: 'Apply HTML' }).click()
  await expect(page.locator('.studio-document h1')).toHaveText('नमस्ते & hello')
  await expect(page.locator('.studio-document s')).toHaveText('Previous')
  await expect(page.locator('.studio-document span').filter({ hasText: 'Agenda' })).toHaveCSS('font-size', '18px')
  await expect(page.locator('.studio-document img, .studio-document style')).toHaveCount(0)
  await expect(page.getByRole('link', { name: 'Read agenda' })).toHaveAttribute('href', 'https://example.test/agenda')
  await page.getByRole('button', { name: 'Template library' }).click()
  await page.getByRole('button', { name: 'Professional source example' }).click()
  await expect(page.locator('.studio-document h1')).toHaveText('नमस्ते & hello')
  await page.getByRole('button', { name: 'Mobile', exact: true }).click()
  await expect(page.locator('.studio-preview-viewport')).toHaveAttribute('data-width', 'mobile')
})

test('a branded layout snapshots local image references and displays its CID preview', async ({ page }) => {
  test.setTimeout(90_000)
  await installStudioFixture(page)
  await page.route('https://tracking.example.test/**', (route) => route.abort())
  await page.goto('/#/templates', { waitUntil: 'domcontentloaded' })
  await page.getByRole('button', { name: 'New template' }).click()
  await page.getByLabel('Composition style').selectOption('branded')
  await page.getByLabel('Brand profile').selectOption({ label: 'Synthetic studio' })
  await page.getByRole('button', { name: 'Insert layout' }).click()
  await expect(page.locator('.studio-document table h2')).toHaveText('Synthetic studio')
  await expect(page.locator('.studio-document img[alt="Synthetic logo"]')).toBeVisible()
  await expect(page.getByRole('region', { name: 'Attachments' })).toContainText('Inline image')
  await expect(page.locator('iframe[title="Message preview HTML"]').contentFrame().getByRole('img', { name: 'Synthetic logo' }))
    .toHaveAttribute('src', /^data:image\/png;base64,/)
})

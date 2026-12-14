import { expect, test, type Page } from '@playwright/test'
import type { StorageReason } from '../../src/ipc'

const routes = [
  'Overview', 'Contacts', 'Campaigns', 'Sequences', 'Inbox',
  'Templates', 'Leads', 'Email Accounts', 'Activity', 'Settings',
]

async function fixture(page: Page, reason?: StorageReason, simulateAccount = false) {
  await page.addInitScript(({ blocked, simulateAccount }) => {
    type FixtureEndpoint = { host: string; port: number; security: string; username: string; health: string; hasCredential: boolean; capabilities: string[] }
    let account: { smtp: FixtureEndpoint; imap: FixtureEndpoint; [key: string]: unknown } | undefined
    // Installed only by Playwright. The packaged webview always uses native IPC.
    Object.defineProperty(window, '__TAURI_INTERNALS__', {
      value: {
        invoke: (command: string, args?: Record<string, unknown>) => {
          const version = { appVersion: '0.1.0-dev', sqliteVersion: '3.54.1' }
          if (command === 'workspace_status') {
            return Promise.resolve(blocked
              ? { ...version, state: 'blocked', reason: blocked }
              : { ...version, state: 'ready', schemaVersion: 1 })
          }
          if (command === 'get_preferences') {
            return Promise.resolve({ theme: sessionStorage.getItem('fixture-theme') ?? 'system' })
          }
          if (command === 'contact_catalog') return Promise.resolve({ lists: [], tags: [], fields: [] })
          if (command === 'contacts_list') return Promise.resolve({ rows: [], total: 0 })
          if (command === 'accounts_list') return Promise.resolve({ accounts: account ? [account] : [], cleanupPending: 0 })
          if (command === 'account_save' && simulateAccount) {
            const { smtpPassword, imapPassword, smtp, imap, ...input } = args!.input as Record<string, unknown>
            const endpoint = (settings: unknown, hasCredential: boolean) => ({
              ...(settings as FixtureEndpoint), health: 'configured', hasCredential, capabilities: [],
            })
            account = { ...input, id: 1, revision: 1, defaultSender: true,
              smtp: endpoint(smtp, Boolean(smtpPassword)), imap: endpoint(imap, Boolean(imapPassword)) }
            document.documentElement.dataset.sharedCredential = String(Boolean(smtpPassword) && smtpPassword === imapPassword)
            return Promise.resolve(1)
          }
          if (command === 'account_verify' && account && (args?.protocol === 'smtp' || args?.protocol === 'imap')) {
            account[args.protocol].health = 'verified'
            return Promise.resolve(account[args.protocol])
          }
          if (['templates_list', 'campaigns_list', 'studio_variables', 'signatures_list', 'sequences_list'].includes(command)) return Promise.resolve([])
          if (command === 'attachment_limits') return Promise.resolve({ fileBytes: 10485760, messageBytes: 20971520 })
          if (command === 'delivery_status') return Promise.resolve({ suspended: true, workerFault: false })
          if (command === 'operational_events') return Promise.resolve([])
          if (command === 'set_theme' && args) {
            sessionStorage.setItem('fixture-theme', String(args.theme))
            return Promise.resolve({ theme: args.theme })
          }
          return Promise.reject(new Error('Unexpected fixture command'))
        },
      },
    })
  }, { blocked: reason, simulateAccount })
}

for (const viewport of [
  { width: 1280, height: 720 }, { width: 1366, height: 768 },
  { width: 1920, height: 1080 }, { width: 2560, height: 1440 },
  { width: 1024, height: 576 }, { width: 853, height: 480 },
]) {
  test(`all ten views fit ${viewport.width} × ${viewport.height}`, async ({ page }) => {
    test.setTimeout(60_000)
    await page.setViewportSize(viewport)
    await fixture(page)
    const errors: Error[] = []
    page.on('pageerror', (error) => errors.push(error))
    await page.goto('/')
    await expect(page.getByRole('status')).toHaveText('Workspace ready')
    const navigation = page.getByRole('navigation', { name: 'Primary navigation' })
    for (const name of routes) {
      const link = navigation.getByRole('link', { name, exact: true })
      await link.click()
      await expect(link).toHaveAttribute('aria-current', 'page')
      await expect(page.getByRole('heading', { level: 1, name, exact: true })).toBeVisible()
      expect(await page.evaluate(() => {
        const area = document.querySelector('main')!
        return Math.max(document.documentElement.scrollWidth - innerWidth, area.scrollWidth - area.clientWidth)
      })).toBeLessThanOrEqual(1)
    }
    expect(errors).toEqual([])
  })
}

test('keyboard opens navigation and activates a theme', async ({ page }) => {
  await fixture(page)
  await page.goto('/')
  await page.keyboard.press('Tab')
  await expect(page.getByRole('link', { name: 'Skip to content' })).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(page.getByRole('heading', { level: 1 })).toBeFocused()
  const nav = page.getByRole('navigation', { name: 'Primary navigation' })
  const settings = nav.getByRole('link', { name: 'Settings' })
  await settings.focus()
  await page.keyboard.press('Enter')
  await expect(page.getByRole('heading', { level: 1, name: 'Settings' })).toBeFocused()
  await page.getByRole('radio', { name: 'System' }).focus()
  await page.keyboard.press('ArrowRight')
  await expect(page.getByRole('radio', { name: 'Light' })).toBeChecked()
  await page.getByRole('button', { name: 'Collapse sidebar' }).click()
  await expect(nav.getByRole('link')).toHaveCount(10)
  await expect(page.getByRole('button', { name: 'Expand sidebar' })).toBeVisible()
})

test('native dialog semantics keep keyboard focus inside and return it on cancel', async ({ page }) => {
  await fixture(page)
  await page.goto('/#/contacts')
  const opener = page.getByRole('button', { name: 'Import contacts' })
  await opener.focus()
  await page.keyboard.press('Enter')
  const dialog = page.getByRole('dialog', { name: 'Import contacts' })
  await expect(dialog).toBeVisible()
  await expect(dialog.getByRole('button', { name: 'Close dialog' })).toBeFocused()
  await page.keyboard.press('Tab')
  await expect(dialog.getByRole('button', { name: 'Choose file' })).toBeFocused()
  await page.keyboard.press('Shift+Tab')
  await expect(dialog.getByRole('button', { name: 'Close dialog' })).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(dialog).toHaveCount(0)
  await expect(opener).toBeFocused()
})

test('appearance follows the system and persists through fixture reloads', async ({ page }) => {
  await fixture(page)
  await page.goto('/#/settings')
  const root = page.locator('html')
  await expect(page.getByRole('radio', { name: 'System' })).toBeChecked()
  await page.emulateMedia({ colorScheme: 'dark' })
  await expect(root).toHaveAttribute('data-theme', 'dark')
  await page.getByRole('radio', { name: 'Light' }).click()
  await expect(root).toHaveAttribute('data-theme', 'light')
  await page.reload()
  await expect(page.getByRole('radio', { name: 'Light' })).toBeChecked()
  await page.getByRole('radio', { name: 'Dark' }).click()
  await expect(root).toHaveAttribute('data-theme', 'dark')
})

test('blocked startup explains recovery and disables writes', async ({ page }) => {
  await fixture(page, 'database_corrupt')
  await page.goto('/')
  await expect(page.getByRole('alert')).toContainText('Workspace database is damaged')
  await page.getByRole('navigation').getByRole('link', { name: 'Settings' }).click()
  await expect(page.getByRole('radio', { name: 'Dark' })).toBeDisabled()
  await expect(page.getByRole('alert')).toContainText('Keep a copy')
})

test('first campaign setup can be skipped, resumed and used without locking the workspace', async ({ page }) => {
  await fixture(page)
  await page.goto('/')
  await page.getByRole('button', { name: 'Skip setup' }).click()
  await page.reload()
  await expect(page.getByRole('heading', { name: 'Welcome to Pigeon' })).toHaveCount(0)
  await page.getByRole('navigation').getByRole('link', { name: 'Settings' }).click()
  await page.getByRole('link', { name: 'Open first campaign setup' }).click()
  await expect(page.getByText('0 of 7 setup steps complete')).toBeVisible()
  await expect(page.getByRole('link', { name: 'Open Signature Studio' })).toHaveAttribute('href', '#/settings?view=signature-studio')
  await expect(page.getByRole('link', { name: 'Open Branding' })).toHaveAttribute('href', '#/settings?view=branding')
  await page.getByRole('button', { name: 'Mark understand local storage reviewed' }).click()
  await expect(page.getByText('1 of 7 setup steps complete')).toBeVisible()
  await page.getByRole('link', { name: 'Import contacts', exact: true }).click()
  await expect(page.getByRole('dialog', { name: 'Import contacts' })).toBeVisible()
  await page.keyboard.press('Escape')
  await page.getByRole('navigation').getByRole('link', { name: 'Overview' }).click()
  await expect(page.getByRole('heading', { name: 'First campaign setup' })).toBeVisible()
  await expect(page.getByText('1 of 7 setup steps complete')).toBeVisible()
})

test('Gmail setup uses provider defaults and waits for an explicit connection test', async ({ page }) => {
  await fixture(page, undefined, true)
  await page.goto('/#/email-accounts')
  await page.getByRole('button', { name: 'Add account' }).click()
  const dialog = page.getByRole('dialog', { name: 'Add email account' })
  await dialog.getByRole('radio', { name: /Google Workspace/ }).check()
  await expect(dialog.getByText(/OAuth-only accounts are unsupported/)).toBeVisible()
  await dialog.getByRole('radio', { name: /Gmail \(personal\)/ }).check()
  await dialog.getByRole('button', { name: 'Configure account' }).click()
  await expect(dialog.getByLabel('SMTP hostname')).toBeHidden()
  await dialog.getByLabel('Account name').fill('Demo Mailbox')
  await dialog.getByLabel('Sender email').fill('pilot@example.test')
  await dialog.getByRole('button', { name: 'Continue to credentials' }).click()
  await expect(dialog.getByText(/2-Step Verification/)).toBeVisible()
  await dialog.getByLabel('Google app password').fill('a'.repeat(16))
  await dialog.getByRole('button', { name: 'Save account' }).click()
  await expect(dialog).toHaveCount(0)
  await expect(page.locator('html')).toHaveAttribute('data-shared-credential', 'true')
  await expect(page.getByText('smtp.gmail.com:587', { exact: false })).toBeVisible()
  await expect(page.getByText('imap.gmail.com:993', { exact: false })).toBeVisible()
  await expect(page.getByText('Configured', { exact: true })).toHaveCount(2)
  await page.getByRole('button', { name: 'Test both connections' }).click()
  await expect(page.getByText('Verified', { exact: true })).toHaveCount(2)
})

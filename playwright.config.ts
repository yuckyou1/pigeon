import { defineConfig, devices } from '@playwright/test'

const port = Number(process.env.PIGEON_BROWSER_TEST_PORT ?? 1421)
const baseURL = `http://127.0.0.1:${port}`
const useDist = process.env.PIGEON_BROWSER_USE_DIST === '1'

export default defineConfig({
  testDir: './tests/browser',
  outputDir: './test-results/playwright',
  reporter: 'list',
  use: {
    ...devices['Desktop Chrome'],
    baseURL,
    colorScheme: 'light',
    trace: 'retain-on-failure',
  },
  globalSetup: useDist ? './tests/browser-dist-setup.ts' : undefined,
  webServer: useDist ? undefined : {
    command: `node node_modules/vite/bin/vite.js --port ${port} --bypass-lock`,
    url: baseURL,
    reuseExistingServer: false,
  },
})

import type { FullConfig } from '@playwright/test'
import { preview } from 'vite'

export default async function setup(config: FullConfig) {
  const baseURL = config.projects[0]?.use.baseURL
  if (!baseURL) throw new Error('The browser test needs a loopback base URL.')
  const server = await preview({
    configFile: false,
    preview: { host: '127.0.0.1', port: Number(new URL(baseURL).port), strictPort: true },
  })
  return async () => {
    const closed = server.close()
    if ('closeAllConnections' in server.httpServer) server.httpServer.closeAllConnections()
    await closed
  }
}

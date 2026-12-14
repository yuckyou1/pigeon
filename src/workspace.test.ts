import { describe, expect, it } from 'vitest'
import { effectiveTheme } from './workspace'
import { routeFromHash } from './routes'

describe('route resolution', () => {
  it.each([
    ['', 'overview'], ['#/contacts', 'contacts'], ['#/email-accounts', 'email-accounts'],
    ['#/not-a-page', 'overview'], ['#/settings', 'settings'],
  ] as const)('resolves %s to %s', (hash, route) => {
    expect(routeFromHash(hash)).toBe(route)
  })
})

describe('theme resolution', () => {
  it.each([
    ['system', true, 'dark'], ['system', false, 'light'],
    ['light', true, 'light'], ['dark', false, 'dark'],
  ] as const)('resolves %s with system dark=%s to %s', (theme, systemDark, resolved) => {
    expect(effectiveTheme(theme, systemDark)).toBe(resolved)
  })
})

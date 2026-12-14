import { useEffect, useRef, useState } from 'react'
import { workspaceApi, type StorageReason, type Theme, type WorkspaceStatus } from './ipc'

export const recovery: Record<StorageReason | 'ipc_unavailable', [string, string]> = {
  profile_in_use: ['Workspace is already open', 'Close the other Pigeon window, then reopen this one.'],
  storage_unavailable: ['Workspace storage is unavailable', 'Check free disk space and write access to your app data folder, then reopen Pigeon.'],
  storage_busy: ['Workspace storage is busy', 'Close any tools using the database, then reopen Pigeon.'],
  database_corrupt: ['Workspace database is damaged', 'Keep a copy of the database and its sidecar files. Contact the workspace owner or maintainer before restoring data.'],
  future_schema: ['This workspace needs a newer Pigeon', 'Open it in the app version that last updated the workspace.'],
  schema_mismatch: ['Workspace schema could not be verified', 'Keep a copy of your app data and contact the maintainer before attempting recovery.'],
  migration_failed: ['Workspace update failed', 'Check disk space. Keep a copy of your app data and contact the maintainer before retrying the update.'],
  storage_failure: ['Workspace storage returned an error', 'Reopen Pigeon. If the problem persists, keep a copy of your app data and contact the maintainer.'],
  ipc_unavailable: ['Pigeon could not reach local storage', 'Open the installed Pigeon desktop app or restart the current window.'],
}

export function effectiveTheme(theme: Theme, systemIsDark: boolean): 'light' | 'dark' {
  return theme === 'system' ? (systemIsDark ? 'dark' : 'light') : theme
}

type Loading = { state: 'loading' }
type Failed = { state: 'blocked'; reason: StorageReason | 'ipc_unavailable'; appVersion?: string; sqliteVersion?: string }
export type Health = Loading | Failed | Extract<WorkspaceStatus, { state: 'ready' }>

export function useWorkspace() {
  const [health, setHealth] = useState<Health>({ state: 'loading' })
  const [theme, setTheme] = useState<Theme>('system')
  const [saving, setSaving] = useState(false)
  const [saveFailed, setSaveFailed] = useState(false)
  const pending = useRef(false)

  useEffect(() => {
    let active = true
    async function load() {
      let status: WorkspaceStatus | undefined
      try {
        status = await workspaceApi.status()
        if (!active) return
        if (status.state === 'ready') {
          const preferences = await workspaceApi.preferences()
          if (!active) return
          setTheme(preferences.theme)
        }
        setHealth(status)
      } catch {
        if (active) {
          setHealth({
            state: 'blocked',
            reason: status ? 'storage_failure' : 'ipc_unavailable',
            appVersion: status?.appVersion,
            sqliteVersion: status?.sqliteVersion,
          })
        }
      }
    }
    void load()
    return () => { active = false }
  }, [])

  useEffect(() => {
    const system = window.matchMedia('(prefers-color-scheme: dark)')
    function apply() {
      document.documentElement.dataset.theme = effectiveTheme(theme, system.matches)
    }
    apply()
    system.addEventListener('change', apply)
    return () => { system.removeEventListener('change', apply) }
  }, [theme])

  async function changeTheme(nextTheme: Theme) {
    if (health.state !== 'ready' || theme === nextTheme || pending.current) return
    pending.current = true
    setSaving(true)
    setSaveFailed(false)
    try {
      const preferences = await workspaceApi.setTheme(nextTheme)
      setTheme(preferences.theme)
    } catch {
      setSaveFailed(true)
    } finally {
      pending.current = false
      setSaving(false)
    }
  }

  return { health, theme, saving, saveFailed, changeTheme }
}

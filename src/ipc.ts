import { invoke } from '@tauri-apps/api/core'

export type Theme = 'system' | 'light' | 'dark'
export type Preferences = { theme: Theme }
export type StorageReason =
  | 'profile_in_use'
  | 'storage_unavailable'
  | 'storage_busy'
  | 'database_corrupt'
  | 'future_schema'
  | 'schema_mismatch'
  | 'migration_failed'
  | 'storage_failure'

type VersionInfo = { appVersion: string; sqliteVersion: string }
export type WorkspaceStatus = VersionInfo & (
  | { state: 'ready'; schemaVersion: number }
  | { state: 'blocked'; reason: StorageReason }
)

export const workspaceApi = {
  status: () => invoke<WorkspaceStatus>('workspace_status'),
  preferences: () => invoke<Preferences>('get_preferences'),
  setTheme: (theme: Theme) => invoke<Preferences>('set_theme', { theme }),
}

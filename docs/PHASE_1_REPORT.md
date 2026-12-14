# Pigeon Phase 1 execution report

**Build** `0.1.0-dev` · Windows x64 · 2026-12-10

## Environment and compatibility

The original MIT license and root commit `77b8ce36eef033c15770e498262a70fb77aaf278` were verified. Both local `main` and `origin/main` point to that commit. The Phase 0 documents remain available. The Phase 1 changes are local working-tree files.

| Component | Verified in the build |
| --- | --- |
| Windows | x64, build `26300`, Evergreen WebView2 `158.0.4370.61` |
| Microsoft toolchain | Visual Studio Build Tools `17.14.37930.15`, MSVC `14.44.35207`, Windows SDK `10.0.26100.0`. Installed the official workload with owner approval. |
| Rust | `rustc` and Cargo `1.100.1`, target `x86_64-pc-windows-msvc`. Installed under this project's ignored `.tooling` directory with no global PATH edit. |
| JavaScript tools | Existing Node `22.14.0` and pnpm `10.5.0` passed the frozen install and build. The hosted workflow pins the Node `22.24.0` patch. |
| Application | Tauri runtime, API and CLI `2.13.0`, Tauri build `2.8.0`, window-state `2.5.1`, `rusqlite 0.43.0`, and bundled SQLite `3.54.1`. |
| Renderer | React `19.3.1`, TypeScript `5.9.3`, Vite `8.4.2`, Tailwind `4.3.5`, Radix Radio Group `1.5.4`, and Lucide `1.89.0`. |
| Verification | ESLint `10.16.0`, Vitest `5.1.2`, Playwright `1.65.2`. |

Phase 0 treated dependency publication as provisional. Phase 1 verified the npm and crates.io metadata and locked the compiled graphs. TypeScript `5.9.3` satisfies the selected TypeScript ESLint parser range. The verified Node and pnpm installations were sufficient. [Development setup](DEVELOPMENT.md) · [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/)

## Implementation

- `src/` contains the React shell, all ten routes, the original light and dark wordmark, truthful empty states, appearance controls, typed IPC, and workspace recovery views. Windows supplies the accessible title bar and window controls. A Rust-side Tauri plugin persists size and maximize state.
- `src-tauri/src/` separates startup, SQLite infrastructure, and command handlers. `migrations/0001_workspace.sql` creates only `schema_migrations` and the singleton `workspace_preferences`. Version `1` was applied once. Startup checks SQLite integrity and migration history, opens the OS data directory under an exclusive profile lock, and enables SQLite WAL, foreign keys, a bounded busy timeout, and full durability. Existing databases with invalid, future or corrupt schemas are retained for recovery.
- The main packaged webview can call `workspace_status`, `get_preferences`, and `set_theme`. The manifest and capability explicitly scope those commands. CSP restricts resources to the bundled app and the local IPC endpoint. The desktop shell does not grant filesystem, shell, HTTP, credentials, or general window-management permissions to the renderer.
- `brand/` and `src-tauri/icons/` contain the original vector identity and desktop icon assets. `tests/`, Rust tests and `scripts/native-smoke.mjs` cover browser fixtures, storage, IPC and the production executable. The root README, contribution guide, security policy, changelog, ignore rules, lockfiles, and read-only Windows CI workflow are ready for review.

## Build and verification results

The production executable is `src-tauri/target/release/pigeon.exe`. Build with `pnpm tauri build --no-bundle` and launch with `& .\src-tauri\target\release\pigeon.exe`. Development uses `pnpm tauri dev`. The build is a local unsigned executable. No installer was generated. The executable used for the final native smoke has SHA-256 `129f3107478f5e5edd80d02ba54c9255577792389c600d1b9ac092a567656c0d`. [Commands and prerequisites](DEVELOPMENT.md)

| Check | Result |
| --- | --- |
| TypeScript, ESLint, Rust formatting and Clippy | Passed. |
| Vitest | 9 passed. |
| Playwright Chromium | 9 passed, including all ten routes at six viewport sizes, keyboard focus, theme behavior and a blocked startup. |
| Rust tests | 14 passed, including 7 SQLite integration tests. Covered initialization, preferences, corrupt and future schemas, migration checksum drift, rollback, contention, abrupt process exit and an unavailable profile. |
| IPC | The packaged app rejected an invalid theme and denied native window and window-state commands. A Tauri runtime test verified the authorized origin/window and rejection from an unprivileged webview and a remote origin. |
| Native app | Opened the release Windows app in WebView2 with external renderer network access blocked. Verified navigation, all three theme modes, a second process blocked by the profile lock, clean exit and dark-theme persistence into a new process. Manual Windows inspection confirmed the native caption controls, maximize and restore at the host's 125% scaling. |
| Security and repository | npm audit reported no known vulnerabilities. A worktree credential-signature and sensitive-filename scan found no matches. Ignore checks covered local SQLite, mail, contacts, logs, proposals and test evidence. `LICENSE` matches the original blob. No Git push or release occurred. |

## Local review artifacts

Review evidence is under `test-results/phase-1-native/`, outside Git. `report.json` indexes all 20 route screenshots and six native WebView2 layout captures. It records observed viewport and output dimensions. The four requested sizes were exercised at 100% in the render tests. The physical host was at 125%. The 100% and 150% layout views use WebView2 emulation. `windows-caption-maximized.png` and `windows-caption-restored.png` show the actual Windows frame. `pigeon-native-workflow.webm` shows launch, navigation, appearance changes and the restarted app, with a caption marking the confirmed process exit between clips.

The GitHub Actions definition was reviewed locally. Hosted CI requires the owner-approved publication of the changes. Installer, release signing, live mail, account setup, and outreach workflows remain outside this foundation.

## Proposed Phase 2

1. Add forward migrations for contacts, lists, tags, typed custom fields, source records, and global suppressions. Test upgrades with existing Phase 1 profiles, validation, pagination and bulk updates.
2. Add a native file picker and bounded CSV/XLSX import with column mapping, preview, duplicate handling and safe row-level error export. Use synthetic malformed and suppressed records in tests.
3. Add multiple generic account configurations and Windows Credential Manager storage behind narrow Rust commands. Test TLS and authentication with controlled local fixtures, including unavailable and replaced credential slots.
4. Verify persisted contact and account state in the native app, secure handling of imports and credentials, and suppression across reimports. Leave message submission and automated follow-ups for their planned phases.

[Roadmap](ROADMAP.md) · [Acceptance criteria](ACCEPTANCE_CRITERIA.md)

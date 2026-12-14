# Architecture

Status: proposed in Phase 0 · Research snapshot: 2026-12-10

See [Development setup](DEVELOPMENT.md) for the Phase 1 toolchain and implemented shell. The dependency baseline and later module designs below record Phase 0 research.

## Repository and development environment

The upstream Git root contains the original MIT license. Preserve the root commit and license when preparing the first public code branch. [GitHub root commit](https://github.com/yuckyou1/pigeon/commit/77b8ce36eef033c15770e498262a70fb77aaf278)

| Check | Observed on this host |
| --- | --- |
| Windows | x64, build `26300`, display version `26H2`. |
| Git, Node, package tools | Git `2.45.1.windows.1`, Node `22.14.0`, npm `11.1.0`, pnpm `10.5.0`, Corepack `0.31.0`. |
| Rust | `rustc`, `cargo`, and `rustup` absent from PATH. Standard user Rust toolchain locations were also absent. |
| WebView2 | Evergreen runtime detected in the registry and application directory at `158.0.4370.61`. Application startup remains untested. |
| C++ and SDK | Visual Studio directories exist, but `vswhere`, `cl`, `MSBuild`, and a usable Windows SDK could not be verified. A native compile/link test is required. |
| Other tools | VS Code command and ripgrep `15.2.0` available. GitHub CLI and standalone `sqlite3` absent from PATH. Windows app aliases for Python and winget failed to launch in this session. Those tools are optional for Phase 1. |

Default shell networking could not resolve GitHub. The authorized network-enabled read and clone succeeded. Phase 1 requires access to npm, crates.io, Rust distributions, and GitHub Actions runners. [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/)

## Dependency baseline

The following versions were observed in upstream release sources. They are proposed candidates for Phase 1. Verify package peer ranges and target support together, then pin the resulting direct dependencies, toolchain, and lockfiles. Version publication and local build compatibility are separate checks.

| Component | Verified upstream baseline and role |
| --- | --- |
| Tauri v2 | `tauri`, `@tauri-apps/api`, and CLI `2.13.0` release line for native shell and typed IPC. Check compatible `tauri-build` from the resolved release family. [Tauri releases](https://github.com/tauri-apps/tauri/releases) · [JS API release index](https://v2.tauri.app/release/@tauri-apps/api/) · [JS CLI release index](https://v2.tauri.app/release/@tauri-apps/cli/) |
| Rust | `1.100.1` stable candidate, Windows `x86_64-pc-windows-msvc`. Pin the toolchain and include Clippy and rustfmt. [Rust announcements](https://blog.rust-lang.org/releases/) |
| Node and pnpm | Node `26.15.0` LTS, pnpm `12.28.0`. Pin in development and CI. Check the installed executable since this host currently resolves older tools. [Node release](https://nodejs.org/en/blog/release/v26.15.0) · [pnpm release](https://github.com/pnpm/pnpm/releases/tag/v12.28.0) |
| React and TypeScript | React `19.3.0`, TypeScript `7.0.2`. Use matching React DOM and validate compiler, Vite plugin, type and lint compatibility. [React versions](https://react.dev/versions) · [TypeScript release](https://github.com/microsoft/TypeScript/releases/tag/v7.0.2) |
| Vite and Tailwind CSS | Vite `8.4.2`, Tailwind `4.3.5`. Use the Tailwind Vite integration after an actual peer-range and WebView2 smoke check. [Vite release](https://github.com/vitejs/vite/releases/tag/v8.4.2) · [Vite requirements](https://v8.vite.dev/guide/) · [Tailwind release](https://github.com/tailwindlabs/tailwindcss/releases/tag/v4.3.5) |
| UI primitives and icons | shadcn CLI `4.24.1` is a scaffolding candidate. Own generated component source, choose Radix primitives for interactions as needed, and use Lucide React with the `1.89.0` project release as a candidate. Pin each primitive and icon package only if used, after checking registry package versions. [shadcn release](https://github.com/shadcn-ui/ui/releases/tag/shadcn@4.24.1) · [Radix primitives](https://www.radix-ui.com/primitives/docs/overview/introduction) · [Lucide release](https://github.com/lucide-icons/lucide/releases/tag/1.89.0) |
| SQLite | `rusqlite 0.43.0` candidate with backup support and bundled SQLite `3.54.1` as declared in the tagged source. Verify `sqlite_version()` from the built application against the bundled patched baseline. [rusqlite release](https://github.com/rusqlite/rusqlite/releases/tag/v0.43.0) · [Bundled header](https://raw.githubusercontent.com/rusqlite/rusqlite/v0.43.0/libsqlite3-sys/sqlite3/sqlite3.h) · [SQLite release history](https://sqlite.org/changes.html) |
| OS credential store | Use Rust `keyring-core` and only the selected native store crate for each target. Upstream ecosystem release `4.2.0` documents the crate split. Pin backend crates after Phase 2 API/platform tests. [Keyring upstream](https://github.com/open-source-cooperative/keyring-rs) · [Keyring release](https://github.com/open-source-cooperative/keyring-rs/releases/tag/v4.2.0) |
| Tests | Vitest `5.1.2`, Playwright `1.65.2`, Rust unit and integration tests. Browser tests exercise the React UI with a synthetic command adapter. Native tests use a Windows WebView2 smoke and, when warranted, Tauri WebDriver and matching EdgeDriver. [Vitest release](https://github.com/vitest-dev/vitest/releases/tag/v5.1.2) · [Playwright release](https://github.com/microsoft/playwright/releases/tag/v1.65.2) · [Tauri WebDriver](https://v2.tauri.app/develop/tests/webdriver/) |

Mail transport and MIME libraries, time-zone library, XLSX parser, HTML sanitizer, editor, and OAuth libraries are later selections. A candidate mail library must expose the SMTP submission boundary or supply an adapter with sufficient evidence. A time library must support IANA rules, DST gaps and folds, and a reproducible timezone database across OS targets. Retain dependency provenance and review advisories at selection.

## Runtime boundaries

```mermaid
flowchart LR
    UI[React UI in local WebView] -->|Named DTO commands| IPC[Tauri command handlers]
    IPC --> S[Rust application services]
    S --> DB[(Local SQLite)]
    S --> FS[Managed attachment and backup files]
    S --> K[OS credential store]
    S --> W[Rust scheduler and inbox worker]
    W --> DB
    W --> K
    W --> M[Configured email providers]
```

- React owns rendering, interaction, and transient UI state. Rust owns business rules, IPC validation, database queries, provider networking, cryptographic randomness, filesystem, and scheduling. Prefer a single Cargo application with Rust modules and trait seams for storage, clock, secrets, send, and sync. Split crates only when a second caller or build boundary needs one.
- Use feature directories in `src/` and Rust modules in `src-tauri/src/` for `commands`, `db`, `contacts`, `accounts`, `templates`, `campaigns`, `mail`, and `settings` as each phase adds them. Store migrations under `src-tauri/migrations/`. Keep the app identifier stable after it is chosen, since it scopes app data and some credential lookups.
- Phase 1 exposes `workspace_status`, `get_preferences`, and `set_theme`. Use `AppManifest::commands` and explicit main-window permissions to restrict these registered commands. Return bounded DTOs and stable error codes such as `storage_busy`, `storage_incompatible`, and `invalid_input`. A test fixture cannot be enabled by normal production commands. Later commands such as `preview_campaign` and `launch_campaign` operate on entity IDs, expected revisions, and an idempotency key. No command accepts SQL, filesystem paths from web content, or arbitrary network/command execution. [Tauri capabilities](https://v2.tauri.app/security/capabilities/)
- Serialize writes behind an owned Rust connection and a bounded blocking worker boundary. Start with the same queue for short reads and introduce local read connections only with profiling evidence. Use short transactions, explicit bounds, and no network or user wait under a DB lock. Background services report through application state and scoped events with IDs and status, keeping mail content out of event payloads.
- One process owns a profile at a time. Acquire the OS-backed profile lock before migration or workers. An independent account lease with a generation protects dispatch decisions from stale workers inside that process. Shutdown stops new work first, then drains a bounded interval and records any unresolved submission.

## Storage, recovery, and attachments

Phase 3 sends structured Tiptap documents, plain-text bodies and stable variable keys to Rust. One versioned renderer emits the email HTML and plain text. The WebView displays the HTML in a sandboxed frame with network access disabled and renders the plain-text alternative through React text nodes.

Preparation runs on Tauri's blocking worker pool under the workspace profile lock. The renderer receives paginated recipients and one personalized message at a time. Finalization verifies the approved preflight digest, inserts an immutable revision, and seals its recipients and attachment references in one SQLite transaction. Phase 4 can consume the sealed revision by ID. [Data model](DATA_MODEL.md) · [Phase 3 report](PHASE_3_REPORT.md)

SQLite migrations are forward-only, numbered and embedded. Enable foreign keys per connection. Use local-disk WAL, a bounded busy timeout, and `synchronous=FULL` for durable commits. Confirm an upstream-patched SQLite version before enabling WAL. Each migration and its recorded checksum commit together under an immediate transaction. Future schema versions and checksum drift put the app into a diagnostic recovery mode with sending disabled. Use the SQLite backup API for live snapshots. [SQLite transactions](https://sqlite.org/lang_transaction.html) · [SQLite WAL](https://sqlite.org/wal.html) · [Backup API](https://sqlite.org/backup.html)

Import attachments only through a user-selected native file picker. Open once, verify regular file and policy limits, stream to an app-owned staging file on the same volume, hash it, flush it, then atomically install it under an internal content ID. Record original display basename, content type, size, and SHA-256. Only then add database references. A filesystem install interrupted before the DB commit leaves an orphan, which may be garbage-collected on startup after a grace period. A missing or mismatched blob blocks preview of the affected message and blocks dispatch before submission. Template documents and launched message snapshots retain explicit references. Delete blobs only after references are removed and a grace period passes. Do not open executable attachments or fetch linked files automatically.

For export or backup, pin attachment references while taking a consistent DB snapshot. Bundle only expected files with a checksum manifest and schema/version marker. Restore stages the database and blobs separately, checks structure, hashes, schema compatibility and integrity, and switches profiles using a journaled swap with recoverable pre-restore state. Disable workers before the swap. On restore, require account revalidation and manual reconciliation of nonterminal jobs against provider evidence because the snapshot may predate later submissions. [Data model](DATA_MODEL.md) · [Security](SECURITY.md)

## Durable delivery

Phase 4 adds one dispatch worker inside the native process. It uses the same exclusive workspace and database lock, while network and MIME processing run outside the lock. The worker acquires a generation and then uses a separate immediate transaction to recheck controls, persist its submission marker and reserve rate budget. The main WebView exposes only typed commands for reviewing and operating delivery.

Phase 7 confines isolated controlled-workspace startup, test CA, simulated clock and picker fixtures to releases built with the `qa-fixtures` feature. The fixture configuration requires a temporary workspace, loopback transport and synthetic recipients. Ordinary bundles use OS app-data and system trust. The profile lock is acquired before recovery and startup keeps dispatch suspended pending explicit resume. [Phase 7 security audit](SECURITY_AUDIT.md)

## Inbox and follow-up authorization

The Inbox worker connects to the configured account over verified TLS. It reads headers and selected MIME parts in bounded UID ranges. The network phase runs outside the SQLite workspace lock. A committed page includes observations, correlations, delivery outcomes and any sequence stops. UIDVALIDITY changes persist an explicit coverage-review state. [Phase 5 report](PHASE_5_REPORT.md)

Follow-up steps are jobs in the regular durable delivery queue. An immutable version selects the source template, attachment references and delay. A due job requires a new inbox snapshot within 60 seconds of final authorization. The SMTP submission marker transaction rechecks mailbox health, current account revision, enrollment state and suppression. On restart, fresh coverage is cleared and dispatch remains suspended.

## Business operations

Migration 9 adds leads, stage history, notes, attribution, opportunity values, tasks, meetings, and reporting preferences. Contacts and prepared recipients remain authoritative for addresses. Conversation attribution follows the root delivery job and preserves its sender-account scope. Confirmed human replies can open a reviewable lead when the workspace setting is enabled. CRM never invokes SMTP, and the Do not contact stage calls the existing suppression transaction.

The packaged main WebView requests bounded pages and aggregations through typed operations IPC. The board returns up to 15 cards per stage and the table returns 40 rows per request. The Overview uses bounded SQL queries over the operational records, and reports select columns through Rust allowlists. A successful preview authorizes the same filter configuration for export. The Windows file picker supplies each output path.

Backups use SQLite's Online Backup API under the workspace lease. The restore path stages and verifies the database and content-addressed attachments, saves a recovery archive, and commits the staged database through the same API. Effective account, inbox, and dispatch gates are restored in a paused state. [Phase 6 report](PHASE_6_REPORT.md)

## Windows distribution and portability

- Use the Tauri NSIS x64 setup executable as the initial installer candidate, with Evergreen WebView2 via default bootstrapper and an offline alternative only if pilot requirements justify it. MSI is an enterprise option that needs separate WiX, Windows build, and upgrade verification. Phase 1 builds an unsigned local binary for smoke testing. Phase 8 validates installer behavior, signing and timestamping, checksums, source/release provenance, and upgrade and uninstall behavior on a clean supported Windows machine. [Tauri Windows installer](https://v2.tauri.app/distribute/windows-installer/) · [WebView2 distribution](https://developer.microsoft.com/en-us/microsoft-edge/webview2/) · [Windows signing](https://v2.tauri.app/distribute/sign/windows/)
- Keep development SemVer `0.1.0-dev` in the application and manifests. Confirm the bundle tooling's numeric Windows file-version mapping before distribution. Keep WebView2, signing, credential manager, filesystem permissions, and lifecycle integrations behind platform boundaries. Use Tauri-resolved app directories and IANA timezone IDs across targets.
- macOS requires WKWebView, Keychain, signing and notarization. Linux requires WebKitGTK packaging and a supported, unlocked Secret Service or another reviewed native credential backend. Test each before claiming support. Defer auto-update and its signing key lifecycle. Use read-only, secret-free PR CI with workflow publication permissions separated from future release jobs. [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) · [Tauri GitHub pipelines](https://v2.tauri.app/distribute/pipelines/github/)

See the [decision records](decisions/README.md) for alternatives and revisit triggers.

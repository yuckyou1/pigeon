# Development roadmap

The first public beta focuses on a professional composer, reusable sender signatures and branding, an editable starter library, and reliable review on Windows x64. Public distribution follows local and hosted verification, physical clean-machine acceptance, and owner approval. [Public beta readiness](PUBLIC_BETA_READINESS.md)

After the beta, priorities are provider compatibility, accessibility coverage, and recovery evidence from real installations. OAuth, additional platforms, and other delivery models need independent design and verification before they are listed as supported.

## Implementation history

Pigeon implements the Windows x64 desktop foundation, contacts and accounts, campaign preparation, durable SMTP delivery, and the local inbox and follow-up lifecycle in `0.1.0-dev`. Phase 6 covers leads, tasks and outreach reporting. [Phase 5 execution report](PHASE_5_REPORT.md)

| Phase | Work and exit gate |
| --- | --- |
| 0 · Decisions | Verify local and remote repository, license and toolchain, research upstream, design the product and security model, produce this documentation set. Exit with traceable decisions and Phase 1 tests. |
| 1 · Foundation | Tauri/Rust and React/TypeScript shell, design tokens, navigation, SQLite bootstrap, theme, bounded IPC, Windows and browser smoke checks, CI and contributor setup. Exit after the checks below pass. |
| 2 · Contacts and accounts | Contact lists, custom fields, tags, activity, CSV/XLSX preview/mapping/import, duplicate review and global suppression. Multiple generic SMTP/IMAP accounts, OS credential storage and connection testing. Exit with bounded synthetic import and OS-store verification. |
| 3 · Compose and prepare | Rich/plain templates, signatures, personalization, safe previews, managed attachments, preflight and immutable prepared campaigns. Exit with deterministic rendering and atomic preparation of recipient snapshots. Phase 4 owns queue activation and controlled delivery. |
| 4 · Delivery | SQLite queue, per-account controls, schedules, retry budgets and recovery. Test SMTP against a controlled endpoint with positive, rejected and ambiguous outcomes. Exit with restart and duplicate-prevention evidence. |
| 5 · Inbox and sequences | Incremental IMAP, correlation, bounce/reply review, sequence builder, manual controls and fresh-sync gate. Gmail OAuth verification can run in parallel and gates the public connector. Microsoft remains future work. Exit with replay, cursor reset and follow-up safety evidence. |
| 6 · Business operations | Local pipeline, follow-up tasks, meetings, recipient-based analytics, CSV and XLSX reports, business defaults, and validated backup and restore. Exit with production workflow evidence, large-workload measurements, and traceable metric definitions. [Phase 6 report](PHASE_6_REPORT.md) |
| 7 · Hardening | Threat-model closure, stress and crash tests, accessibility, privacy, upgrades, restore and native end-to-end acceptance. Exit with acceptance evidence across all Phase 7 risks and a documented pilot boundary. |
| 8 · Pilot and release preparation | Controlled pilot with scoped data and explicit outreach approval. Capture support issues and acceptance evidence. Finalize documentation and Windows packaging. Verify macOS/Linux separately when intended for release. Release publication follows acceptance, secret review and explicit approval. |

## Phase 1 execution plan

All commands here are planned Phase 1 actions. Run from the verified checkout using synthetic workspaces. Start with a clean working branch from the reviewed `main` baseline and keep Git history intact.

| Order | Work package | Concrete output and verification |
| --- | --- | --- |
| 1 | Confirm dev environment | Install or verify Visual Studio Build Tools with Desktop development with C++, MSVC x64 and Windows SDK, and install Rust stable MSVC via rustup. Verify `rustc -Vv`, `cargo --version`, `rustup show active-toolchain`, `node --version`, `pnpm --version`, and `pnpm tauri info` after scaffolding. Prove native compile/link with the shell build. Resolve the reverse dependencies and data-identifier naming before creating an app profile. Tauri prerequisites and release sources are in [Architecture](ARCHITECTURE.md). |
| 2 | Scaffold and lock | Add `src/`, `src-tauri/`, package scripts, configured Vite/Tailwind, a pinned Rust toolchain, and JS/Cargo lockfiles. Use development version `0.1.0-dev` and record a stable bundle identifier. Preserve the MIT license. Add `.gitignore`, minimal `README.md` with Windows setup and local commands, `CONTRIBUTING.md` and `.github/workflows/ci.yml`. |
| 3 | Establish local storage | Resolve app data on the Rust side, acquire an OS-backed profile lock, apply the bootstrap migration under `BEGIN IMMEDIATE`, verify SQLite, reopen cleanly, and handle unsupported schemas with a read-only diagnostic state. Add SQLite fixtures for fresh, previous, future, tampered and interrupted migrations. Use OS temporary test paths. |
| 4 | Connect the narrow IPC surface | Implement `workspace_status`, `get_preferences`, and `set_theme` and stable errors. Scope allowed commands to the packaged main WebView. Add typed frontend wrappers and an injectable browser-only adapter for tests. Confirm production CSP, denied permissions and absence of external page/navigation capabilities. |
| 5 | Implement the shell | Create original local branding, rail and all 10 routes, factual empty views, a storage error state, and theme setting backed by SQLite. Add keyboard focus, legible density, high-contrast fallback, and offline assets. Exercise route switching and theme persistence in a native window. |
| 6 | Run checks locally and in Windows CI | Execute `pnpm install --frozen-lockfile`, `pnpm typecheck`, `pnpm lint`, `pnpm test`, `pnpm build`, then `pnpm exec playwright install chromium` and `pnpm exec playwright test` against the synthetic adapter. Run `cargo fmt --manifest-path src-tauri/Cargo.toml --all --check`, `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings`, `cargo test --manifest-path src-tauri/Cargo.toml --locked`, and `pnpm tauri build --no-bundle`. Use a read-only Windows PR workflow without provider credentials or release jobs. Run the native launch and restart smoke on Windows. |
| 7 | Review and hand off | Capture evidence against P1-01 through P1-08. Review dependencies, logs, fixture data and changed files. Record remaining platform or follow-on decisions with owners. Leave Phase 2 features behind the planned-route states. |

## Remaining decisions and dependencies

| Topic | Current status and resolution point |
| --- | --- |
| Windows native toolchain and network | Rust and the MSVC/SDK compile path were unverified locally. Confirm installs and registry access in Phase 1 before claiming a native build. GitHub access worked with authorized networking. |
| Exact dependency graph | Upstream baseline verified. Prove compatibility, MSRV, Tauri/WebView constraints and effective `sqlite_version()` in Phase 1. Choose a documented known-good patch if a proposed pin fails. |
| App identifier, minimum Windows versions, profile placement | Decide and record in Phase 1. Test the minimum claimed Windows/WebView2 configuration before release. |
| Credentials and transport libraries | Validate native keyring stores in Phase 2. Select an SMTP stack only after it can prove protocol outcomes around the committing write or support a conservative adapter. Validate time-zone and retry behavior in Phase 4. |
| Import limits, attachment ceilings and data retention | Propose configurable, bounded limits at the relevant phase. Validate file handling, storage cost, and a safe purge policy. Confirm data/backup encryption design before pilot. |
| Gmail and Microsoft | No registrations or credentials are configured. Gmail connector depends on a verified scope and distribution path. Microsoft connector depends on tenant/account and consent research plus future implementation. [Provider gates](EMAIL_ENGINE.md#oauth-integration-and-distribution-gates) |
| Unsubscribe and volume policy | Reply-based local handling covers eligible use cases. Determine how to validate sender/provider requirements and any operator-provided HTTPS endpoint before offering a one-click flow. |
| Tray, installer, signing and release ownership | Start with normal quit. Confirm optional tray demand after worker lifecycle tests. Choose and test signing and installer paths and publish ownership before Phase 8. |
| Open-source repository hygiene | Add issue and PR templates, root `SECURITY.md`, `CODE_OF_CONDUCT.md`, `CHANGELOG.md`, developer and user guides, and synthetic example configuration before pilot/release. Phase 1 sets development and CI basics. Preserve MIT terms. |

[Acceptance criteria](ACCEPTANCE_CRITERIA.md) · [Decisions](decisions/README.md)

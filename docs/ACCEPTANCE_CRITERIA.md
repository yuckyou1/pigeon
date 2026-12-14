# Acceptance criteria

Phase 0 requirements are checked against the reviewed workspace and upstream sources. Phases 1–8 below define future pass conditions. Verification evidence should include a command result, sanitized log, screenshot, test name or reproduction notes with OS/toolchain versions and synthetic fixture IDs.

## Phase 0 · Planning

| ID | Pass condition |
| --- | --- |
| P0-01 | Local initial state, effective checkout, remote HEAD, file tree, MIT license and host prerequisites are recorded with observed versus unverified evidence. |
| P0-02 | All eight requested documents and an ADR directory are present. Relative links resolve. Schema, transactional boundaries, states, failure and recovery cases, threat model and Phase 1 steps agree across documents. |
| P0-03 | Official release sources and provider docs are linked. Dependency publication, local prerequisites and future compatibility are distinguished. |
| P0-04 | Existing Git history and MIT license remain intact. Changes contain planning material only. No credentials, live messaging, app release or public push occurred. |

## Phase 1 foundation

| ID | Pass condition and verification |
| --- | --- |
| P1-01 | On a documented Windows x64 environment, tool versions match the pinned baseline, `pnpm install --frozen-lockfile` succeeds, Cargo uses its lockfile, and `pnpm tauri build --no-bundle` exits successfully. Native app opens its packaged content in WebView2 from a clean synthetic profile with internet disabled. Record effective SQLite version and lockfile provenance. |
| P1-02 | All 10 routes render from sidebar and are reachable by keyboard. Selected route is announced. At 800×600 and at 125% system scaling the window remains navigable, including scroll behavior. Visible stats appear only from real data. Planned views expose no active mail actions or sample metrics. Playwright verifies routing with fixture IPC and a human or native harness verifies actual WebView2 startup. |
| P1-03 | `System`, `Light` and `Dark` apply immediately, persist after a full process restart and follow OS changes in system mode. Check color pairs to WCAG 2.2 AA thresholds, focus visibility, reduced motion and keyboard traversal. Verify an invalid theme command returns a typed error and changes no state. |
| P1-04 | Cold startup creates exactly the bootstrap migration record and singleton default preference in the expected profile. Subsequent opens preserve user state and do not rerun the migration. Integration tests cover a prior release fixture where available, injected failure before commit, a future version and a checksum mismatch. Newer/drifted schemas receive a clear recovery message with no writes and no workers. |
| P1-05 | Two app instances pointed at the same synthetic profile cannot both mutate it. Test a busy or unwritable profile and confirm an actionable error, no blank window, and no silent temp-profile fallback. Verify per-connection foreign keys and effective patched SQLite WAL configuration with an integration check. |
| P1-06 | Main WebView and Rust expose only the documented workspace/theme operations. Test malformed payloads and a command from an unprivileged test WebView, plus packaged navigation/CSP restrictions. Capability config grants no shell, general filesystem, generic HTTP or remote-content permission. Renderer error payloads carry no paths, backtraces or secret values. |
| P1-07 | Typecheck, lint, Vitest, Playwright Chromium, Rust format, Clippy, Rust unit and integration checks, and a Windows native compile step pass from a frozen checkout. CI uses synthetic fixtures and read-only PR permissions. Label browser adapter tests separately from native IPC evidence. |
| P1-08 | README contains runnable setup and troubleshooting commands, folder/license conventions are respected, and a diff review finds no runtime data, credentials, endpoint traffic, mail worker, or publication automation in the foundation change. |

## Later phase exit tests

| Phase | Minimum acceptance evidence |
| --- | --- |
| 2 · Contacts and accounts | A synthetic 1,000-row CSV and equivalent XLSX fixture with mapped optional/custom fields, duplicate addresses, malformed rows and suppressed addresses produces deterministic counts, reports row errors and preserves suppression. Bulk changes handle revision conflicts. A crafted malformed or oversized workbook yields a bounded failure. OS keyring tests verify store, retrieve in Rust, replace, delete, unavailable store, and absence of known synthetic secret markers in DB/backup/log/UI output. Wrong credentials and invalid TLS certificates produce non-sensitive errors. |
| 3 · Compose and prepare | Rendering fixtures verify dynamic subjects, fallback and unresolved-variable handling, header safety, escaped HTML and isolated previews. Managed attachments survive source deletion. Missing or damaged blobs block preparation. Two identical preparation requests yield one immutable revision with one snapshot per eligible email key. Draft edits and suppression changes invalidate prior approval. The native workflow verifies preparation and restart persistence. |
| 4 · Delivery | A controlled SMTP fixture observes one envelope recipient for each message. Tests cover `2yz`, transient `4yz`, permanent rejection, connectivity failure before submission, provider throttling, dropped final reply, crash after final reply before commit, and a persisted accepted result. Ambiguous cases survive restart as `uncertain` with no retry. Verify crash recovery under injected failures on both sides of the durable marker, DST gap/fold and midnight, clock anomaly, account pause, cancellation/authorization race, hourly/day limits, and no catch-up burst. |
| 5 · Inbox and sequences | Test UIDVALIDITY reset, duplicate page replay, stale/deferred checkpoints, permission loss and classification evidence. Cover exact reply headers, account mismatches, address/subject-only hints, auto replies, ambiguous replies, temporary and permanent DSNs, and unsubscribe. Any stopped enrollment has no pending jobs eligible for dispatch. Following sync failure, no follow-up is authorized. Same-thread fixtures and race tests prove the documented freshness boundary. Gmail remains gated by provider verification. |
| 6 · Leads and ownership | Synthetic campaign history reconciles every metric and rate denominator with source rows. Test notes, tasks, dates, CSV export and contact statuses. Spreadsheet-compatible CSV export neutralizes formula cells. Verify valid backup/restore preserves allowed records and attachments, excludes credentials, and opens with dispatch suspended. |
| 7 · Hardening | Exercise kill/restart and disk-full injection, corrupt archive rejection, hostile import and HTML fixtures, permission denials, credential/keyring loss, testable retention and deletion, and both OS and screen-reader accessibility. Record performance on documented reference hardware using synthetic data, with initial targets of usable shell within 3 seconds after native window creation and paginated contact query within 300 ms at 10,000 contacts. Measure and adjust targets with evidence before release. |
| 8 · Pilot and release readiness | Authorize the pilot separately, enroll only approved data, record opt-out and operational evidence, run a clean Windows install, upgrade, offline/runtime checks and uninstall, verify signatures and checksum, review public content for secrets and privacy, and obtain explicit approval before public push or release actions. Test each additional OS before claiming support. |

[Roadmap](ROADMAP.md) · [Email engine](EMAIL_ENGINE.md) · [Security](SECURITY.md)

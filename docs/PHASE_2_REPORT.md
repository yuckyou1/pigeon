# Pigeon Phase 2 execution report

Windows x64 · `0.1.0-dev` · December 10, 2026

## Checkpoint and environment

The Phase 1 executable hash and native evidence matched the previous report. The pre-checkpoint credential and sensitive-file scan found no matches. Local checkpoint `7ce668f` contains the Phase 0 plans and Phase 1 foundation above the original MIT root commit `77b8ce3`. Phase 2 changes are local working-tree files. The original license blob is intact.

The build reuses Rust/Cargo 1.100.1 MSVC, Visual Studio Build Tools 17.14, Windows SDK 10.0.26100, Node 22.14, pnpm 10.5 and WebView2. The frontend and Tauri baselines remain on the Phase 1 versions. The lockfile adds CSV 1.4.0, Calamine 0.40.0, ZIP 9.9.0, Tauri Dialog 2.9.0, native-tls 0.2.18 and the Windows credential bindings.

## Database and IPC

Migration `0002_contacts.sql` adds contacts, lists, tags, assignments, custom fields and values, activity, independent suppression entries, import receipts and row errors. It maintains an FTS5 index with triggers and uses bounded queries and membership indexes. Contacts and catalog records use SQLite integer IDs. Custom field keys are stable random `cf_` identifiers independent of display labels. Suppression associations resolve through the email comparison key. The legacy-profile upgrade test preserved the Phase 1 theme.

Migration `0003_email_accounts.sql` adds account metadata, distinct SMTP and IMAP endpoints, verification history and a journal for retiring opaque credential slots. A partial unique index enforces at most one default sender. Account lifecycle operations set a default when accounts exist.

| Commands | Scope |
| --- | --- |
| `contacts_list`, `contact_detail`, `contact_save`, `contact_delete`, `contacts_assign` | Paged contacts, revision-checked edits and deletes, and transactional bulk assignment |
| `contact_catalog`, `catalog_save`, `catalog_delete` | Lists, tags, counts and typed custom field definitions |
| `import_select`, `import_columns`, `import_preview`, `import_commit`, `import_cancel`, `import_progress`, `import_error_report` | File selection, mapping, preview, progress, cancellation, receipt and row error report |
| `accounts_list`, `account_save`, `account_remove`, `account_default`, `account_verify`, `account_retry_cleanup` | Sanitized metadata, credential lifecycle and explicit endpoint verification |
| `suppression_list`, `suppression_add`, `suppression_remove`, `suppression_import`, `suppression_export` | Global registry, confirmed removal, and CSV import/export |

The application manifest and main-WebView capability enumerate the operations. The renderer has no direct SQL access, generic filesystem access or credential retrieval method. Rust owns picker paths, parsing, storage mutations and mail probes.

## Contacts, import and suppression

Contacts includes the detail panel and activity, backend search, sorting, filters, pagination, column visibility, selection and bulk list/tag assignments. Catalogs support create, rename and delete. Leaving a list retains its contacts. Custom fields support text, number, date, boolean and URL values.

Import supports CSV and XLSX, worksheet selection, separator and encoding options, duplicate-aware suggestions, manual mapping, typed fields, review, and explicit existing-contact policy. The comparison key uses IDNA on the domain and ASCII case folding while preserving the original address and meaningful dots and plus tags. The first valid row for a key wins within a file. Syntax checking makes no claim about mailbox existence. Commit recategorizes the current database state, rechecks suppression, and records actual created, updated, duplicate, invalid, suppressed and failed-row counts. Updates affect selected nonempty source fields, or fill blanks under the separate policy. Cancellation before commit rolls back the whole operation.

Inputs are limited to 16 MiB, 50,000 rows, 100 columns, and 8,192 bytes per cell. XLSX also has a two-million-cell rectangular bound, a 64 MiB expansion budget, a 32 MiB per-part bound and a 512-entry cap. These limits bound staged memory and rectangular allocation. CSV supports UTF-8, BOM-marked UTF-16 and explicitly selected Windows-1252. Formula rows are skipped and reported. Macro and external-link archive parts are rejected. Error export contains row numbers and reasons. Suppression CSV export neutralizes spreadsheet formula prefixes.

Suppression persists across deletion and reimport. Editing the email of a suppressed contact keeps the original suppression and adds one for the new address. Future campaign code must compute the recipient key with `contacts::email_key` and check `contacts::is_suppressed` during queue creation and again in the transaction that authorizes dispatch. Incoming mail and unsubscribe processing remain scheduled for later phases.

## Providers, credentials and transport

| Preset | Default and authentication constraint |
| --- | --- |
| Gmail / Google Workspace | `smtp.gmail.com:587` STARTTLS and `imap.gmail.com:993` TLS. App passwords depend on Google account and administrator policy. [Gmail endpoints](https://developers.google.com/workspace/gmail/imap/imap-smtp) · [App password policy](https://support.google.com/accounts/answer/185833) |
| Outlook.com | `smtp-mail.outlook.com:587` STARTTLS and `outlook.office365.com:993` TLS. Outlook.com documents Modern Authentication. These settings are editable, and accounts requiring OAuth need a later connector. [Outlook settings](https://support.microsoft.com/en-us/outlook/pop-imap-and-smtp-settings-for-outlook-com) |
| Zoho Mail | Personal defaults `smtp.zoho.com:465` and `imap.zoho.com:993` with TLS. Organization and regional hosts and app password rules vary. [SMTP](https://www.zoho.com/mail/help/zoho-smtp.html) · [IMAP](https://www.zoho.com/mail/help/imap-access.html) |
| cPanel and custom | Editable hostnames, ports and security modes. Suggested implicit TLS ports are 465 and 993. [cPanel instructions](https://docs.cpanel.net/cpanel/email/set-up-mail-client/) |

Windows Credential Manager holds independent outgoing and incoming secrets in random Pigeon Generic Credential slots. Replacement journals provisional slots before writing, switches the database references in one transaction, then retires old secrets. Cleanup can be retried after interruption or a locked store. A changed host or user does not reuse an earlier credential. The web form clears passwords at submission and reads expose only metadata and credential presence. Pigeon has no crash-reporting pipeline.

SMTP probes read EHLO capabilities and authenticate. IMAP verifies access with read-only EXAMINE INBOX. Both enforce certificate and hostname checking, TLS 1.2 or later, and deadlines. STARTTLS must succeed before authentication. Fixtures verify successful TLS and STARTTLS, untrusted and mismatched certificates, rejected authentication, failed mandatory upgrade and timeout. Mail submission and inbox synchronization remain outside this phase.

## Verification

- The full suite passed 34 Rust tests, including the retained Phase 1 tests, the legacy upgrade, the Windows credential round-trip, suppression retention and controlled wire tests. The import benchmark was run separately for all four requested sizes.
- TypeScript, ESLint, Rust formatting, Clippy, 9 Vitest tests and 9 Playwright Chromium tests passed. npm audit reported no known vulnerabilities. The worktree credential-signature and sensitive-file scan found no matches.
- The production executable is `src-tauri/target/release/pigeon.exe` with SHA-256 `77ed97b6e0d8b632267192aa7ea7f0f2a7a44f5733984511e9ee22320c3191e6`. It was built with Windows MSVC without QA fixtures. Its WebView2 smoke passed startup with external renderer networking blocked, all ten routes, both themes, profile locking, forbidden native IPC and restart persistence. The 20 route screenshots and six viewport captures are in `test-results/phase-2-production/`. [Build and test commands](DEVELOPMENT.md)
- The isolated compiled native workflow verified list, tag and field creation, XLSX mapping and import review, CSV reimport, contact search and filters, contact edits and bulk tagging, suppression export and retention, and separate SMTP/IMAP verification after credential entry. Restart preserved the verified health, theme, contact values and suppression. The local server observed authentication and read-only inbox verification with zero forbidden protocol commands.
- The separate `.tooling/pigeon-phase2-qa.exe` build uses a temporary profile, a scoped fixture selector and a loopback-only test trust root. The Windows file chooser was observed opening. The automated workflow used the fixture selector and did not complete a manual chooser selection in the production build. Production uses the native picker and OS TLS roots.
- Evidence lives under `test-results/phase-2-native/`. The `report.json` file indexes 10 light and dark screenshots. `pigeon-phase-2-native.webm` shows the workflow with credential entry excluded. The harness checked the SQLite database, WAL, CSV exports, account response and renderer diagnostics for synthetic secret markers and found none. It removed its synthetic account and verified that cleanup completed. Both native reports recorded zero console errors and zero external renderer requests.

Hosted GitHub Actions and sign-in to live email providers remain unverified. Work stayed local. There was no push, installer, live mail transmission, or release.

## Import benchmarks

Reference host timings use synthetic CSV and a fresh SQLite profile per backend measurement. Search and pagination show medians of seven calls. Peak working set is the measured Windows import-test process peak. The benchmark ran alongside other verification processes.

| Rows | Parse | Preview | Commit | Search p50 | Pagination p50 | Peak working set |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 0.36 ms | 6.31 ms | 47.04 ms | 0.77 ms | 0.23 ms | 6.93 MiB |
| 1,000 | 1.19 ms | 19.41 ms | 256.57 ms | 0.67 ms | 0.28 ms | 7.48 MiB |
| 10,000 | 8.29 ms | 295.80 ms | 1,541.28 ms | 0.50 ms | 0.72 ms | 12.38 MiB |
| 50,000 | 39.18 ms | 1,146.24 ms | 6,167.50 ms | 0.81 ms | 10.84 ms | 24.55 MiB |

The compiled native QA workspace measured the interval from clicking Confirm import to the visible completion count. A requestAnimationFrame heartbeat recorded frame gaps during that interval.

| Rows | Native confirm to result | Frames observed | Maximum frame gap |
| ---: | ---: | ---: | ---: |
| 100 | 175 ms | 12 | 7.2 ms |
| 1,000 | 125 ms | 18 | 7.1 ms |
| 10,000 | 913 ms | 133 | 7.4 ms |
| 50,000 | 4,609 ms | 665 | 7.7 ms |

## Proposed Phase 3

1. Add immutable template versions and a bounded editor for plain text, sanitized HTML and personalization. Reference stable custom field keys.
2. Add signatures and managed attachments with native selection, hashing, size limits and storage recovery.
3. Add campaign drafts and personalized previews using list membership and the global suppression check.
4. Make launch confirmation revision-checked and idempotent. Verify immutable payloads, duplicate handling and audit state with synthetic fixtures. Keep real dispatch in its scheduled phase.

# Phase 6 · CRM, analytics, reporting, and business operations

## Phase 5 baseline and checkpoint

The local checkpoint is `20cfcf096d87f8b3e98e3fdc836eb537a20201f4`, directly above `e2e418232fad6c1b996439be2aeaaf10b076ae0`. The original commit history and MIT license blob `a2fed7461b53a875e3120d7bda73dd6e76b9150f` remain intact. No push or release publication was performed.

Before implementation, the existing regression suite passed 66 Rust, 9 Vitest, and 10 Playwright tests. The retained Phase 5 native executable matched SHA-256 `2d74302e1a135d79d1e77bac0ec39e1807d437d87a3ea601acd37305b684fcea`. Its evidence shows incremental IMAP, reply correlation, bounce and opt-out handling, immutable sequence versions, enrollments and safety stops across restarts, and controlled SMTP with zero external delivery. All 58 Phase 5 and 102 Phase 3–4 artifact hashes matched their manifests. The pre-change worktree and reachable-history scan found zero credential-pattern or secret-path matches.

Phase 5 recorded 1.63 s for a 50,000-enrollment backend launch, 2.09 s through WebView2, and 4.7 ms for an inbox page from 50,000 messages. These are historical observations from the Phase 5 fixtures. Phase 6 measurements are listed separately below. [Phase 5 report](PHASE_5_REPORT.md)

## CRM, tasks, and meetings

Migration 9 adds 11 seeded lead stages, lead records, stage history, notes, typed activity, tasks, meetings, multi-currency values, lead-to-campaign and lead-to-conversation relationships, named lead views, and business preferences. It adds indexes for paging, timeline lookups, saved associations, due tasks, acceptances and inbox classifications. Existing contact email and organization fields remain authoritative for matching contact records.

The lead opportunity key combines the canonical address, primary campaign, and lowercased opportunity title with normalized whitespace. A person can have several explicitly named opportunities. New leads can start manually, from a contact, from a prepared campaign result, or from a linked inbox conversation. CRM takes the original recipient and campaign from the conversation’s sender-account-scoped root delivery job. A second attribution needs the same address in a historical prepared audience or an account-scoped conversation.

The default stages are New, Contacted, Replied, Interested, Meeting scheduled, Proposal under review, Negotiation, Converted, Not interested, Closed lost, and Do not contact. Commercial labels and ordering can be edited, and stages can be added. Stable built-in codes retain their reporting semantics. Do not contact is protected and triggers durable global suppression even when a lead later moves to another stage. A confirmed human reply can create a reviewable Replied lead only after the user enables that preference. Existing commercial stages are never inferred or advanced from mail events.

Board lanes show counts and estimated totals per currency and load up to 15 cards each. Users can drag cards between lanes or use the stage selector by keyboard. The table supports 40-row pagination, sorting, search, per-stage and per-campaign filters, a review and suppression filter, and bulk moves. Saved views persist typed filters. Lead details include related contact and campaign context, linked conversations, enrollment state, suppression, chronological activity, notes, tasks, meetings, and money. Money is stored as integer minor units separately for estimated opportunities, confirmed contracts, and amounts received in NPR, USD, GBP, EUR, or AUD.

Tasks support seven types and can be associated with a lead or contact. Users can set priority, dates, optional time, completion or cancellation, and a reminder. Date-only tasks become overdue at the end of their date in the task’s timezone. Timed tasks use the specified instant. Overview groups open tasks against the workspace timezone and overdue boundary. Pigeon shows a local in-app reminder while the application is running. Meetings retain their IANA timezone, duration, location, notes, and status. Calendar files encode UTC event times, stable event identifiers, escaped text, and CRLF line folding. Users import the file into their own calendar. Opening a linked conversation uses the existing Inbox. Tasks and meetings never submit email. [iCalendar format, RFC 5545](https://www.rfc-editor.org/rfc/rfc5545.html)

## Analytics definitions and attribution

All results come from persisted SQLite data. Recipient rates use the count of distinct canonical addresses with an acceptance inside the selected scope. The acceptance timestamp remains available after a subsequent bounce. An uncertain submission contributes only after a separately recorded acceptance. A zero denominator returns a null rate. A follow-up can add another acceptance while retaining the same unique recipient.

| Metric | Definition |
| --- | --- |
| Contacts and suppression | Workspace contact count, contacts without an entry in the global suppression registry, and distinct suppressed addresses. These are current workspace totals. |
| Prepared, running, and paused campaigns | Distinct campaigns with a sealed revision or an execution in the corresponding state. Account filters scope execution counts. Audience size and eligible/excluded counts come from the latest sealed campaign revision. |
| Accepted initial and follow-up messages | Delivery jobs with a persisted acceptance timestamp in the range. A child sequence execution identifies a follow-up. SMTP acceptance describes the SMTP server response. |
| Human respondents and reply rate | Distinct cohort addresses with a confirmed human classification linked to a scoped delivery job on the same inbox account. The numerator uses one address even with several replies. Automatic and out-of-office responses appear separately as message counts. |
| Bounces and bounce rate | Permanent delivery notices count distinct affected jobs. The rate numerator uses distinct cohort addresses with a confirmed permanent notice on an acceptance in the selected scope. |
| Opt-outs and opt-out rate | Distinct verified opt-out addresses in the range. Under campaign or account filters the count is scoped to contacted addresses. The rate numerator always intersects the contacted cohort. Registry suppressions can have other sources. |
| Uncertain submissions | Jobs currently uncertain with a persisted uncertain finish in the range. Overview separately surfaces the outstanding jobs that require operator review. |
| Enrollments and follow-ups | Current active, waiting, or due enrollments in the selected campaign/account scope. Upcoming counts require a scheduled due time. |
| Leads, interested, meetings, converted | Current opportunity counts by stage and association. Upcoming meetings include scheduled and rescheduled events. Stage and currency totals describe the current lead records independently of the dated activity window. |
| Converted recipients and conversion rate | One address in the contacted cohort with an attributed opportunity currently converted and a recorded conversion within the date range. Multiple opportunities and campaign links cannot inflate this numerator. Converted opportunity count is a separate stage metric. |
| Value totals | Sum integer minor units by value kind and ISO currency. Each opportunity contributes once within the selected association scope. |
| Trends | Accepted jobs, confirmed human messages, permanent-bounce jobs, verified opt-out addresses, newly created leads, recorded meetings by start, and opportunities with a conversion transition. Date ranges are inclusive in the selected IANA zone. SQL uses half-open instants. Calendar week buckets start Monday, calendar month buckets start on day one, and empty buckets return zero. The default trend shows 30 calendar dates. |

Campaign, sequence, conversation, lead, and meeting attribution records an association, and an attributed conversion does not establish that outreach caused it. Workspace and campaign metrics share the same Rust service. Overview prioritizes uncertain jobs, inbox review, account verification, stale sync and overdue tasks. Links open the existing job attempt history, Inbox conversation, task group or lead.

## Reports, IPC and settings

The local main WebView exposes typed `ops_*` commands grouped by preferences, lead actions and paging, task and meeting persistence, workspace/campaign analytics, report preview and save, and backup and restore. Authorization is declared in the Tauri app manifest and scoped to the local main WebView. File operations run in a native worker and receive paths from the user-selected Windows dialogs. The renderer has no direct SQLite or filesystem API.

CSV and XLSX cover contacts, contact lists, suppression, campaign summaries, recipient delivery results, attempts, sequence enrollment results, human reply summaries, leads, stage history, tasks, meetings, and analytics. Each category shows supported date, campaign, sender, list, and stage filters. The preview shows up to 20 rows. Exports stream all matching rows using a vetted column list and parameterized filters. Formulas are neutralized in CSV and written as text in XLSX. Paths are validated against the managed profile, unsafe Windows names are rejected, and outputs are staged and published without overwriting existing files. Standard reports omit authentication data, credential-store keys, and message content. Private reply text is available only through a separate report selection and native warning. Sanitized diagnostics remain in Activity.

Business settings persist timezone, reporting currency, date/time format, theme, app-running notice preferences, and the first-use defaults for campaign send limits, inbox history and polling, and new sequence steps. The current account and delivery safety gates still apply. Defaults leave existing prepared campaigns, published sequences, and configured mailbox settings intact. Settings links to export, local workspace health and schema version, the application version, and the MIT license.

## Backup and restore

Backup takes a SQLite Online Backup snapshot under the workspace lease. It clears credential references and rebuilds the copied database to remove freed slot text. The archive contains the checked SQLite image, verified managed attachment blobs, app and schema versions, and a manifest with lengths and SHA-256 digests. Local records, message bodies, and attachments in the ordinary archive are unencrypted. Windows and the destination filesystem govern who can read them.

Restore validates the archive and paths in a temporary workspace directory, compares expected schema objects and migration checksums, validates SQLite integrity and foreign keys, and checks every attachment before replacement. It requires confirmation, global suspension, no in-flight SMTP attempt or IMAP sync, and a local recovery archive. SQLite publishes the replacement transactionally. Current suppressions are preserved. Matching queued jobs that already have a submission in the current profile are cancelled before replacement. Existing accepted and uncertain jobs remain in history. Global dispatch, account scheduling and active campaign executions start paused. Inbox coverage is cleared and background mailbox polling is off until reconfigured. Sender accounts require fresh credentials and verification. Unreferenced files left by a pre-commit failure are eligible for managed attachment cleanup.

## Verification and performance

### Automated checks

The Windows Rust suite passed 74 tests. Five opt-in benchmarks were skipped during the regular run. The four operations benchmark sizes were executed separately. Vitest passed 9 tests and Playwright passed all 10 tests in the isolated run. A concurrent browser run had one keyboard-theme timing failure during native recording and renderer benchmarking. The isolated rerun passed without changing the test or production code. Playwright covers all ten routes across six desktop viewport sizes, keyboard navigation, appearance persistence, blocked-profile recovery, and template preparation. The Rust acceptance tests cover typed inputs, same-campaign opportunity deduplication, suppression independence, campaign and conversation scope, money precision, task and meeting persistence, DST handling, local export formats, IPC origin restrictions, archive integrity and safe recovery.

### Windows native workflow

The verified Windows x64 production executable is `src-tauri/target/release/pigeon.exe`. Its SHA-256 is `44ee932869d7417b9a2dcc227fc75cbc1a8a778d7cc55e3936fb73bef126f3f0`.

The isolated production run imported seven synthetic schools, prepared and launched a campaign, captured seven initial and four eligible follow-up SMTP submissions, and synchronized six controlled IMAP messages. A confirmed human reply stopped its sequence. The operator created a lead from the associated conversation. The workflow recorded an estimated NPR 15,001.23, a call task, a meeting, and a manual conversion. The campaign reply and conversion numerators were each one out of seven unique contacted addresses. The uncertain fixture added a separate submission without a final SMTP reply and appeared in Overview for review.

The native Windows file dialogs saved ICS, CSV, XLSX and a workspace backup. The run inspected the iCalendar UTC event and CSV fields, read the generated XLSX worksheet XML, and checked the backup manifest and attachment digest. Restore into a separate fresh profile preserved eight contacts, two campaigns, the lead, its notes and task, a verified attachment, eleven accepted jobs, and one uncertain job. A restart verified persisted settings, scheduling suspension, cleared inbox freshness, and zero additional SMTP submissions. Only synthetic TLS loopback endpoints were used.

The WebView2 recording contains 1,547 frames. Light and dark screenshots, Windows modal screenshots, the post-restart lead view, export checksums, protocol checks, timings and test logs are retained in the phase-specific evidence directory. The manifest records the source fingerprint, executable and artifact hashes, timestamps, and verification outcomes. All 51 retained Phase 6 artifacts matched their manifest hashes. [Evidence manifest](../acceptance-evidence/phase-6/20cfcf0-windows-acceptance/manifest.json) · [Workflow recording](../acceptance-evidence/phase-6/20cfcf0-windows-acceptance/native/pigeon-phase-6-native.webm) · [Restored lead](../acceptance-evidence/phase-6/20cfcf0-windows-acceptance/native/light-restored-lead-after-restart.png)

### Backend workload measurements

Each row used a separate optimized Windows Rust process and an isolated SQLite profile. Each added the indicated number of leads, delivery jobs, conversations, and inbox messages. Timings are single observed samples on this workstation. The dated-series measurement includes the scoped analytics summary. Working set is the process peak, and SQLite size is measured after closing the seeded profile so the WAL is checkpointed.

| Workload | Table page | Board | Stage move | Filtered search | Overview | Campaign analytics | Dated series |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 2.20 ms | 6.56 ms | 2.20 ms | 0.54 ms | 1.26 ms | 11.28 ms | 6.55 ms |
| 1,000 | 7.05 ms | 26.77 ms | 2.63 ms | 1.58 ms | 3.00 ms | 47.82 ms | 27.57 ms |
| 10,000 | 59.59 ms | 240.27 ms | 2.75 ms | 8.89 ms | 42.63 ms | 565.16 ms | 308.80 ms |
| 50,000 | 303.69 ms | 1,660.59 ms | 2.75 ms | 54.64 ms | 155.90 ms | 3,651.12 ms | 2,144.76 ms |

| Workload | CSV | XLSX | Backup | Restore | SQLite growth | Peak working set |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 2.94 ms | 3.70 ms | 54.88 ms | 108.65 ms | 0.16 MiB | 14.97 MiB |
| 1,000 | 5.79 ms | 25.17 ms | 120.14 ms | 192.60 ms | 1.79 MiB | 17.34 MiB |
| 10,000 | 35.70 ms | 201.75 ms | 647.43 ms | 866.85 ms | 18.31 MiB | 18.87 MiB |
| 50,000 | 244.52 ms | 951.87 ms | 2,990.83 ms | 4,254.59 ms | 94.20 MiB | 41.30 MiB |

The largest dataset had a 95.02 MiB SQLite image and a 10.76 MiB workspace archive. At this size, board aggregation and analytics benefit from additional query tuning. The renderer continues to request bounded pages.

### Production WebView2 measurements

The renderer benchmark observes elapsed time from initiating an interaction to a visible result and records the largest sampled animation-frame gap. These four profiles contained synthetic leads. The backend workloads above included delivery and conversation history at the same scales.

| Leads | Open board | Open table | Search | Stage move | Largest sampled frame gap |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 1,374 ms | 347 ms | 294 ms | 281 ms | 181 ms |
| 1,000 | 1,213 ms | 390 ms | 392 ms | 263 ms | 132 ms |
| 10,000 | 1,163 ms | 398 ms | 287 ms | 294 ms | 222 ms |
| 50,000 | 1,384 ms | 491 ms | 491 ms | 393 ms | 139 ms |

The table rendered 40 rows per page at all four scales. The board rendered at most 165 cards across 11 lanes. Window focus, cold module loading, UI debounce, and background verification load contributed to these timings.

## Acceptance gates

| Gate | Result | Verification |
| --- | --- | --- |
| 1. Lead management works end to end | Pass | Native conversation-to-lead workflow and Rust create/edit/deduplication tests. |
| 2. Board and table reflect persisted data | Pass | Native layouts and table default after restart. WebView2 paging and search at four scales. |
| 3. CRM and delivery states stay independent | Pass | Rust tests preserve delivery history through commercial moves and enforce suppression on the protected stage. |
| 4. Replies do not imply sales interest | Pass | Default-off behavior observed natively. Opt-in Rust test creates Replied, and the operator moves the lead to Interested. |
| 5. Stage history and notes persist | Pass | Rust reopen test and native restore and restart verification. |
| 6. Money uses exact precision | Pass | NPR 15,001.23 persisted as 1,500,123 minor units. Invalid precision rejected. |
| 7. Currencies remain separate | Pass | Rust totals for multiple currencies and value kinds. |
| 8. Tasks and meetings work | Pass | Native call task, scheduled meeting and inspected ICS. Rust due-time, completion, reminder and reschedule cases. |
| 9. Overview uses live records | Pass | Native uncertain job, confirmed reply, task and meeting; direct attempt-history navigation. |
| 10. Analytics definitions documented | Pass | Defined denominators, timestamps, scope and trend periods in this report. |
| 11. Unique-recipient metrics accurate | Pass | Native 1/7 rates and Rust confirmed-reply, bounce, uncertain and duplicate checks. |
| 12. Attribution does not double-count | Pass | Rust tests multiple opportunities and campaign links; cross-account link validation. |
| 13. Native CSV and XLSX exports | Pass | Both Windows Save As flows and independent contents inspection. |
| 14. Export protections pass | Pass | Typed column and filter checks, sensitive-content gating, formula-safe outputs and path rejection tests. |
| 15. Backup integrity verified | Pass | Digest validation, attachment checks, oversized and corrupt archive rejection, native manifest inspection. |
| 16. Restore preserves delivery states | Pass | Native records for eleven accepted jobs and one uncertain job survived restoration. |
| 17. Restored dispatch is suspended | Pass | Native restore and restart confirmed suspension, paused scheduling and zero replay. |
| 18. Large workloads benchmarked | Pass | Four backend and four renderer sizes, including 50,000 leads, delivery jobs, conversations and messages in the largest backend profile. |
| 19. Unauthorized IPC rejected | Pass | Rust local-main WebView and origin test, plus production denial of filesystem IPC. |
| 20. Previous regressions pass | Pass | 74 Rust, 9 Vitest and 10 Playwright tests passed. |
| 21. Native Windows acceptance passes | Pass | All 25 native workflow checks on the final executable, with light and dark screenshots and retained recording. |
| 22. Previous evidence remains intact | Pass | All 160 original Phase 3–5 acceptance artifacts and six retained baseline artifacts verified after Phase 6. |
| 23. Zero real external emails | Pass | Reserved synthetic recipients and verified test-only loopback endpoints. No external SMTP submission. |

## Known limitations

- Task reminders are displayed in the running Pigeon window. The application has no OS-level scheduler or startup enrollment.
- Meeting export creates a local file. The user imports it into a calendar when needed. The workspace opens associated conversations and has no separate mail composer or submission path for CRM tasks.
- The board displays 15 cards per lane and provides a link to the paginated table for a larger lane. Association filters list up to 200 recent or alphabetically ordered entities. Trend requests allow up to 400 buckets.
- Backups are plain archives with consistency checks. Phase 6 restores the current exact schema and leaves Windows Credential Manager entries outside the archive. Source and recovery copies may still contain unencrypted business records and need suitable retention controls.
- Backup and large report generation hold the profile lease so the data stays consistent. They can delay other local operations. The benchmark describes this build and this workstation.

The Phase 6 changes are in the local working tree on `main` above the Phase 5 checkpoint. Git reports the local branch five commits ahead of `origin/main`. The final tracked and untracked worktree scan found zero high-confidence credential patterns or secret paths, and reachable history contained zero pattern matches. No Phase 6 implementation or evidence is pending for the requested local scope.

## Phase 7 security and production acceptance plan

| Work package | Exit evidence |
| --- | --- |
| Boundary and dependency review | Review every native IPC permission, renderer navigation rule, origin and window label, and outbound service. Audit bundled Rust/JS dependencies and generate an SBOM from locked source. Record advisories, owners, remediation, and any accepted residual risk. Confirm local scans, signed provenance and private vulnerability intake. |
| Data lifecycle and privacy | Trace credentials, recipient data, notes, imports, rendered attachments, inbox copies, exports, and recovery directories. Define retention and erasure semantics, including global suppression, local backups, and provider copies. Exercise synthetic export and deletion, archive encryption and key recovery if implemented, logging and crash dump redaction, access permissions, and damaged-archive handling. |
| Durable delivery fault matrix | Exercise disconnects before and after the SMTP boundary, rejection, cancellation, process kill at each transaction boundary, stale or reset IMAP generations, conflicting multi-account thread evidence, provider TLS failures, clock jumps and account credential revocation. Use controlled mail endpoints and confirm exact retransmission counts and suppression through restart. |
| Restore and storage fault matrix | Test version and schema compatibility, duplicate and oversized archive entries, Windows reparse points and alternate streams, disk-full/write faults, corrupt archives, lock contention and interrupted restore. Validate recovery archives and compare accepted, uncertain, and suppressed records before and after each run. Confirm no unauthorized transport activity during a restore. |
| Performance and accessibility | Repeat large synthetic workloads on minimum supported Windows hardware. Record cold and warm timing, peaks, p95 timings and database growth. Inspect high DPI, keyboard-only use, focus order, announcements, contrast, and both themes with a Windows screen reader. Use comparable script versions and isolated profiles. |
| Native production qualification | Build from a reviewed Git commit using pinned dependencies. Validate supported Windows and WebView2 configurations, normal paths, installed upgrade and recovery where packaging is available, attachment integrity, offline behavior and credential re-verification. Preserve fresh artifact and executable hashes, screenshot and recording evidence, a pass/fail matrix and pilot blockers. |
| Owner acceptance | Review the native build, risk disposition, credential-free evidence, mandatory gates and pilot boundary with the owner. Release, external contacts, external outreach, and repository publication require separate approval. |

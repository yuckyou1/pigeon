# Pigeon product specification

**Carrier pigeons, but programmable.** · MIT · Target development version `0.1.0-dev` · Phase 0, 2026-12-10

Pigeon is an independent, open-source, local-first desktop workspace for personalized email outreach. A user connects an existing mailbox, imports and organizes contacts, previews individual messages, launches a scheduled campaign, and follows replies and leads. Windows x64 is the first target. Freelancers, agencies, and businesses share the same product. Public examples use synthetic contacts and reserved domains.

The application works without a Pigeon registration, centralized backend, external database, telemetry, subscription, paid automation platform, or AI service. Mail features use the user's configured provider. The workspace remains usable offline. Jobs persist across application exit and system sleep and resume when the application runs and eligibility is rechecked. The UI distinguishes closing to the tray, quitting, and being offline if tray behavior is added. Phase 1 ships a single-window shell with normal quit behavior.

## Scope and status

Phase 0 contains specifications and proposed decisions. The MIT license predates this work. Application modules below are planned. Phase 1 establishes the shell, database bootstrap, and development checks. [Roadmap](ROADMAP.md) · [Acceptance criteria](ACCEPTANCE_CRITERIA.md)

| Workspace | Planned user capabilities |
| --- | --- |
| Overview | Local operational counts with definitions, recent activity, upcoming follow-ups, and direct links to resolve failed or uncertain items. |
| Contacts | CSV/XLSX preview and interactive mapping, validation, duplicate review, row-level errors, configurable fields, lists, tags, search, filtering, sorting, pagination, bulk editing, global suppression, and activity history. Email is required. First and last name, organization, position, website, location, phone, notes, and custom values are optional. |
| Email accounts | Multiple generic SMTP/IMAP senders, test authentication and connectivity, health and pause controls, app passwords where permitted, and OS-managed secrets. Gmail OAuth is conditional on verification. Microsoft OAuth is a later extension. |
| Templates | Rich-text editing, plain text and sanitized HTML, subject and body variables, sender signatures, attachments, duplicate, live preview with selected contact, missing-field diagnostics, explicit fallbacks, and one-recipient test mail. |
| Campaigns | Draft, select sender/list/template and window, review individual renderings, confirm launch, track outcomes, pause, resume, cancel, duplicate into a fresh draft, and inspect or retry known failures. |
| Sequences | Ordered per-step templates, calendar or business-day delays, per-recipient schedule, same-thread follow-ups where supported, skip, reschedule, manual stop, activity and safe automatic termination. |
| Inbox | Incremental synchronization, conversation history and manual association, header-based correlation, reply/bounce classification, automated-response handling, and review for ambiguous mail. |
| Leads | New, Contacted, Replied, Interested, Meeting scheduled, Proposal under review, Converted, Not interested, and Do not contact. Include manual status, notes, timeline, tasks, filters, campaign attribution, and safe CSV export. |
| Activity and settings | Searchable redacted local events, health and pending work, account and schedule defaults, timezone, theme, notification preferences, backup, restore, export, local deletion, version and license. |

## Primary workflows

1. **Import.** Choose a file through a native picker. Pick the XLSX sheet or CSV delimiter if needed. Map columns, preview row validity and duplicate matches, choose skip or update policy, and confirm. Report inserted, updated, skipped, suppressed, and invalid rows separately, with safe export of errors. Preserve suppression when a contact is updated or reimported.
2. **Compose.** Choose plain text or rich text, attach local copies, and render subject, body, and signature against a selected contact. Show missing variables and their fallback policy. The same Rust rendering path serves preview, test, and launch. Treat variables as text in HTML and validate subject, sender, and recipient headers.
3. **Launch.** Select one sender and a list, review excluded recipients and representative personalized messages, allow inspection of each eligible message, then explicitly confirm a versioned snapshot showing count, sender, timezone, sending window, and limits. A test email uses a separately confirmed destination. A campaign emits one envelope per recipient.
4. **Monitor.** Inspect per-recipient states and actionable failure reasons. Pause and cancel prevent new dispatch authorizations. A send already authorized may complete, and the UI reports it. An uncertain submission enters review. Starting a fresh campaign from a duplicate requires a new preview and confirmation.
5. **Follow up.** Configure delays such as four, then five, then seven business days. Schedule from confirmed acceptance of the preceding step. A fresh inbox check precedes each automated follow-up. Human replies, unsubscribe, permanent bounce, and manual stop terminate the enrollment. Sync failure defers dispatch. Correlation or classification uncertainty pauses for review.
6. **Own the data.** Export contacts and operational records, make a consistent local backup, and explicitly restore. A restored workspace begins with dispatch disabled and asks the operator to reconcile potentially stale sending state. Account credentials have their own lifecycle in the OS credential store.

## Operational metrics

Dashboard counts derive from persisted records under the displayed time range and filters. Use a labeled current-state inventory for queued, sending, failed, bounced and uncertain jobs. Keep the acceptance event in history, including for messages later bounced. Label acceptance as SMTP server or provider acceptance. Never infer inbox placement from it.

| Metric | Definition |
| --- | --- |
| Total contacts | Current distinct, non-deleted contact records, including suppressed records unless filtered. |
| Queued messages | Jobs in `queued` or `retry_wait`, including those gated by a pause or review. Explain scheduled versus held counts on drill-down. |
| Accepted messages | Distinct jobs whose final SMTP reply or provider result established acceptance during the selected period. Count once across attempts. |
| Failed messages | Jobs currently in `failed` whose latest terminal failure occurred in the selected period. Temporary retry and uncertainty have separate views. |
| Bounced messages | Previously accepted jobs first linked to a confirmed terminal delivery failure during the period. Display permanent-address and other bounce reasons separately. |
| Human replies and reply rate | Count distinct campaign recipients with a correlated human reply. Rate cohort is recipients with at least one accepted message in the selected campaign(s) and period, deduped within each campaign. Numerator uses that cohort and correlated human replies observed through the report timestamp after a qualifying send. Show numerator, denominator, and cutoff. Show unavailable rate when the denominator is zero. |
| Interested leads, meetings, conversions | Current contacts in the corresponding status for the selected cohort. Historical changes belong to the timeline and use separate labels if charted later. |
| Upcoming follow-ups | Next scheduled steps for active enrollments from now through the displayed horizon. Surface held or review-blocked steps separately. |

## Product guardrails

- Conservative limits, honest sender identity, visible opt-out instructions, global suppression, and a reviewable record of list source and contact eligibility. No open pixels, link rewriting, identity rotation, or warm-up networks.
- Plain-language health and delivery labels. Offer reconciliation when the product has insufficient evidence to determine a submission or reply outcome.
- Dense, keyboard-accessible desktop workflows and factual empty states. Show counts only after successful load, using actual local records.
- Explicit packaging, install, recovery, and accessibility gates precede pilot and release. [Design system](DESIGN_SYSTEM.md) · [Security](SECURITY.md)

# Changelog

## 0.2.0-beta.1 · Public beta candidate

- Add richer message formatting, managed inline images, HTML source editing, and desktop, mobile, plain-text and source previews.
- Add account-specific Signature Studio presets and reusable company branding in Settings.
- Add twelve editable starter templates and guided first-campaign setup for signatures, branding and sending safeguards.
- Version the renderer and freeze resolved signature and attachment references for campaign and follow-up review.
- Prepare a remapped Windows release build, artifact scan, and hosted dependency review. Publication requires separate approval.

## 0.1.2-beta.2 · Internal candidate

- Add a skippable first campaign guide that reads progress from local records.
- Clarify provider and credential requirements. Fill in verified Gmail endpoints and offer one explicit action to test both connections.
- Move focus to campaign launch confirmation and clarify scheduling, follow-up coverage and SMTP acceptance.
- Retain follow-up holds when reply correlation headers exceed processing limits. Bundle the Windows notices and prepare matching source for MPL components.

## 0.1.1-dev · Internal candidate

- Verify the compiled origin and WebView authorization of all production commands, and require the main window context in the application handler.
- Check the V1 ZIP directory bounds before indexing workspace backups and expand malformed-input regression coverage.
- Give each workspace dialog its own accessible title reference. Test keyboard focus, cancellation and return to the control that opened the dialog.
- Package the license and dependency notices with the NSIS installer. Disallow installing this package over a newer version.

## 0.1.0-dev · Unreleased

- Restricted controlled profile, clock, private test CA and picker shortcuts to `qa-fixtures` builds.
- Added an explicit plaintext backup confirmation and validated ZIP header consistency on restore. Wipe the Windows credential read buffer before releasing it.
- Replaced asynchronous theme radio focus handling with native radio inputs. Reduced scan work for indexed lead pagination, filtered lead counts, and campaign analytics.

- Added a local lead pipeline with board and table views, manual stages, campaign and conversation attribution, notes, and separately recorded opportunity values.
- Added follow-up tasks, meeting records and iCalendar export, an operational Overview, and recipient-based campaign analytics.
- Added filtered CSV and XLSX reports and integrity-checked workspace backups. Restore suspends scheduling, preserves delivery history, and requires sender verification.

- Added read-only incremental IMAP synchronization, per-folder checkpoints and a local Inbox with reviewed reply, bounce and opt-out classification.
- Added reusable sequence versions, enrollment monitoring and follow-ups authorized through the durable delivery queue after a fresh inbox check.
- Added same-thread follow-up headers and campaign counts for actual SMTP acceptances, unique replies, bounces and opt-outs.

- Added transactional campaign launches, a durable delivery queue, verified TLS SMTP and persistent sending limits.
- Added recipient attempt histories, uncertainty reconciliation, account and campaign pause, and a persistent emergency stop.
- Added a redacted operational activity log and diagnostic export.

- Added rich-text and plain-text Template Studio with autosaved drafts, immutable version history, personalization and reusable signatures.
- Added managed local attachments with content hashing, deduplication, integrity checks and reference-aware cleanup.
- Added a persistent Campaign Builder with recipient previews, preflight validation and immutable prepared campaign revisions.

- Added searchable contacts, lists, tags, typed custom fields, activity and bulk assignment.
- Added native CSV/XLSX import with mapping, preview, cancellation, transactional receipts and error reports.
- Added Windows Credential Manager backed email accounts, independent TLS connection tests and a global suppression registry.

- Added a native Tauri shell for Windows with ten routes, keyboard navigation, local branding, and light, dark, and system appearance modes.
- Added a SQLite bootstrap migration, local theme persistence, guarded profile ownership, and workspace recovery states.
- Added a restricted Tauri IPC surface and frontend, browser, and Rust verification suites.
- Added development, contribution, security, and Windows CI documentation and configuration.

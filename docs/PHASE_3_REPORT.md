# Pigeon Phase 3 execution report

Windows x64 · 2026-12-10 · Local development build

## Phase 2 baseline and checkpoint

- Reran 34 Rust, 9 Vitest and 9 Playwright tests. The native production build, Windows Credential Manager round-trip, controlled SMTP/IMAP probes, TLS rejection and IPC restrictions passed. The isolated native contact workflow completed with zero prohibited SMTP/IMAP operations.
- The historical 50,000-row native import time was 4.61 seconds. Two fresh runs took 8.35 and 6.69 seconds, with maximum renderer frame gaps of 13.8 and 7.5 ms during import. The linked report is the second run. [Baseline fixture rerun](../test-results/phase-3-baseline/phase-2-fixture-rerun/report.json)
- The user selected the synthetic XLSX in the actual Phase 2 production Windows picker. The script completed mapping, preview and import, then restarted the executable and found both valid records. The production binary has SHA-256 `05865c13dd56371b3b2fa45178e53c4e7e11955e926f09ff229c01a00f834c07`. Playwright cleared the original picker artifacts from the shared output directory. The successful command output was transcribed into the local picker record. The Phase 3 production picker run has its own screenshot. Playwright now writes to a dedicated subdirectory. [Recovered Phase 2 picker result](../test-results/phase-3-baseline/production-picker/picker-report.json) · [Phase 3 production mapping evidence](../test-results/phase-3-native/light-school-import.png)
- Local checkpoint `ff1d16e` follows `7ce668f`. The root commit remains `77b8ce36eef033c15770e498262a70fb77aaf278` and the MIT license blob remains `a2fed7461b53a875e3120d7bda73dd6e76b9150f`. No Git push or release publication occurred.

## A · Template Studio

The library supports creation, autosaved drafts, rename, categories, tags, search, archive, duplicate, deletion of unused templates, version history and restore as a new version. The editor keeps the existing Windows shell and matches the light and dark theme tokens. Ctrl+S saves the draft. Formatting includes headings, lists, emphasis, underline, links, alignments, undo and redo. Generated plain text is available by default, with an editable plain-text alternative.

Both Lexical and Tiptap support accessible React editors under the MIT license. Tiptap 3.35.2 was selected for its explicit document schema, maintained React binding and ProseMirror's formatting, selection and history commands. Its schema fits the small Rust allowlist. WebView2 interoperability and sandboxed preview behavior were checked with Playwright and the native app. The editor is loaded only on studio routes. The shared editor chunk was 432.06 kB uncompressed and 137.16 kB gzip in the production build. [Tiptap React](https://tiptap.dev/docs/editor/getting-started/install/react) · [Tiptap source and license](https://github.com/ueberdosis/tiptap) · [Lexical introduction](https://lexical.dev/docs/intro)

## B · Personalization and signatures

Renderer version 1 accepts `{{key}}` and `{{key | default: "value"}}`. Keys are lowercase ASCII identifiers with underscores or digits after the first character. Fallbacks use one JSON string and cannot contain a closing template delimiter. Precedence is a populated contact or sender value, then a populated inline fallback, then a populated template or campaign fallback. Spaces-only values count as empty. Variables stay within a single rich-text run. Values are substituted once and never parsed as expressions.

Standard keys cover `first_name`, `last_name`, `email`, `organization`, `job_title`, `website`, `location` and `phone`. Custom fields use persistent `cf_` identifiers. Sender keys are `sender_name`, `sender_email` and `reply_to`. Unknown keys, malformed expressions, missing values and invalid output have structured issues. Unicode and Nepali text render without changing contact-provided characters. HTML escaping is applied on write. The renderer uses static URL attributes and checks subject controls after interpolation.

Account-scoped signatures have rich and optional custom plain-text bodies. A partial unique index enforces one default per sender. A campaign can inherit the template or account signature, omit it, or override it with a signature for the selected account. Finalization freezes the selected signature's body, name and revision.

## C · Managed attachments

The Rust Windows picker accepts PDF, DOCX, XLSX, PNG, JPEG and UTF-8 TXT. The importer checks file and directory metadata, bounds copies, stages data in the application profile, hashes the contents, verifies the format and installs it under a SHA-256 name. References keep a separate display filename. Identical bytes share one blob across template drafts, template versions, campaign drafts and prepared revisions.

Defaults are 10 attachments, 10 MiB per file and 20 MiB per estimated MIME message. Workspace settings support 1–25 MiB per file and 1–40 MiB per message. Estimation covers base64 expansion, line folding and overhead for message headers and parts. Cleanup considers all four reference tables and waits at least 24 hours before deleting an unreachable file. Source deletion is independent of the managed copy. Missing files, corruption and size violations block preparation. Format checks provide file-type screening. [Threat model](SECURITY.md)

## D · Campaign Builder and revision contract

The six-step workflow persists the draft and builder position. Account status identifies the last successful test as historical. Audience rules can select lists, tags, contacts and contact filters, with explicit exclusions. Rust calculates totals and counts overlapping selections once per contact. Each excluded contact carries the applicable reasons. The content step copies a specific template version into the draft and supports campaign-only edits. The scheduling step persists account and campaign limits, sending days, business hours, timezone and an optional start. Defaults are 30 per day, 10 per hour, a 60-second minimum interval and weekday business hours in UTC. The stricter account or campaign setting is captured as the effective rate. IANA timezone data ships with the app. Daylight-saving gaps and overlaps are rejected for scheduled local start times.

Preparation requires a user confirmation and the ready validation digest for the current draft revision. In a single SQLite transaction, the service rechecks the inputs, reconstructs the digest, stores the frozen inputs and recipient rows, and seals the snapshot. A second request with the same revision and digest returns the same record. A prepared revision records sender account and revision references, sender and reply-to identities, template version, render schema version, source, signature, managed asset hashes, audience rules, recipient eligibility and frozen context, effective schedule and preflight timestamps. Credential data is absent. Editing a prepared campaign starts a new draft revision. [Schema](DATA_MODEL.md)

## E · Preflight

Global blocking errors cover missing/incomplete senders, invalid sender and reply-to identities, invalid sending parameters and zones, signature mismatch, invalid template variables, missing or corrupt assets, size violations and an audience with no eligible recipients. Eligible recipient message errors block preparation. Ineligible contacts retain their issues for inspection. Duplicate selections, suppression, invalid addresses, explicit exclusions and historical connection status are reported independently. The WebView receives one preview or up to 50 recipient summaries per request. The live digest comparison rejects changes between review and finalization, including new suppression records.

## IPC and database migrations

Migration `0004_template_studio.sql` adds templates, immutable versions, signatures, managed attachments, per-reference display names and size limits. Migration `0005_campaign_preparation.sql` adds persistent drafts, audience rules, account limits, validation summaries and paginated recipient issues, and immutable prepared content and recipients. Migration checksums for schema versions 1–3 are preserved. [Data model](DATA_MODEL.md)

| Surface | Commands and inputs |
| --- | --- |
| Template library | `templates_list`, `template_detail`, `template_save`, `template_create_version`, `template_version`, `template_action`. List requests use filters and offsets. Writes use IDs and expected revisions. |
| Composition | `studio_variables`, `studio_preview`, `signatures_list`, `signature_save`, `signature_delete`. Preview accepts a bounded structured source and optional contact and account IDs. |
| Attachments | `attachments_pick`, `attachment_limits`, `attachment_cleanup`. Picker paths stay in Rust. The renderer receives typed metadata and content IDs. |
| Campaign library | `campaigns_list`, `campaign_detail`, `campaign_save`, `campaign_action`, `campaign_new_draft`, `campaign_account_rate`, `campaign_audience`. |
| Preflight and preparation | `campaign_validate`, `campaign_validation_page`, `campaign_preview`, `campaign_finalize`, `campaign_prepared`. Finalization requires the draft revision and digest. Prepared reads are scoped by campaign and revision. |

Commands are registered in the Tauri manifest and permitted only to the packaged local main WebView. Rust handles the storage, rendering, file and eligibility operations.

## F · Performance, security and native acceptance

### Backend benchmarks

The release Rust process prepared synthetic recipients with 50% overlap, 10% suppression, a short Nepali personalized message and a fresh SQLite profile per size. Reported eligibility time includes row lookup, address validation and suppression classification. Disk growth is the post-checkpoint file delta and includes SQLite pages allocated during preflight and finalization.

| Unique recipients | Read selections | Deduplicate | Eligibility | Personalization | Full preflight | Finalize | Peak working set | SQLite growth |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 0.23 ms | 0.01 ms | 4.24 ms | 0.29 ms | 6.96 ms | 8.33 ms | 7.38 MiB | 56 KiB |
| 1,000 | 0.36 ms | 0.12 ms | 39.75 ms | 2.53 ms | 52.64 ms | 49.05 ms | 8.49 MiB | 624 KiB |
| 10,000 | 1.53 ms | 1.15 ms | 406.01 ms | 26.55 ms | 534.70 ms | 637.89 ms | 12.77 MiB | 6.26 MiB |
| 50,000 | 9.69 ms | 6.94 ms | 2,497.58 ms | 153.33 ms | 3,421.64 ms | 3,869.32 ms | 14.17 MiB | 31.98 MiB |

[100](../test-results/phase-3-benchmark/backend-100.txt) · [1,000](../test-results/phase-3-benchmark/backend-1000.txt) · [10,000](../test-results/phase-3-benchmark/backend-10000.txt) · [50,000](../test-results/phase-3-benchmark/backend-50000.txt)

Preparation streams recipient inputs and shares source and attachment assets across recipients. Audience selection currently supports up to 50,000 unique contacts and 1.5 million matches. Reads of other workspace data can wait behind preparation's single SQLite worker lock. Database growth varies with the number and size of captured values. Attachment binaries remain outside SQLite and are stored once.

### Native renderer benchmarks

WebView2 measured wall time around the validation and finalization IPC requests and sampled `requestAnimationFrame` while each request ran. This run used the native QA executable's temporary workspace switch and the native CSV importer. Every set had 10% suppression. The 50,000-recipient set also contained 25,000 overlapping selections.

| Unique recipients | Preflight IPC | Maximum frame gap | Finalization IPC | Maximum frame gap |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 38.3 ms | 13.9 ms | 14.6 ms | 7.1 ms |
| 1,000 | 41.5 ms | 7.1 ms | 33.7 ms | 7.2 ms |
| 10,000 | 410.7 ms | 7.2 ms | 413.7 ms | 13.9 ms |
| 50,000 | 1,766.1 ms | 7.4 ms | 2,342.3 ms | 7.6 ms |

The 50,000-recipient finalization recorded 340 renderer frames and produced 45,000 eligible recipients. The renderer and backend timings are separate runs with different fixture data and processing conditions. [Native renderer measurements](../test-results/phase-3-benchmark/renderer.json)

### Automated verification

- The Windows release suite passed 44 Rust tests, including 10 added Phase 3 tests. Both benchmark tests are opt-in.
- Vitest passed 9 tests. Playwright Chromium passed 10 tests, including the malicious preview fixture. The injected script and remote resource remained blocked.
- TypeScript build and lint passed. Clippy passed with all targets and the QA fixture feature enabled.

### Native evidence

The production executable is `src-tauri/target/release/pigeon.exe`. Its SHA-256 is `b6206f6d8baada7d134c0ec2e9caa219b8f7991f9dca27187d891fafc5786514`.

The workflow used the Pigeon workspace that started empty for Phase 2 and contained only synthetic test records at the time of this run. The production XLSX picker imported three new contacts. The production attachment picker added the PDF to managed storage. The campaign wizard validated four selections, three unique addresses, one overlap and one suppression. Preflight first blocked on a missing organization, then passed after adding a fallback. Both eligible messages were previewed. One revision was prepared. The prepared renderer still returned the original subject, Nepali content, signature and PDF after the source PDF was deleted, the template and contact were edited, and the executable restarted.

- [Native workflow assertions](../test-results/phase-3-native/report.json)
- [XLSX mapping](../test-results/phase-3-native/light-school-import.png) · [Light Template Studio](../test-results/phase-3-native/light-template-studio.png) · [Audience overlap](../test-results/phase-3-native/light-overlap-and-suppression.png) · [Blocking preflight](../test-results/phase-3-native/light-preflight-blocked.png) · [Plain-text preview](../test-results/phase-3-native/light-personalized-plain-text.png) · [Dark prepared revision after restart](../test-results/phase-3-native/dark-prepared-after-restart.png)
- [Import and composition recording](../test-results/phase-3-native/pigeon-phase-3-import-and-compose.webm) · [Audience setup recording](../test-results/phase-3-native/pigeon-phase-3-segment-2.webm) · [Preparation and restart recording](../test-results/phase-3-native/pigeon-phase-3-native.webm)
- The production smoke passed startup, writer lock, persistence, local IPC rejection and offline renderer checks. It recorded 20 theme/route screenshots and six layout screenshots on a byte-identical copy. [Production smoke report](../test-results/phase-3-production-smoke/report.json)

The native harness used the persisted test records to resume after two selector timeouts. Both copies of the test sender's credentials were removed from Windows Credential Manager after execution. Outbound renderer requests, renderer page errors and real email deliveries were zero. A read-only database check counted one sealed revision, three snapshots, one referenced blob matching the persisted hash, zero account rows, zero pending credential cleanups and zero delivery tables. The prepared content contained no credential material. A credential-pattern and secret-file scan found no matches across 117 repository paths at the time of verification.

## Known limitations and gates

Business hours are same-day windows. Variable substitution is supported in text and headers. Link destinations remain literal and vetted. Draft text composition supports editor paste with the allowed document schema. The application offers no direct HTML source editing. Version history displays the most recent 100 entries per library item. File-type screening focuses on the accepted document formats. The controlled synthetic runs cover the Windows x64 build.

| Gate | Outcome |
| --- | --- |
| 1 · Phase 2 production XLSX picker | Passed by manual selection, mapping, import and restart. |
| 2–5 · Template CRUD and history, rich/plain composition, deterministic rendering and signatures | Passed in Rust, Chromium and the native workflow. |
| 6 · Managed attachment independence | Passed with deletion of the source and a post-restart managed hash check. |
| 7–11 · Persistent drafts, audience deduplication and suppression, accurate previews, blocking preflight and immutable revisions | Passed with synthetic data, rollback checks and native source edits and restart. |
| 12 · Large-audience preparation | Passed for all four sizes in both benchmark suites. |
| 13–14 · Regression and security checks, production build and native workflow | Passed. |
| 15 · Zero real email delivery | Passed. The native workflow had zero delivery operations and the final schema had zero queue tables. |

## Git status

`main` is ahead of `origin/main` by two local commits. Phase 3 changes remain in the working tree. The original history and MIT license were preserved.

## Phase 4 implementation plan

1. **Activate a sealed revision explicitly.** Accept its campaign ID, revision ID and a confirmation key. Check its sealed status, renderer version, digest, account and current policy. Use a transaction to create a durable activation or return the existing activation when the same key and inputs are retried.
2. **Materialize logical messages and queue rows.** Insert one message snapshot and one initial job per eligible canonical email key. Freeze the envelope and stable RFC Message-ID. Add unique constraints on revision, recipient and step, and use bounded inserts. Store references to attachment digests and durable job events so restart replay is auditable.
3. **Implement the lease and attempt state machine.** Claim due jobs in SQLite with an owner, generation and expiry. Guard every transition by the lease and expected state. Store a durable pre-submission boundary before handing off anything that might be accepted. Recover pre-boundary leases safely and route ambiguous leases to review.
4. **Apply live eligibility under policy.** Recheck global suppression immediately before dispatch. Honor live account state, consent and operator controls, per-account limits, campaign limits, provider cooldowns, local-calendar day boundaries, rolling hour windows and scheduling constraints. Keep effective limits independent of whether an account passed a previous connection probe.
5. **Reproduce and verify frozen messages.** Resolve the matching renderer version, use only frozen personalized inputs, verify attachment SHA-256 and size, and assemble conservative multipart MIME. Validate the envelope and encode headers with safe libraries. Confirm the MIME estimate against actual serialized bytes.
6. **Implement SMTP on a controlled endpoint.** Use the live OS credential reference and verified TLS, one addressed recipient per envelope, bounded timeouts and separate test settings. A final positive server response defines accepted. Proven permanent and transient rejections take distinct paths. Disconnects after possible acceptance become uncertain and require reconciliation.
7. **Add retry, pause, cancel and operator review.** Use bounded exponential backoff and a stable logical identity across proven-safe retries. Preserve in-flight decisions through pause or cancellation. Show exact job and attempt states, including uncertain outcomes, with redacted diagnostics and user-driven resolution.
8. **Verify restart, concurrency and recovery.** Exercise controlled SMTP acceptance, rejection, TLS failure, session loss around submission, corrupt attachments, account removal, suppression during races, duplicate activation, DST changes, rate windows, lease expiry and backup recovery. Use synthetic recipients and capture wire evidence during the controlled run.
9. **Gate real mail separately.** Require an authorized pilot, appropriate sender and consent checks, operational opt-out, provider policies and explicit user approval before preparing a production-delivery walkthrough.

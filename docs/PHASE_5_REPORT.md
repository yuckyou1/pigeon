# Pigeon Phase 5 execution report

Windows x64 · Local workspace · Controlled SMTP and IMAP

## Phase 4 baseline and checkpoint

Reran 55 Rust, 9 Vitest and 10 Playwright tests on the Phase 4 source. Verified the production executable SHA-256 against the native Phase 4 acceptance run. The scoped SMTP evidence covers durable delivery, immutable MIME, dispatch-time suppression, account limits, business-hour scheduling, uncertain recovery and emergency stop. Reverified all 56 Phase 4 artifacts and all 46 Phase 3 artifacts after the new browser runs.

Saved a diagnostic export through the actual Windows **Save As** dialog in the verified Phase 4 production app. Pigeon reported a successful save. The file contains four events and the documented allowlist of timestamps, severity, categories, codes and numeric entity identifiers. The field and content checks found zero credentials, addresses or private message content. Its SHA-256 is '5673ec9aea95aef955cefe5da680e00aa617ad6e0b6630e4f7871273a7e46bc6'. [Sanitized export](../acceptance-evidence/phase-5/e2e4182-phase-4-baseline/baseline/pigeon-diagnostics.json) · [Baseline manifest](../acceptance-evidence/phase-5/e2e4182-phase-4-baseline/manifest.json)

The baseline scan examined 137 Git-visible paths and four prior commits with zero high-confidence credential or secret-file matches. Phase 4 was checkpointed as 'e2e4182' above '9faef3c'. The root commit remains '77b8ce36eef033c15770e498262a70fb77aaf278' and the MIT license blob remains 'a2fed7461b53a875e3120d7bda73dd6e76b9150f'.

## A · Incremental inbox synchronization

Migration 7 adds inbox configuration, per-mailbox checkpoints and UIDVALIDITY history, unique account-scoped message storage, per-epoch observations, conversation links, correlation history, delivery notices, opt-outs and sequence safety signals. Migration 8 adds immutable sequence versions and steps, enrollments, planned follow-up jobs and state history. Migration 8 also relates follow-up delivery executions to their original execution. The Phase 4 job, attempt, rate reservation and submission marker tables continue to govern SMTP.

The generic 'InboxSource' interface exposes read-only mailbox selection, bounded UID search and message extraction. The current synchronous IMAP client integrates the maintained 'imap-proto' 0.17.0 parser with Pigeon's OS TLS connector, existing bounded password authentication, deadlines, and in-process cancellation checks between requests and transaction batches. The synchronous 'imap' client offers EXAMINE and UID operations. 'async-imap' offers streamed UID results and caller-supplied TLS. Pigeon uses the lower-level parser to cap wire lines, literals and nesting before parsing, and to reuse its existing native TLS trust, STARTTLS and loopback test controls. The MIME parser is 'mail-parser' 1.0.4 and HTML sanitization uses 'Ammonia' 4.2.6. The package minimum Rust version is now 1.98 for the MIME dependency. The repository toolchain remains pinned to 1.100.1. [IMAP specification](https://www.rfc-editor.org/rfc/rfc9051) · [imap-proto](https://docs.rs/imap-proto/0.17.0/imap_proto/) · [imap client](https://docs.rs/imap/latest/imap/) · [async-imap](https://docs.rs/async-imap/latest/async_imap/) · [MIME parser](https://docs.rs/mail-parser/1.0.4/mail_parser/)

Manual refresh and optional polling share account synchronization ownership. Pigeon requires INBOX, supports additional inbound or Sent folders, and defaults to 30 days of initial history. The worker opens each folder with EXAMINE and uses UID SEARCH and BODY.PEEK. It processes bounded UID ranges and commits up to 12 parsed messages, their decisions and the advanced cursor together. Each run processes at most 96 messages and 40 search queries. The cursor follows numeric UID ranges through UIDNEXT minus one. A final check of all selected folders detects a mailbox that changed while being scanned. A new arrival can require another pass. A connection failure preserves the last committed checkpoint and clears the dispatch freshness barrier.

UIDVALIDITY is scoped to mailbox and server identity. A new epoch records the prior epoch's end, restarts the bounded scan and requires coverage review. Exact duplicate MIME observations share an inbox message within the account while each UID observation retains its identity. Account or folder changes invalidate fresh coverage. Pigeon clears freshness after restart and does not use unread state as a cursor. A coverage acknowledgment requires a subsequent successful sync. Affected enrollments remain in review until explicitly handled.

Message headers are capped at 32 KiB. Fetches retrieve selected text/plain, text/html and structured delivery-report sections. Arbitrary attachment content is excluded. MIME structure is bounded to eight levels and 80 parts, and selected body sections are capped at 48 KiB each. An oversized or unreadable header creates a coverage review. Native HTML uses an allowlist with no URI or event attributes and renders in an opaque-origin iframe with resource loading, forms and scripts blocked. Messages and source provenance remain local.

## B · Conversation threading and identity

Pigeon matches exact In-Reply-To or References IDs against local jobs in the same account, verifies the mailbox destination and checks the provider's received timestamp against the outgoing authorization. It tracks all candidate conversation roots. Conflicting roots or a missing mailbox identity enter review. An alternate sender can stop follow-ups when a direct header reliably links it to the conversation. An unsubscribe from an alternate sender requires review. Subject and sender hints, or an advertised provider thread ID with matching sender identity, produce a review candidate rather than an automatic association. Unknown mail remains unrelated. Generic SMTP headers are evidence of association and do not authenticate the human identity behind an address.

Message metadata, local outgoing records and provider Sent records retain distinct origins. The conversation view renders the frozen outgoing contents and a recent page of incoming messages. Association and classification decisions are stored separately for audit. Inbound content has no direct access to any Tauri command.

## C · Bounces and opt-outs

The deterministic rules distinguish human, automatic and out-of-office replies using protocol headers and corroborating indicators. A reliably associated human reply stops the enrollment. A regular automatic reply is recorded while an out-of-office reply holds the enrollment for review. An ambiguous reply pauses each identified possible enrollment.

A correlated multipart delivery-status report must supply the original Message-ID, a matching recipient, a supported Action and its matching enhanced Status. A permanent report changes the delivery job to bounced and preserves the original acceptance timestamp and attempt. Confirmed hard-address failures use the workspace suppression list. A delayed report keeps the original acceptance and requires review. It cannot put the accepted job back in the retry queue. [Delivery status notifications](https://www.rfc-editor.org/rfc/rfc3464) · [Automatic response conventions](https://www.rfc-editor.org/rfc/rfc3834)

A verified same-address opt-out requires both reliable conversation evidence and an explicit plain-text request. The global suppression entry and opt-out history persist independently of contact deletion. The Template Studio can insert an editable reply-based instruction. Sequence versions can store a follow-up instruction. Workspace-wide manual opt-outs use the same suppression transaction. Some providers and jurisdictions impose additional requirements. HTTPS one-click unsubscribe requires a compliant endpoint and signed headers. [RFC 8058](https://www.rfc-editor.org/rfc/rfc8058)

## D · Sequence definitions and lifecycle

One prepared campaign message forms the initial step. An explicitly enabled immutable sequence version adds up to three follow-ups, each with a published template, optional managed attachments, and one to 30 calendar or business days of delay. Steps use the campaign timezone and permitted sending windows. Journey preview reuses the campaign's frozen recipient context. Launch review validates the exact version and frozen audience. Custom values outside that snapshot need a template fallback or a newly prepared revision with the required values.

| State | Transition |
| --- | --- |
| Pending initial | Wait for definitive SMTP acceptance of the initial job. |
| Waiting or follow-up due | A unique step job exists. Timing starts at the previous accepted submission. The dashboard shows due state when the controlled clock reaches the planned time. |
| Active | A sequence step can be processed through the regular delivery worker. Eligibility still depends on current controls. |
| Paused | The operator can resume, skip, reschedule or stop where eligible. |
| Review required | A reply, permanent uncertainty or coverage change requires review. |
| Replied, bounced, opted out | A qualifying incoming event terminates further steps. |
| Completed | Every step accepted or was explicitly skipped. |
| Cancelled | Campaign cancellation, suppression, an ineligible previous step or operator stop prevents further automatic steps. |

Enrollment, first jobs and launch consent are transactional. Each enrollment has one initial job and one job per step, with stable IDs and durable transition events. Published versions and step sources are immutable. Editing and archiving affect new enrollment selection. Existing enrollments retain the approved version and attachment references. A skipped step uses the latest accepted parent for threading.

## E · Follow-up authorization and desktop workflow

Due steps use the Phase 4 worker, SMTP transport, account limits, TLS, credential store, rate reservations and uncertainty handling. Before SMTP, the worker attempts mailbox refresh for its claim. The final submission transaction also checks follow-up state, the previously accepted parent, global suppression, account and campaign state, attachments and message size. A qualifying inbox run starts after the current job was claimed, finishes successfully, covers every selected folder and is at most **60 seconds** old at authorization. Missing, stale or failed synchronization releases the claim and defers the job. Workers serialize the submission marker with inbox decisions and suppression changes before writing any message data.

A reply may arrive after the final provider snapshot, or after authorization has already committed. Pigeon cannot atomically combine provider delivery with a local authorization transaction. Future observed replies stop later steps. The SMTP parent ID and ancestor References are stable across proven-safe retries. Providers decide how a thread appears in their own interfaces.

The Inbox shows account health, history scope, filters, conversation history and contact and campaign context. The Sequences workspace shows immutable versions, actual persisted counts, individual enrollment controls and transitions. Campaign metrics use unique accepted recipient addresses as the contacted denominator, and unique confirmed human respondents for the numerator. Automatically generated messages have a separate count.

The new typed IPC commands cover inbox status, configuration, refresh, cancellation, coverage acknowledgment, paginated message and candidate reads, review, opt-out, sequence versions and journey review, enrollment operations, sequence launch, and campaign lifecycle metrics. They use the packaged main-WebView capability. The renderer never receives application-managed credentials or a raw mailbox command interface.

## F · Verification and acceptance status

### Windows production workflow

The verified unsigned x64 build is at 'src-tauri/target/release/pigeon.exe'. An identical copy is at '.tooling/pigeon-phase5-production.exe'. Their SHA-256 is '2d74302e1a135d79d1e77bac0ec39e1807d437d87a3ea601acd37305b684fcea'.

The packaged executable used an isolated synthetic profile and loopback-only SMTP and IMAP with verified TLS. The workflow imported a workbook, configured the test account, created a personalized proposal with a PDF, previewed and published three steps, and explicitly enrolled seven recipients. The loopback SMTP fixture captured seven initial messages. Six injected inbox messages exercised an alternate-address human reply, an out-of-office response, a permanent delivery failure, an opt-out, an unrelated message and an ambiguous weak match.

The monitor recorded one replied, one bounced, one opted out and two review-required enrollments. The other two were eligible. Both due follow-ups deferred during an injected IMAP outage. After IMAP recovered, those two addresses each received two follow-ups through the existing queue. Restart preserved emergency suspension, inbox records and enrollment progress. Explicit resume released the next eligible step without duplicating earlier messages.

Independent MIME inspection confirmed single-recipient envelopes and To headers, distinct IDs per job, previous-message In-Reply-To and ordered References, Unicode content, and SHA-256 equality for the proposal PDF. The app removed both fixture credentials. Controlled transport recorded zero external submissions, zero plaintext SMTP authentication, and zero mutating IMAP commands. The native inbox ignored the injected script and remote image. [Workflow result](../acceptance-evidence/phase-5/e2e4182-windows-acceptance/native-workflow/report.json) · [Protocol verification](../acceptance-evidence/phase-5/e2e4182-windows-acceptance/native-workflow/protocol-verification.json)

The Windows workflow produced ten light and dark screenshots and a sampled recording of the Inbox, sequence and restart flow. A separate production smoke run exercised 20 route and theme combinations and six window layouts. Both recordings decoded successfully. [Light Inbox](../acceptance-evidence/phase-5/e2e4182-windows-acceptance/native-workflow/light-inbox-thread-and-recipient.png) · [Dark enrollment monitor](../acceptance-evidence/phase-5/e2e4182-windows-acceptance/native-workflow/dark-sequence-enrollments.png) · [Workflow recording](../acceptance-evidence/phase-5/e2e4182-windows-acceptance/native-workflow/pigeon-phase-5-native.webm) · [Production navigation smoke](../acceptance-evidence/phase-5/e2e4182-windows-acceptance/production-smoke/report.json)

The final manifest contains 58 verified, read-only artifacts. The six baseline artifacts and all 102 Phase 3 and Phase 4 artifacts also verified. [Evidence manifest](../acceptance-evidence/phase-5/e2e4182-windows-acceptance/manifest.json)

### Automated verification

| Check | Result |
| --- | --- |
| Rust release suite | 66 passed. Four opt-in benchmarks were excluded from the regression count. |
| Vitest | 9 passed. |
| Playwright Chromium | 10 passed. |
| Rustfmt, Clippy with warnings denied, TypeScript and ESLint | Passed. |
| Windows build and WebView2 | Production executable built. Native workflow and navigation smoke passed. |
| Sensitive-data scan | 160 Git-visible paths and five commits checked. Zero high-confidence credential patterns or tracked secret files found. |

The Rust suite covers implicit TLS and STARTTLS, certificate and authentication rejection, read-only UID and selected MIME fetches, partial sync rollback, large and malformed headers, hostile HTML and attachment metadata, duplicate and cross-account message handling, absence of stale or failed-inbox dispatch, uncertainty, suppression, emergency stop, and unauthorized IPC. [Automated evidence](../acceptance-evidence/phase-5/e2e4182-windows-acceptance/automated/)

### Benchmarks

The backend benchmark creates a simulated cohort and verifies idempotent enrollment. It measures one follow-up materialization through the regular acceptance transition, the due query, one 72-message inbox batch, a subsequent correlated reply, bounded pages, cancellation, physical database growth after checkpoint and peak Windows working set. No mail is transmitted by the benchmark.

Times are in milliseconds. The due query and page timings are averages over 100 reads. Queue creation includes step validation and the idempotent launch check. [Backend measurements](../acceptance-evidence/phase-5/e2e4182-windows-acceptance/benchmarks/)

| Enrollments | Launch | Due query | Enrollment page | Inbox batch | Reply | Inbox page | Cancel cohort | Queue one step | SQLite growth | Peak working set |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 10.620 | 0.017 | 0.069 | 24.933 | 10.412 | 0.378 | 13.456 | 3.626 | 102,400 B | 9.84 MiB |
| 1,000 | 29.749 | 0.008 | 0.059 | 26.162 | 6.563 | 0.244 | 33.037 | 5.139 | 561,152 B | 11.41 MiB |
| 10,000 | 277.591 | 0.007 | 0.066 | 14.199 | 6.326 | 0.240 | 280.363 | 2.963 | 5,038,080 B | 12.81 MiB |
| 50,000 | 1,626.384 | 0.021 | 0.078 | 28.286 | 6.595 | 0.580 | 2,749.748 | 7.372 | 25,677,824 B | 15.72 MiB |

The renderer benchmark uses the production WebView2 executable with dispatch suspended, up to 50,000 synthetic inbox records and real enrollment, count and paginated Inbox IPC. Each request returns at most 50 visible rows with one lookahead row. The benchmark records zero submission reservations. The production Inbox and Sequences screens load the paged data during each sample. [Renderer evidence](../acceptance-evidence/phase-5/e2e4182-windows-acceptance/benchmarks/renderer.json)

| Enrollments and inbox records | Launch IPC | Count IPC | Enrollment page IPC | Inbox page IPC | Largest sampled frame gap |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 11.6 ms | 10.1 ms | 7.4 ms | 12.4 ms | 7.5 ms |
| 1,000 | 36.3 ms | 8.1 ms | 9.6 ms | 5.6 ms | 7.1 ms |
| 10,000 | 447.9 ms | 12.1 ms | 6.0 ms | 5.8 ms | 7.3 ms |
| 50,000 | 2,085.4 ms | 39.6 ms | 15.8 ms | 4.7 ms | 7.7 ms |

Launch and bulk cancellation scale with the full cohort. A separate run during parallel Rust compilation measured 9,351.7 ms for the largest launch and a 48.4 ms maximum frame gap during that operation. [Measurements under build load](../acceptance-evidence/phase-5/e2e4182-windows-acceptance/benchmarks/renderer-under-build-load.json)

### Mandatory acceptance gates

| Gate | Verification |
| --- | --- |
| 1. Incremental IMAP sync | Controlled UID search and body section fetch processed later UIDs from the committed checkpoint. |
| 2. Durable checkpoints | The partial-fetch regression reopened the SQLite profile and continued from its committed UID. |
| 3. Safe UIDVALIDITY changes | The reset test rescanned and required review. Reused prior epoch identifiers were rejected. |
| 4. Duplicate incoming messages | Repeated searches, refresh and epoch changes produced unique inbox records and scoped observations. |
| 5. Bounded MIME parsing | Limits on headers, parts, message sections and attachment handling were exercised with synthetic payloads. |
| 6. Isolated incoming HTML | Production HTML viewer used a sandbox and removed the injected script and image. The run had no unexpected WebView requests. |
| 7. Evidence-based correlation | Tests covered direct and reference headers, alternate senders and cross-account isolation. |
| 8. Ambiguity review | The unthreaded Re message held its enrollment for operator review. |
| 9. Human reply stops follow-ups | The alternate-address reply stopped its sequence, including a test with an already claimed step. |
| 10. Automatic response classification | Automated and out-of-office headers produced separate classifications and actions. |
| 11. Permanent bounce state | The structured report updated the accepted delivery to bounced and suppressed the confirmed hard address. |
| 12. Persisted opt-out | The native opt-out stopped its sequence and created global suppression. |
| 13. Immutable sequence definitions | Published snapshots rejected edits in SQLite, and a repeated publish returned the original version. |
| 14. Durable enrollments | Native restart retained all enrolled recipients, states and step jobs. |
| 15. Timing after acceptance | The scheduler tests measured the next due instant from the actual acceptance timestamp. |
| 16. Step deduplication | Launch replay was idempotent and each enrollment and ordinal had one durable job. |
| 17. Shared SMTP queue | Follow-up captures used the same delivery attempts, rate reservations and acceptance transitions as initial messages. |
| 18. Stale or failed inbox blocks delivery | Stale snapshots and a controlled IMAP outage deferred follow-ups without SMTP acceptance. |
| 19. Dispatch-time reply and suppression | Late changes prevented SMTP authorization for a claimed job. |
| 20. Same-thread headers | Independent capture decoding verified previous-message In-Reply-To and ordered References. |
| 21. Account limits and emergency stop | Follow-ups used the shared pacing store and repeated native suspension persisted across restart. |
| 22. Native Inbox and Sequences | Production WebView2 displayed actual inbox, sequence, enrollment and campaign lifecycle records. |
| 23. Large workloads | Backend and renderer measurements covered 100, 1,000, 10,000 and 50,000 recipients. |
| 24. Security and regressions | 66 Rust, 9 Vitest and 10 Chromium tests passed. The production run confirmed sanitized rendering and scoped IPC. |
| 25. Native Windows acceptance | The production executable completed the controlled delivery workflow. |
| 26. Previous evidence intact | Reverified all 56 Phase 4 and 46 Phase 3 retained artifacts after Chromium ran. |
| 27. Zero external email | All SMTP traffic used loopback-only verified TLS and reserved synthetic recipients. |

## Known limitations

- The app supports password-authenticated IMAP over verified implicit TLS or STARTTLS. Folder settings accept ASCII server mailbox names.
- The history window applies to initial scans. Incremental sync continues from committed UIDs and keeps previously observed history on-device.
- Pigeon stores bounded display text and sanitized HTML. It samples rather than archives arbitrary messages and attachments.
- Business-day delays count Monday through Friday, then roll forward into the campaign sending window. Custom holiday calendars are future scope.
- Reply correlation cannot authenticate a human sender. Out-of-office holds require operator review. The application requires an open, online desktop process for polling and dispatch.
- Acceptance uses fixed synthetic workbook and PDF inputs in the isolated controlled profile and a simulated clock. Interactive Windows Save As was verified separately on the Phase 4 production baseline.

## Outstanding blockers

All 27 Phase 5 acceptance gates passed.

## Git status

'main' is four commits ahead of the local 'origin/main' ref. Phase 4 is checkpointed in 'e2e4182'. Phase 5 remains in the local working tree. The changes and evidence remain local.

## Phase 6 implementation plan

1. Define lead statuses and transition rules with user-visible reasons, explicit source evidence, an immutable audit trail and migration tests. Keep human reply and suppression evidence linked to the underlying inbox and delivery records.
2. Implement a deduplicated Leads workspace with bounded search and pagination, campaign and account filters, editable lead status, notes and contact links. Preserve suppression history across deletion and reimport.
3. Add local follow-up tasks with ownership, due dates, completion and rescheduling. Make timezone semantics explicit and preserve manual controls across restart. Reuse the existing sequence timeline for related background actions.
4. Build an operator activity view that links sales notes, manual actions and verified mail signals without exposing message bodies or credentials in diagnostics. Keep automatic intent inference outside the status transition path.
5. Add bounded campaign and lead analytics with documented denominators, distinct event versus recipient counts, and coverage indicators. Use safe local CSV export with formula escaping and explicit destination choice.
6. Verify migration, combined filtering, conflicts, import and export, suppression races, bounce correlation changes, restart and Windows rendering on isolated synthetic data. Record actual performance on the largest supported cohort and retain the native test artifacts.

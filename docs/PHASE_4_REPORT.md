# Pigeon Phase 4 execution report

Windows x64 · Local development build · Synthetic controlled delivery

## Phase 3 baseline and checkpoint

Reran 44 Rust, 9 Vitest and 10 Playwright tests on the Phase 3 source and ran the previously verified production executable in WebView2. The native smoke exercised 20 route/theme combinations and six layouts. A read-only check of the synthetic workspace found one sealed campaign revision, one matching managed asset digest and zero queue tables. The Phase 3 production XLSX import had already passed with a user-selected worksheet. The retained evidence includes the original Phase 3 preparation benchmarks, including 50,000 recipients, and the recovered Phase 2 picker record.

Reviewed the prior 50,000-recipient preparation results. Backend preflight took 2,497.58 ms and finalization took 3,421.64 ms. The separate WebView2 run measured 1,766.1 ms for preflight and 2,342.3 ms for finalization, with a maximum finalization frame gap of 7.6 ms. That run prepared 45,000 eligible recipients after applying suppression. [Phase 3 benchmark results](PHASE_3_REPORT.md#backend-benchmarks)

Phase 3 was committed locally as `9faef3c` above `ff1d16e`. The license blob is `a2fed7461b53a875e3120d7bda73dd6e76b9150f`. The root commit remains `77b8ce36eef033c15770e498262a70fb77aaf278`. The baseline scan checked 117 repository paths without finding credential patterns or tracked secret files. [Retained Phase 3 manifest](../acceptance-evidence/phase-3/9faef3c-baseline/manifest.json)

## Evidence preservation

Playwright writes temporary artifacts to `test-results/playwright`. Native capture and benchmark scratch files use dedicated test directories. `scripts/retain-evidence.mjs` copies selected screenshots, recordings and structured results into exclusive run directories under `acceptance-evidence/phase-N/`. It writes a manifest with source ID, timestamp, executable SHA-256, test outcomes, paths, environment and limitations. Every retained artifact is hashed and set read-only. A second run with the same ID fails rather than overwriting evidence. The verifier recomputes all artifact hashes.

## A · Transactional activation and durable queue

Migration 6 adds dispatch control, delivery accounts, executions, jobs, attempts, rate reservations and operational events. Existing migrations are unchanged. The queue stores one job per eligible frozen recipient and execution. Foreign keys connect each job to the sealed revision and its specific recipient position. SMTP Message-ID, recipient key and ownership references are immutable. A partial unique index permits one sending job per account, and only one attempt can remain open per job.

Launch review checks the exact sealed revision, sender identity, effective rate, attachments and current exclusions. It estimates duration from the configured window, intervals and limits. A digest covers the inputs material to approval, including the identities of recipients suppressed after preparation. Launch creation and materialization commit together. A repeated confirmation key returns the existing execution only for the matching request. A new execution of the same revision needs fresh authorization and shows prior overlap. Unresolved uncertain and sending attempts can block a repeat.

| State | Meaning |
| --- | --- |
| Queued | Eligible work is waiting for the scheduler. |
| Scheduled | Work is planned for a future allowed time. |
| Sending | A worker owns the current attempt. Ownership alone grants no submission permission. |
| Retry waiting | The server definitively did not accept the message, and retry is allowed after backoff. |
| Accepted | The final SMTP reply established acceptance, or an operator recorded external acceptance evidence. |
| Failed | An explicit rejection, configuration problem, validation problem or exhausted retry budget requires review. |
| Uncertain | Pigeon may have crossed the submission boundary and lacks a durable final result. Explicit operator review is required. |
| Suppressed | A global suppression prevented a pending submission. |
| Cancelled | The operator stopped eligible future work or closed an uncertain job. |

Bounce is reserved for a future confirmed, correlated delivery-status notification. Pigeon reports SMTP acceptance independently of inbox delivery or reading.

## B · SMTP transport and submission boundary

The transport builds MIME and typed SMTP commands with Lettre 0.11.26 and uses Pigeon's native-tls session I/O. Lettre provides Unicode MIME headers and filenames, multipart encoding and structured envelope commands. Testing the standalone Lettre client found that its implicit TLS path could report certificate rejection as a general connection error. Pigeon's existing connector applies a deadline before initiating TLS and retains distinct certificate/hostname and I/O classifications. The SMTP dialog is explicitly staged. A normal capture server such as Mailpit is suitable for happy-path inspection. The acceptance harness uses a loopback-only scripted server to exercise drops, delayed final responses and explicit failures. [Lettre](https://docs.rs/lettre/latest/lettre/) · [Mailpit SMTP configuration](https://mailpit.axllent.org/docs/configuration/smtp/) · [SMTP specification](https://www.rfc-editor.org/rfc/rfc5321)

Each message uses one SMTP recipient and one To address. It reproduces the sealed subject, plain text, HTML, sender and Reply-To. MIME attachments are assembled from bytes verified against the sealed asset digest. The transport checks actual MIME length and any numeric SMTP SIZE limit. The stable logical Message-ID and date remain consistent across proven-safe retries. The server may still accept a duplicate if the operator authorizes resending an uncertain attempt.

The worker completes verified TLS, authentication and envelope negotiation first. After the server accepts DATA, it verifies the managed blobs again. One transaction checks owner, campaign, account, global dispatch, sender configuration, suppression, frozen eligibility, message size, schedule and counters. That transaction stores the submission-risk marker and durable rate reservation. Only then can the worker write any message bytes. A stop committed before this authorization prevents submission. A stop after authorization can leave an in-flight transfer to resolve. Cancellation changes pending jobs and preserves the evidence for any attempt that already crossed the boundary.

| Wire evidence | Result |
| --- | --- |
| Final SMTP 250 after DATA | Accepted. Persist attempt, timestamp, code and a bounded provider queue identifier where recognized. |
| Explicit temporary SMTP rejection or connection failure before the marker | Retry with bounded exponential backoff. Uses a 60-second base and at most five transient failures per retry sequence. Account-wide temporary replies also apply a persistent cooldown. |
| Explicit permanent rejection, unavailable password, certificate or hostname failure | Failed. Configuration and authentication failures pause the affected account. |
| Lost, malformed or delayed final reply after the marker | Uncertain. The automatic scheduler skips it. |
| SMTP acceptance followed by a database failure | The marker protects the job. Recovery treats it as uncertain unless an accepted result had committed. |

## C · Scheduler and account rates

An injectable clock drives local scheduling. Ordinary installations use the workstation clock. The controlled profile accepts a simulated clock only in an explicitly chosen temporary workspace. Windows and scheduled start use bundled IANA timezone data. Ambiguous opening times choose the earlier occurrence and ambiguous closing times choose the later one. A skipped opening advances conservatively into the allowed window. Overdue jobs still pass new window, pacing and suppression checks.

Default unconfigured account limits are 20 per account-local day, 10 per rolling UTC hour and 120 seconds between authorized submissions. Account overrides can tighten or replace the default account rate. Each launch applies the stricter account and prepared campaign rate. The first launch assigns the account counter timezone, which remains stable across campaigns. Rate reservations persist even on ambiguous outcomes and drive hourly and daily counts after restart. One app worker and a database ownership constraint prevent simultaneous submission for the same account. A backward clock jump outside tolerance suspends dispatch.

The desktop process must be open and online. Closing the main window stops new authorizations and exits the app. On startup, dispatch is suspended and unresolved attempts are recovered under the exclusive profile lock. Explicit resume is required. This also prevents a copied or restored workspace from silently resuming a historical execution.

## D · Campaign monitor and Activity

The Campaigns workspace offers launch review, repeat confirmation, execution history, actual queue counts, status, next eligible time and account health. The monitor pages 50 jobs at a time and provides recipient search, state filters and attempt history. Operators can pause, resume, cancel, reconcile uncertainty and approve a retry. The workspace header exposes emergency stop and explicit resume. Activity reads persisted redacted events. Diagnostic export uses a native save dialog and contains at most 1,000 recent events with timestamps, IDs, categories, severity and response codes.

## E · Recovery and security

An open attempt without a boundary is released on restart, cancelled if the execution was cancelled, or suppressed if it is now suppressed. An open attempt with a boundary becomes uncertain. SMTP accepted jobs are terminal during recovery. Manual reconciliation has its own audited event and preserves the original attempt history. Tests injected failed queue inserts, failed rate reservations, failed cancellation and failed acceptance persistence. Failed writes rolled back their transactions and recovery classified the interrupted attempts from the durable markers.

The production app accepts the controlled CLI configuration only for an existing temporary directory named `pigeon-delivery-<uuid>`. Its private CA is used only for the current process's loopback connection and still requires hostname verification. The profile blocks non-loopback SMTP targets and non-synthetic recipient addresses. Synthetic workbook and PDF filenames within that profile use the normal parser and attachment importer. The Phase 3 production picker verification covers the interactive picker itself. Test credentials are synthetic and stored through Windows Credential Manager. Delivery IPC acts on workspace IDs and validates the calling origin, WebView and command capability. The final sensitive-data scan checked 137 repository paths and four Git commits for secret files and high-confidence credential patterns. It found zero matches.

## F · Verification and native evidence

### Automated verification

| Check | Result |
| --- | --- |
| Rust release suite | 55 passed, 3 opt-in benchmarks excluded |
| Expanded delivery fault suite | 10 passed, queue benchmark excluded |
| Vitest | 9 passed |
| Playwright Chromium | 10 passed |
| Rustfmt, Clippy with warnings denied, TypeScript and ESLint | Passed |
| Phase 3 evidence integrity after Chromium rerun | 46 retained artifacts verified |

The protocol suite verified TLS and hostname rejection, STARTTLS, failed authentication, a silent server, connection refusal, disconnection before DATA and during transfer, explicit 451 and 550 replies, and missing and delayed final responses. The storage suite verified exclusive ownership and restart, persisted limits and suppression, rollback and absence of automatic replay. [Automated verification evidence](../acceptance-evidence/phase-4/9faef3c-windows-acceptance/automated/)

### Windows production acceptance

The unsigned local Windows x64 executable is `src-tauri/target/release/pigeon.exe`. Its SHA-256 is `a4e28578bbc34fb071cebfc8e84648460a49abfa66f719c14edc56dd9ce3c611`. The acceptance run used a fresh controlled workspace, verified loopback TLS, synthetic `.test` identities, Windows Credential Manager and a simulated clock. The workflow imported a workbook, configured the sender, personalized a template, attached a PDF, prepared a revision, reviewed recipient previews and explicitly launched it. The monitor showed pause, resume, late suppression, 451 retry, 550 permanent failure, and uncertainty after a missing final reply.

The loopback server captured six DATA bodies. It returned four final acceptances, returned one temporary rejection, and closed one connection without a final reply. The permanent rejection occurred before DATA and the suppressed address had no SMTP submission. After emergency stop and restart, Pigeon preserved the hold and replayed neither accepted nor uncertain jobs. The operator recorded acceptance for the uncertain job using the fixture capture. The retry reused the original Message-ID. The monitor ended with five accepted jobs, including one manually reconciled result, one failed job and one suppressed job.

An independent MIME parser matched all six captured subjects, plain-text and HTML alternatives against the frozen previews. It also verified Unicode, From and Reply-To, one envelope recipient and one To header per message, zero CC/BCC headers, and the SHA-256 of the Unicode-named PDF. The acceptance report recorded zero external submissions, plaintext authentication exchanges, unexpected WebView requests or page errors. The synthetic credentials were removed through the app. [Native workflow result](../acceptance-evidence/phase-4/9faef3c-windows-acceptance/native-workflow/report.json) · [MIME verification](../acceptance-evidence/phase-4/9faef3c-windows-acceptance/native-workflow/controlled-mime-verification.json)

The controlled run saved ten screenshots in both themes and a sampled WebView2 recording spanning the workflow and restart. A separate packaged-app smoke test verified all ten routes in both themes, six layouts and preference persistence after a graceful Windows close and relaunch. Both recordings decoded successfully. The manifest verified all 56 retained Phase 4 artifacts. [Light launch review](../acceptance-evidence/phase-4/9faef3c-windows-acceptance/native-workflow/light-launch-confirmation.png) · [Dark attempt history](../acceptance-evidence/phase-4/9faef3c-windows-acceptance/native-workflow/dark-uncertain-attempt.png) · [Recording](../acceptance-evidence/phase-4/9faef3c-windows-acceptance/native-workflow/pigeon-phase-4-native.webm) · [Production smoke](../acceptance-evidence/phase-4/9faef3c-windows-acceptance/production-smoke/report.json) · [Evidence manifest](../acceptance-evidence/phase-4/9faef3c-windows-acceptance/manifest.json)

### Queue benchmarks

The backend samples use synthetic sealed campaigns and a simulated clock. Creation times cover queue materialization. Scheduler and page times are per-query averages. Database growth is the physical SQLite file delta after checkpoint, so SQLite page reuse affects the result. Peak memory is the benchmark process's Windows peak working set. Recovery measures reopening a queue with one unresolved marked attempt. [Backend measurements](../acceptance-evidence/phase-4/9faef3c-windows-acceptance/benchmarks/)

| Recipients | Queue creation | Job acquisition | Scheduler query | Monitor page | Recovery | SQLite growth | Peak backend working set |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 3.761 ms | 2.016 ms | 0.055 ms | 0.109 ms | 3.339 ms | 0 B | 9.22 MiB |
| 1,000 | 7.048 ms | 2.165 ms | 0.022 ms | 0.129 ms | 2.140 ms | 20,480 B | 10.29 MiB |
| 10,000 | 74.144 ms | 1.689 ms | 0.050 ms | 0.513 ms | 3.483 ms | 151,552 B | 13.17 MiB |
| 50,000 | 554.866 ms | 0.974 ms | 0.019 ms | 2.086 ms | 8.957 ms | 884,736 B | 14.51 MiB |

The WebView2 benchmark measures IPC latency and maximum animation-frame gap for queue creation, persisted monitor totals and the first monitor page. Each page returned 50 jobs and one lookahead row. Dispatch remained suspended and the benchmark recorded zero submission reservations. [Renderer measurements](../acceptance-evidence/phase-4/9faef3c-windows-acceptance/benchmarks/renderer.json)

| Recipients | Queue IPC | Largest gap | Monitor totals IPC | Largest gap | Monitor page IPC | Largest gap |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 8.3 ms | 7.0 ms | 4.5 ms | 7.0 ms | 4.2 ms | 7.0 ms |
| 1,000 | 9.9 ms | 7.0 ms | 4.2 ms | 7.0 ms | 3.9 ms | 7.0 ms |
| 10,000 | 80.4 ms | 7.1 ms | 7.3 ms | 7.0 ms | 8.7 ms | 7.0 ms |
| 50,000 | 836.8 ms | 7.2 ms | 16.8 ms | 7.0 ms | 23.0 ms | 7.1 ms |

### Mandatory acceptance gates

| Gate | Evidence |
| --- | --- |
| 1. Transactional persistent queue | Injected job insert failure rolled back the execution and all jobs. |
| 2. Duplicate launch prevention | Repeated confirmation returned the existing execution. A repeat required new review and approval. |
| 3. Controlled SMTP | Four final 250 replies observed in the production workflow. |
| 4. One message per recipient | Captures verified one envelope and one To address per message. |
| 5. Frozen personalized MIME | Parser verified all six captured subjects and alternative bodies against the revision previews. |
| 6. Attachment integrity | Corrupt or missing assets blocked dispatch. Captured PDF bytes matched the approved SHA-256. |
| 7. TLS and credentials | TLS and hostname faults failed closed. Verified STARTTLS, system credential storage and cleanup. |
| 8. Persistent account limits | Restart retained pacing reservations. Shared hourly and daily limit tests passed. |
| 9. Deterministic schedules | Simulated dates covered daylight-saving changes and missed windows. |
| 10. Pause, resume and cancel | Native pause and resume held or released dispatch. Injected cancellation failure rolled back. Retrying cancellation blocked the claimed job. |
| 11. Dispatch-time suppression | A late suppression blocked the queued address. A separate test suppressed a claimed job before its boundary. |
| 12. Failure classification | Explicit 451 retried under the original Message-ID. Explicit 550 ended automatic retry. |
| 13. Uncertain delivery | Partial transfer, missing and delayed final replies produced uncertainty. Native reconciliation preserved attempt history. |
| 14. Crash recovery and no replay | Post-acceptance persistence failure recovered as uncertain. Committed acceptance and unresolved uncertainty stayed out of automatic claims. |
| 15. Persisted emergency suspension | Native restart remained suspended and required explicit resume. |
| 16. Unauthorized IPC | Delivery IPC rejected a remote origin and unprivileged WebView. Native filesystem IPC outside the allowlist was denied. |
| 17. Large queues | Backend and native renderer measured all four sizes up to 50,000 recipients. |
| 18. Regressions | 55 Rust, 9 Vitest and 10 Chromium tests passed. |
| 19. Native Windows acceptance | The packaged Windows executable passed the controlled delivery workflow and separate navigation smoke. |
| 20. Acceptance evidence | Phase-specific read-only artifacts are indexed by SHA-256. Earlier Phase 3 evidence survived subsequent test runs. |
| 21. Zero real outbound email | All protocol submissions used loopback endpoints and synthetic recipients. |

## Known limitations and outstanding blockers

- The worker submits sequentially. Throughput follows account and campaign policy.
- SMTP acceptance is the strongest status available from this phase's outbound transport. Provider-specific delayed submission cues beyond SMTP codes and the configured cooldown remain a future integration concern.
- A scheduled campaign can wait if the workstation is offline. If the provider already accepted an authorized message, neither cancellation nor emergency stop can retrieve it.
- The current build uses same-day business windows. Phase 5 will add inbound classification and correlated bounce records.
- The diagnostic export data fields were reviewed and the native Activity data passed redaction checks. The Windows Save As interaction remains outside scripted acceptance.
- No blockers remain for the Phase 4 acceptance gates.

## Git status

`main` is three commits ahead of the local `origin/main` ref. Phase 3 is checkpointed in `9faef3c`. Phase 4 is present as local working-tree changes. No Git push or release publication occurred.

## Phase 5 implementation plan

1. Define an `InboxSource` contract for verified TLS IMAP with credentials read from the OS store, bounded pages and redacted error codes. Give inbox polling and sending separate account state and rate controls.
2. Add immutable observed-message and synchronization records scoped to account, folder, UIDVALIDITY and UID. Commit observation batches with cursors atomically. On UIDVALIDITY changes, reset verification coverage and recover history without duplicating observed records.
3. Correlate replies with stable outgoing Message-ID, In-Reply-To and References. Validate sender and mailbox identity. Route conflicting matches, auto-replies and weak matches to review. Preserve provenance and reasoning without logging private message content.
4. Parse delivery-status notifications using structured DSN fields, including action, status and original recipient. Distinguish temporary events from confirmed permanent bounces. Transition only an accepted job with corroborating evidence. Suppress hard address failures through the existing global suppression path.
5. Add consent-aware opt-out and manual response handling with the global suppression transaction. Stop follow-ups across affected campaigns as soon as a qualifying reply, confirmed bounce or opt-out is recorded.
6. Build immutable sequence versions and enrolled step snapshots. Reuse the same recipient eligibility, delivery lease, submission marker and attempt evidence. Give follow-ups a fresh inbox high-water check before authorization. Preserve an explicit stop and operator review state.
7. Test controlled IMAP/TLS, paging, UID resets, stale sync, forged correlation, malformed DSN, auto-replies, restart, rate limits and reply-vs-submit races. Keep development and acceptance limited to controlled endpoints and synthetic data.
8. Gate any provider OAuth or live pilot separately. Verify scopes, provider policies, content and consent before authorizing external use.

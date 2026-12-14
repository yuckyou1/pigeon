# Email engine, inbox synchronization, and follow-ups

Phase 4 implements durable outbound SMTP. Phase 5 adds generic IMAP synchronization, bounce processing and automated follow-ups. Provider OAuth remains separate. [Phase 4 report](PHASE_4_REPORT.md) · [Phase 5 report](PHASE_5_REPORT.md)

## Transport and sender policy

Phase 4 starts from a Phase 3 sealed campaign revision and its ordered recipient snapshots. Use its recorded renderer version and frozen context to reproduce reviewed content. Revalidate live account credentials, current provider policy, managed attachment integrity and global suppression as close to submission as possible. An explicit Phase 4 activation must create the durable queue with a unique revision-scoped confirmation key. [Phase 3 handoff](PHASE_3_REPORT.md)

The Rust sender combines Lettre MIME and envelope commands with Pigeon's verified native TLS connector. Each submission uses one immutable message snapshot, one account identity and one envelope recipient. Results distinguish explicit acceptance, proven rejection, failure before submission and an ambiguous outcome. STARTTLS must succeed before authentication. Authentication failures pause the account, surface a local diagnostic and preserve queue state. Phase 5 inbox adapters will return bounded pages with stable identifiers and cursor semantics.

The desktop worker submits sequentially and SQLite enforces one active attempt per account. Default application limits are 120 seconds between submissions, 10 per rolling hour and 20 per account-local calendar day. Campaigns default to weekdays 09:00–17:00 in their configured IANA timezone. The worker applies the stricter account and campaign policy, together with current SMTP cooldowns. Pigeon's counters cover the current workspace. Provider limits also apply to traffic from other clients.

## Job state machine

```mermaid
stateDiagram-v2
    [*] --> queued
    queued --> sending: guarded claim
    queued --> scheduled: wait for allowed window
    scheduled --> sending: eligible and claimed
    queued --> suppressed: recipient suppressed
    queued --> cancelled: operator stops pending work
    retry_wait --> sending: backoff elapsed and eligible
    retry_wait --> cancelled: operator stops pending work
    sending --> queued: safe pre-submit release
    sending --> retry_wait: transient proven nonacceptance
    sending --> failed: permanent failure or retry budget exhausted
    sending --> accepted: final SMTP 250
    sending --> uncertain: submission possible and outcome unavailable
    accepted --> bounced: reserved for Phase 5 DSN
    uncertain --> accepted: acceptance evidence
    uncertain --> cancelled: close the unresolved job
    uncertain --> queued: operator confirms resend risk
    failed --> queued: explicit safe requeue
```

| State | Operator meaning |
| --- | --- |
| `queued`, `scheduled`, `retry_wait` | Waiting for schedule, backoff or account and campaign controls. |
| `sending` | A worker owns an attempt. Before final submit authorization, it may still be safely released. |
| `accepted` | Final SMTP `250` after message data or documented external acceptance. Keeps provider evidence and the durable time. |
| `failed` | Definitively rejected, failed before submission, or safe retries exhausted. Record the classification and repair action. Requeue only an explicitly eligible failure with valid current snapshot and review where appropriate. |
| `bounced` | Reserved for a correlated terminal delivery failure after acceptance in Phase 5. |
| `uncertain` | The external system might have accepted the message. Block automatic retry and later steps. Provider records, protocol receipts or trusted mailbox evidence may reconcile the state. Missing evidence alone cannot release an uncertain job. Closing it preserves the audit. |
| `suppressed` | The global suppression list blocked a pending submission. |
| `cancelled` | A pending send was stopped or an uncertain attempt closed. The event trail records the reason. |

Acceptance requires the final reply that follows the message data. Pigeon persists the marker after receiving `354` for `DATA` and before writing any message bytes. A lost final reply might hide acceptance. An operator-authorized resend can create a duplicate even when it uses the original Message-ID. [SMTP specification](https://www.rfc-editor.org/rfc/rfc5321)

## Scheduling and recovery

1. **Reconcile first.** After profile lock and migration, recover stale attempts before workers start. If the previous worker cannot submit and the marker is clear, return the job to the queue or cancel it based on current eligibility. A set marker without a durable outcome becomes `uncertain`. An accepted result and its event commit together with any enrollment transition. Lost process ownership is established through the profile lock and worker completion, never lease expiry alone. On an in-process timeout, cancel and close the transport and wait for worker acknowledgement before treating any cleared-marker job as reusable.
2. **Select and claim.** Compute the next eligible instant in UTC using the immutable launch context, current tighter account controls, account cooldown, business window, intervals and limits. Select due jobs in stable order (`eligible_at_ms`, ID), fairly across accounts. Claim one under a short immediate transaction, acquire account ownership and create an attempt. If the app slept, re-evaluate the current window and budgets on resume. Do not burst the backlog.
3. **Authorize submission.** Complete local preparation and validate attachment hashes, identity and keys. For follow-ups, obtain the inbox barrier described below. Immediately before crossing the external submission boundary, perform one short transaction that rechecks profile and lease generation, account and campaign pause state, recipient suppression, enrollment state, sync barrier, and budgets. Set the marker and authorization time together. Pause, suppression, cancellation and authorization serialize on that transaction. When a stop wins, submission is prevented. When authorization wins, report the attempt as already in progress and finish or reconcile it. Use monotonic timers for in-process waits and persisted UTC for restart. Pause dispatch on a detected clock anomaly that could loosen a budget until the clock is validated.
4. **Record and schedule.** Persist outcome and audit event with generation-guarded transitions. Authorizations consume rate budget including uncertain attempts. Proven transient failures use exponential backoff with a one-minute base and a five-failure limit, subject to provider cooldown and scheduling policy. Definitive authentication and certificate problems pause the account for remediation. A permanent SMTP rejection ends automatic retries. The history keeps the SMTP code and a sanitized category.
5. **Quit and recover.** Closing the desktop window stops future authorizations. An unfinished attempt with possible submission is recovered as uncertain. Startup holds dispatch pending explicit resume, including when opening a previously copied or restored workspace. A restored snapshot may predate later submissions and requires manual reconciliation against provider evidence.

The hourly count is a rolling 60-minute UTC window and the daily count starts at the account-local midnight boundary. Business days are configured weekdays. The first version excludes custom holiday calendars. Nonexistent local times advance to the first valid instant inside the permitted window. During a fold choose the earlier instant for opening and the later one for closing, with an exclusive closing endpoint. Normalize overnight windows by rejecting them in the first UI. Delay from the previous accepted time in the sequence zone using the selected calendar or business-day rule, then roll forward to the next permitted dispatch slot. Define zero-day delays as eligible after acceptance and still subject to the sync barrier and account pacing.

| Failure scenario | Expected action |
| --- | --- |
| Network unavailable before committing bytes | Release or retry when nonacceptance is proven. Keep pacing across restart. |
| Connection lost during or after possible commit | Mark uncertain. Account or mailbox evidence may resolve it. |
| Crash after confirmed response before DB commit | Recover as uncertain unless authoritative evidence resolves it. Never reconstruct acceptance from local memory. |
| Duplicate launch, worker tick, or sync page | Return existing launch or no-op through uniqueness, generation checks, and transactionally advanced cursors. |
| Disk full or DB missing/corrupt | Stop authorizing new submissions. Preserve evidence in the durable DB if available. On restart, a prior submission marker with no outcome gates retry. |
| Missing attachment or credential | Hold account or job before submission and surface the repair. No plaintext credential fallback. |
| Provider limits or workstation sleep | Apply cooldown and current budgets. Recompute local schedules, once awake, before processing overdue work. |

## Inbox synchronization and correlation

The Windows implementation scans at most 96 messages and 40 UID searches per run. It stores the mailbox epoch, per-folder high-water mark and the last committed UID. A fresh follow-up check starts after the job's claim, completes all configured folders and expires 60 seconds after its start. Account changes, restart, failed or incomplete refresh and uncertain coverage clear the barrier. [Phase 5 report](PHASE_5_REPORT.md)

- IMAP stores `(account, folder, UIDVALIDITY, UID)`. Select configured inbound folders, determine a finite high-water UID for the run, and fetch new UIDs in bounded pages. Use UID commands and never treat message sequence numbers as stable IDs. A successful barrier requires all tracked folders through their high-water marks and committed classifications. An empty mailbox or absent UID ranges are valid. On changed UIDVALIDITY, invalidate the barrier and rescan a bounded relevant history with deduplication. Keep follow-ups paused until coverage of the earliest relevant outstanding send is established or a user resolves the gap. Provider APIs use documented history/delta cursors and full resync after cursor expiration. [IMAP](https://www.rfc-editor.org/rfc/rfc9051) · [Gmail sync](https://developers.google.com/workspace/gmail/api/guides/sync)
- Correlate scoped provider thread IDs and exact `In-Reply-To`/`References` to stable outgoing Message-IDs. Validate account context and sender/recipient relationship or trusted DSN evidence. A conflicting match enters review. Repeated headers, forwarded replies, aliases and thread splits require care. Address and subject are candidate hints for manual association. For a referenced outbound parent, reuse the thread subject family and build `In-Reply-To`/`References` from the accepted prior message. Gmail threading additionally uses provider thread ID and matching subject per API rules. [Internet message format](https://www.rfc-editor.org/rfc/rfc5322) · [Gmail threads](https://developers.google.com/workspace/gmail/api/guides/threads)
- Parse structured DSNs using per-recipient `Action`, `Status`, and original message headers where available. Validate the association before bounce or suppression effects. Classify automated replies and out-of-office using `Auto-Submitted` and corroborating provider/MIME signals. A confidently benign auto-response can leave the enrollment active. An ambiguous reply, uncertain out-of-office classification, unverified unsubscribe, or apparent match with conflicting evidence pauses affected candidates for review. Manual association and classification are audited and idempotent. [Delivery status notifications](https://www.rfc-editor.org/rfc/rfc3464) · [Auto-response conventions](https://www.rfc-editor.org/rfc/rfc3834)
- Immediately before each automated follow-up, run a coalescible inbox check that starts for that due dispatch and finishes within a bounded freshness window (60 seconds proposed). The committed generation must cover the enrollment's tracked inbox folders and acceptably complete cursor history. Expire the barrier on sync error, cursor reset, account reconfiguration, or loss of freshness. Recheck it at authorization. This establishes a checked high-water mark. A reply arriving after the provider snapshot can still race with dispatch. Indicate the last verified sync in the UI and stop future work immediately after a qualifying new message is observed.

## Follow-up enrollment state machine

| State | Transitions |
| --- | --- |
| `active` | On accepted step, atomically advance and create at most one next-step job, or complete if none remain. Guard advancement by current enrollment state so acceptance of an already authorized attempt cannot restart a stopped sequence. Transient inbox failure keeps it active and defers dispatch. Uncertain submission or classification moves to `review`. |
| `review` | Block automated work until the operator resolves evidence. A plausible continuing enrollment can resume with current schedule and fresh sync. A confirmed stop reason goes to `stopped`. |
| `stopped` | Enter after human reply, verified opt-out, permanent bounce, or manual stop. Cancel pending jobs and prevent new authorizations. Preserve attempts already past authorization. |
| `completed` | All steps accepted or manually skipped. Keep the timeline for later replies or bounces. |

Skip and reschedule update the pending job and enrollment with a revision check, obey eligibility controls, and append activity. A skip schedules the next step from the skip time and threads against the latest accepted message. A stopped enrollment is terminal for its launch. Opt-out and permanent address failures propagate global suppression by address. Ordinary human replies stop the matched conversation or affected enrollments established by review. If authoritative reconciliation confirms a previously uncertain job after a stop, record the outcome without scheduling further work. Test SMTP/IMAP, Gmail API adapter behavior, and system restart using synthetic fixtures and controlled endpoints. [Acceptance criteria](ACCEPTANCE_CRITERIA.md)

## OAuth integration and distribution gates

| Provider | Proposed path and gate |
| --- | --- |
| Generic | SMTP/IMAP over verified TLS, provider-approved passwords or app passwords. Support varies by provider and policy. Health tests authenticate and check protocol access without sending mail. A separate confirmed test-send flow uses a controlled recipient. [Google app password requirements](https://support.google.com/accounts/answer/185833) |
| Gmail | Prefer Gmail API over generic XOAUTH2 for the public connector. Request `gmail.send` for a send-only flow. Reply and bounce classification needs additional read access, likely restricted `gmail.readonly`; assess a narrower design against DSN and content requirements. Gmail IMAP/SMTP XOAUTH2 ordinarily requires broad `https://mail.google.com/`. Google classifies `gmail.send` as sensitive and `gmail.readonly` as restricted. Complete project/consent-screen setup, domain and public policies, requested-scope justification, Limited Use commitments and verification. Confirm applicability of the restricted-scope security assessment with Google for the actual data flows, particularly any server storage or transfer. Local-only storage does not settle verification. Test-mode users and token restrictions are pilot constraints and are not a public distribution path. [Gmail scopes](https://developers.google.com/workspace/gmail/api/auth/scopes) · [Gmail XOAUTH2](https://developers.google.com/workspace/gmail/imap/xoauth2-protocol) · [Google verification](https://support.google.com/cloud/answer/13463073) · [Google user data policy](https://developers.google.com/terms/api-services-user-data-policy) |
| Microsoft | Future Entra public-client registration. Decide supported tenant and personal account types, redirect URI and consent model. Prefer delegated Graph `Mail.Send` and the narrowest read permission that supports actual correlation/classification. Compare delegated IMAP and SMTP AUTH permissions for tenants that allow those protocols. Verify tenant policy, admin consent requirements, and delegated access on supported accounts before distribution. [Microsoft auth code flow](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-auth-code-flow) · [Graph permissions](https://learn.microsoft.com/en-us/graph/permissions-reference) · [Exchange OAuth](https://learn.microsoft.com/en-us/exchange/client-developer/legacy-protocols/how-to-authenticate-an-imap-pop-smtp-application-by-using-oauth) |

Use the system browser, authorization code with S256 PKCE, random state, and a provider-approved loopback callback bound to a loopback interface on an ephemeral port where supported. Validate redirect, state, and provider, accept a single callback with a short expiry, and close the listener. Register distribution-specific public client IDs with an identified maintainer. Review any provider-supplied desktop client value as distributable only with explicit provider guidance. No shared confidential secrets in source, builds, or frontends. Keep refresh tokens in the OS credential store, and keep access tokens in Rust memory when feasible. Test cancellation, refresh rotation and revoked access before enabling the connector. [Native-app OAuth BCP](https://www.rfc-editor.org/rfc/rfc8252) · [Google desktop OAuth](https://developers.google.com/identity/protocols/oauth2/native-app)

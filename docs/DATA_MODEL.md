# SQLite data model

Status: proposed in Phase 0. This is a logical schema and migration contract. Phase 1 implements the bootstrap tables only. Later migrations are introduced with their owning features.

## Conventions and bootstrap

- Use SQLite `STRICT` tables with opaque application-generated IDs (`TEXT`), UTC epoch milliseconds (`INTEGER`), and explicit foreign keys. Booleans use `INTEGER CHECK (... IN (0, 1))`. Store local schedule semantics separately as IANA timezone, local wall time, and weekdays. Schema-changing migrations carry ordered versions and checksums.
- Enable `foreign_keys=ON` on every connection and verify it. Use parameterized SQL and allowlisted sort columns. Use `ON DELETE RESTRICT` on historical references unless a documented privacy operation explicitly removes them. Cascade only disposable child configuration or join rows. Index foreign keys used for joins or deletion.
- Store original display email and a separate `email_key`. Trim surrounding whitespace, validate one mailbox, canonicalize the domain with IDNA and lowercase it, and use an ASCII case-folded local part for conservative suppression and duplicate detection. Preserve the supplied delivery spelling. This is a product deduplication policy, so surface collisions for review. Preserve `+` tags and dots, and initially reject SMTPUTF8 local parts with a clear import reason. Any later identity-rule migration must carry existing suppression keys forward safely.

| Phase 1 table | Proposed columns and constraints |
| --- | --- |
| `schema_migrations` | `version INTEGER PRIMARY KEY`, `name TEXT NOT NULL`, `checksum TEXT NOT NULL`, `applied_at_ms INTEGER NOT NULL`. Create it within the bootstrap transaction when absent. Compare applied prefix and checksums before writing. |
| `workspace_preferences` | `id INTEGER PRIMARY KEY CHECK (id = 1)`, `theme TEXT NOT NULL CHECK (theme IN ('system','light','dark'))`, `updated_at_ms INTEGER NOT NULL`. Seed one `system` row. Typed, additive migrations introduce schedule and notification settings later. |

Transactionally apply each migration and history row. Restarting reruns only unapplied migrations. Before a later upgrade, stage a backup. Test original fixtures, migration failure, repeat startup, a future-version database, and checksum drift. The runtime refuses writes or workers when schema validation fails.

## Contacts, accounts, and content

| Table group | Proposed shape and relationship |
| --- | --- |
| `contacts` | `id`, `email`, `email_key UNIQUE`, `first_name`, `last_name`, `organization`, `position`, `website`, `location`, `phone`, `notes`, `lead_status`, `created_at_ms`, `updated_at_ms`, `archived_at_ms`, `revision`. Archive removes from normal lists. A privacy deletion scrubs or deletes personal data and named snapshots according to retention policy. |
| `contact_lists`, `contact_tags`, `list_members`, `tag_members` | Lists/tags have IDs and normalized unique labels per workspace. Membership uses composite `(list_id, contact_id)` or `(tag_id, contact_id)` primary keys and inverse indexes for contact views. |
| `custom_field_definitions`, `custom_field_values` | Stable, unique variable key and declared type per definition. Values keyed by `(contact_id, field_id)` with validated typed serialization. Archived definitions remain resolvable by prior snapshots. |
| `contact_sources`, `import_runs`, `import_issues` | Contact source and optional eligibility/consent record, import run metadata, row number, field and structured reason. Keep source previews and row snippets short-lived. Unique client confirmation token with request digest makes import submission idempotent. |
| `suppressions`, `suppression_events` | `email_key` primary key, reason, origin, time and audit link. Separate active state from history. Manual removal is an explicit audited change with eligibility review. Contact deletion may retain the minimum suppression key only where retention is justified. |
| `email_accounts`, `account_schedules` | Account ID, provider kind, sender and verified reply-to addresses, protocol hosts/ports/TLS, auth mode, health, pause, and opaque keyring slot IDs and state (`pending`, `ready`, `missing`, `deleting`). Schedule row has IANA zone, local window, allowed weekdays, interval and hourly/daily limits. Credential material stays in the OS store. |
| `templates`, `template_versions`, `signatures` | Templates point to a current immutable version by `(template_id, revision)` and hold title/archive state. Versions store subject, plain/rich body representation, variables and fallback rules, sanitizer version and time. Signatures are account scoped and copied into confirmed message snapshots. |
| `attachment_blobs`, `template_attachments`, `launch_render_attachments`, `message_attachments` | Blobs keyed by content ID/unique SHA-256 with `size_bytes`, media type, internal relative name and creation time. References carry a display filename and ordered position. Constrain owner/position uniqueness. GC derives reachability from references plus backup pins under the shared lifecycle lock. |

## Campaigns and delivery

### Phase 3 preparation schema

Migrations 4 and 5 implement local campaign preparation. The delivery schema below describes Phase 4 and later work.

| Tables | Relationship and lifetime |
| --- | --- |
| `templates`, `template_versions` | A template has a mutable name, category, tags and autosaved draft with optimistic revision checks. Explicit version creation freezes source, signature selection, renderer version and ordered attachment references. Restoring an older version creates a new version. Campaigns restrict deletion of referenced template versions. |
| `signatures` | Signatures belong to email accounts. A partial unique index permits one default per account. Campaign preparation freezes the selected signature body and name. |
| `attachment_blobs`, `attachment_limits` | Blobs are keyed by SHA-256 and store detected type, original basename, byte length and timestamps. Limits cover file and estimated MIME size. Four attachment reference tables retain display names and positions per draft or version. |
| `campaigns`, `campaign_audiences`, `account_preparation_limits` | Drafts have optimistic revisions and a persistent builder step. Audience rules describe list, tag, contact, filter and exclusion selections. Preflight combines account and campaign limits. |
| `campaign_validation_results`, `campaign_validation_recipients` | A validation records its draft revision, digest, timestamp, issue counts, audience totals and paginated recipient reasons. Saving a draft clears its previous result. |
| `campaign_revisions`, `campaign_recipients` | A sealed revision freezes content, signature, sender identity, audience rules, validation and schedule. Each recipient freezes the address, eligibility reasons and values for referenced variables. A partial unique index enforces one eligible recipient per email key and revision. Triggers protect sealed metadata, recipients and attachment references. |

The digest covers renderer inputs, limits, asset metadata, ordered recipients and their selected values. Finalization verifies the active draft against the approved digest before sealing within one SQLite transaction. Retries with the same campaign, draft revision and digest return the same prepared revision. [Phase 3 report](PHASE_3_REPORT.md)

### Implemented Phase 4 delivery schema

| Tables | Guarantees |
| --- | --- |
| `dispatch_control`, `delivery_accounts` | Persist emergency suspension, a monotonic observed submission clock, account pause, the account's counter timezone and provider cooldown. |
| `delivery_executions` | Pin the prepared revision, sender configuration fingerprint, approved scheduling policy, confirmation digest and unique execution key. A partial unique index permits one active or paused execution per revision. |
| `delivery_jobs`, `delivery_attempts` | Materialize one immutable Message-ID and recipient position per execution and canonical email. Enforce one sending job per account and one open attempt per job. Attempts freeze the persisted boundary and final outcome evidence. |
| `delivery_reservations` | Persist pace consumption by account and attempt in the authorization transaction. The same records drive rolling hourly counts and account-local day counts after restart. |
| `operational_events` | Record redacted transitions and operator decisions using identifiers, fixed categories and safe SMTP codes. The export excludes rendered message content and credentials. |

### Planned sequence and inbox extensions

| Table | Proposed shape and relationship |
| --- | --- |
| `campaigns` | ID, account, source list, title, draft revision, state, timestamps and active launch ID. `draft → active ↔ paused → completed` with cancellation from active or paused. A fresh duplicate is a new draft. Completion requires no open jobs and no open or review enrollments. |
| `campaign_launches` | Immutable campaign ID, idempotency key, input digest, confirmed revision, timezone/window, provider/schedule policy snapshot, confirmed count and launch timestamp. Unique campaign ID and unique confirmation key. |
| `campaign_recipients` | One per `(launch_id, email_key)`. Contact link and snapshotted delivery address, eligibility, and render context required for eventual steps. Record exclusion reasons separately from dispatchable records, with aggregate counts for preflight. One recipient owns at most one enrollment for this launch. |
| `sequence_versions`, `sequence_steps` | Frozen version with ordered steps keyed by `(sequence_version_id, step_index)`. Delay unit, nonnegative delay, and immutable `template_version_id`. Step zero is the initial campaign message. Loaded once for the launch, with composite keys enforcing consistent ownership. |
| `enrollments` | `campaign_recipient_id UNIQUE`, `sequence_version_id`, state/reason, last accepted step, next due timestamp, reply review reference, and revision. Distinguish active, review, stopped, and completed. Limits and schedule changes are applied through eligibility rules, preserving the launch audit. |
| `launch_step_renders` | Keyed by `(campaign_recipient_id, step_index)`. Store the previewed sanitized subject, plain/HTML body, signature, verified envelope identity and attachment references at confirmation. These renders stay immutable even when a contact, template or signature changes. |
| `message_snapshots` | Immutable logical message with campaign recipient, step, reference to confirmed render, unique stable RFC `Message-ID`, delivery address, final envelope, thread headers, snapshot revision and hash. Materialize at enqueue, when the prior accepted message is known. Single test sends use their own explicitly confirmed render and snapshot. Keep one logical message identity across proven-safe retries. |
| `send_jobs` | `id`, `message_snapshot_id UNIQUE`, `account_id`, `campaign_recipient_id`, `step_index`, state, `eligible_at_ms`, `attempt_count`, lease owner/generation/expiry, submission-boundary flag, and last reason code. A unique `(campaign_recipient_id, step_index)` prevents duplicate jobs. The job and its snapshot must agree on recipient and step. Use idempotent guarded state updates under the owning lease. |
| `send_attempts` | `(job_id, attempt_no)` unique, `account_id`, authorization time, lease generation, durable submission marker, outcome class, sanitized provider code, and finish time. Index `(account_id, authorized_at_ms)` for rate budgets. Enforce at most one unfinished attempt per job. Count each authorized attempt for quota, including ambiguous ones. |
| `account_dispatch_state` | Per-account owner/generation/expiry and most recent authorization, provider cooldown, scheduler barriers. Recompute quota from attempt history so restart preserves budget. |
| `job_events` | Append-only transactionally written state/outcome history, job and attempt IDs, actor, previous/new state, safe reason and time. Acceptance is a once-per-job fact. A bounce does not erase it. |

Due-job index covers `(account_id, state, eligible_at_ms, id)`. Add `(campaign_recipient_id, step_index)` lookups, `job_events(job_id, created_at_ms, id)`, and a partial unique index for unfinished attempts. Use expected state and lease generation in update predicates. Affected row count must be one before committing a transition. Multi-table decisions are made in a single transaction. No job can reference a mutable template for its send data.

## Inbox, activity, and leads

Phase 5 migrations 7 and 8 implement the inbox, conversation and sequence tables. `inbox_mailbox_epochs` keys validity by mailbox and server identity. `inbox_observations` keys each UID within that epoch and refers to an account-deduplicated parsed message. `inbox_correlations` preserves evidence and operator decisions. Follow-up signals, delivery notices and opt-outs are durable. Contacts can be deleted independently of suppression.

Immutable `sequence_versions` and `sequence_step_snapshots` refer to existing template versions. `sequence_runs` binds a version and approval digest to an original execution. Each `sequence_enrollment` references one initial delivery job. `sequence_followups` links one ordinal to one regular delivery job and its previously accepted parent. The parent campaign shares rate reservations with all step executions. A sequence event records each state or scheduling change. [Phase 5 report](PHASE_5_REPORT.md)

| Table group | Proposed shape and relationship |
| --- | --- |
| `mailbox_checkpoints` | Account + mailbox key, UIDVALIDITY and last processed UID for IMAP or opaque history/delta cursor for API, sync status, completed time, bounded high-water mark, run generation. Checkpoints advance in the same transaction as messages, classification records and safety stops. |
| `conversations`, `inbox_messages` | Account-scoped conversation and stable local message IDs, mailbox identity tuple or provider-immutable ID, `Message-ID`, parent/references, provider thread ID, sender, receiving time, sanitized content or bounded preview, classification and confidence. Message-ID is searchable and may repeat in incoming mail. Distinguish protocol entity uniqueness from Message-ID hints. |
| `message_correlations`, `inbox_reviews` | Incoming/outgoing references, account, chosen match, candidate IDs, evidence type, classification, resolution actor/time and rationale. Unique effect for a given incoming item and enrollment prevents duplicate stops/bounces even when the provider replays events. |
| `lead_notes`, `followup_tasks`, `contact_events`, `activity_events` | Contact notes, due times, task state, immutable status changes, campaign correlation, plus redacted operational events with typed entity IDs and bounded detail. `Do not contact` applies global suppression as part of the status transition. |

## Business operations schema

| Table | Relationship and purpose |
| --- | --- |
| lead_stages, leads | Seeded stages have stable codes. A lead optionally refers to a contact and a primary campaign. Canonical recipient, primary campaign, and normalized opportunity title form the unique opportunity key. The contact name and organization are drawn from the related contact while its current canonical address matches. Manual opportunities hold optional name and organization text. |
| lead_stage_history, lead_activity, lead_notes | Stage history and metadata events record transitions, source, and time. Notes live in an independent business-data table. Activity renders a bounded timeline from CRM metadata and linked delivery/inbox events. |
| lead_attributions, lead_conversations | A lead can reference multiple campaigns and conversations. Campaign association requires an address in the prepared audience. Conversation association requires the same recipient and account-scoped root delivery job. |
| opportunity_values | One amount per lead and kind. Values use nonnegative integer minor units, with a currency code per amount. Estimated, confirmed, and received totals group independently by currency. |
| crm_tasks, crm_meetings | Tasks can reference a lead or contact. A contact deletion clears the optional task reference. Meetings reference a lead. Civil date, time, and IANA zone are retained alongside resolved UTC milliseconds. Revisions guard edits. Completing a task records the completion timestamp. |
| crm_saved_views, operations_preferences | Named lead queries store typed filters. Workspace defaults seed new campaign drafts, inbox settings, and sequence steps. Reporting preferences include IANA timezone, currency, date format, and reminders. |

## Validation and retention invariants

1. **Launch is atomic.** Validate the preview digest, revision, recipient eligibility, source versions and schedule. Insert launch, recipients, frozen step renders, attachment references, initial snapshots and jobs, and activity together. Retry of the same confirmation key returns the same launch only when its input digest matches. Large previews can stage data with an expiry while a final transaction atomically activates it.
2. **Eligibility is live.** Suppression, current account state, campaign state, schedule and limits are rechecked at dispatch. Snapshot integrity is evaluated before external effect. Suppression changes invalidate open preview digests and cancel applicable queued work transactionally.
3. **Inbox and dispatch coordinate.** A sync transaction can alter eligibility by stopping an enrollment, canceling its pending jobs, and recording suppression. It commits before dispatch authorization queries the sync barrier. Stale workers cannot finalize a newer lease.
4. **History survives recovery subject to privacy policy.** Record decisions without raw credentials or arbitrary provider text. When an operator invokes privacy deletion, scrub personal fields, recipient snapshots and conversation content where required. Keep only permitted minimal suppression and aggregate audit data. Keep CSV and backup retention explicit. Do not claim secure overwrite on SSDs or of copies outside the workspace.
5. **Restore does not restart an old queue.** Mark restored profiles suspended. Treat previously unfinished jobs and enrollment cursors as stale, block automated dispatch, then reconcile against provider evidence or cancel. Queue authorization is re-enabled only by explicit action after these checks.

[Architecture](ARCHITECTURE.md) · [Email engine](EMAIL_ENGINE.md) · [Security](SECURITY.md)

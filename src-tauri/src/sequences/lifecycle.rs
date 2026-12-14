use jiff::{Span, Timestamp, tz::TimeZoneDatabase};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::{
    campaigns::Prepared,
    contacts::{DataError, DataResult, clean},
    delivery::{
        Claim,
        schedule::{Policy, next_window},
    },
    inbox,
    personalization::Rendered,
    templates::decode,
};

use super::{
    Approval, DelayUnit, Step, compiler, context, initial_compiler, render, step, step_assets,
};

const CHILD_SEQUENCE_BASE: i64 = 1_000_000_000;
const ONGOING: &str =
    "('pending_initial','active','waiting','follow_up_due','paused','review_required')";

pub(crate) fn enroll(
    db: &Connection,
    execution: i64,
    approval: &Approval,
    now: i64,
) -> DataResult<()> {
    db.execute("INSERT INTO sequence_runs(execution_id,version_id,approval_digest,enrolled_ms) VALUES(?1,?2,?3,?4)",
        params![execution, approval.version_id, approval.digest, now])?;
    db.execute(
        "INSERT INTO sequence_enrollments(execution_id,initial_job_id,email_key,account_id,state,reason,updated_ms)
         SELECT execution_id,id,email_key,account_id,'pending_initial','awaiting_initial_acceptance',?2
         FROM delivery_jobs WHERE execution_id=?1 AND state IN ('queued','scheduled') ORDER BY id",
        params![execution, now],
    )?;
    Ok(())
}

pub fn due_at(policy: &Policy, accepted_ms: i64, step: &Step) -> DataResult<i64> {
    if !(1..=30).contains(&step.days) {
        return Err(DataError::InvalidField);
    }
    let zone = TimeZoneDatabase::bundled()
        .get(&policy.schedule.timezone)
        .map_err(|_| DataError::InvalidField)?;
    let local = Timestamp::from_millisecond(accepted_ms)
        .map_err(|_| DataError::InvalidField)?
        .to_zoned_datetime(zone.clone());
    let mut date = local.date();
    let mut days = step.days;
    while days > 0 {
        date = date
            .checked_add(Span::new().days(1))
            .map_err(|_| DataError::InvalidField)?;
        if matches!(step.unit, DelayUnit::Calendar) || date.weekday().to_monday_one_offset() <= 5 {
            days -= 1;
        }
    }
    let target = date.to_datetime(local.time());
    let timestamp = zone
        .to_ambiguous_timestamp(target)
        .compatible()
        .map_err(|_| DataError::InvalidField)?;
    next_window(policy, timestamp.as_millisecond())
}

struct Enrollment {
    id: i64,
    execution: i64,
    initial_job: i64,
    account: i64,
    state: String,
    ordinal: u16,
    version: i64,
    policy: Policy,
}

const ENROLL_FIELDS: &str =
    "n.id,n.execution_id,n.initial_job_id,n.account_id,n.state,n.ordinal,r.version_id,e.policy
    FROM sequence_enrollments n JOIN sequence_runs r ON r.execution_id=n.execution_id
    JOIN delivery_executions e ON e.id=n.execution_id";

type StoredEnrollment = (i64, i64, i64, i64, String, u16, i64, String);

fn read_enrollment(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredEnrollment> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
    ))
}

fn lookup(db: &Connection, filter: &str, value: i64) -> DataResult<Option<Enrollment>> {
    db.prepare_cached(&format!("SELECT {ENROLL_FIELDS} WHERE {filter}"))?
        .query_row([value], read_enrollment)
        .optional()?
        .map(
            |(id, execution, initial_job, account, state, ordinal, version, policy)| {
                Ok(Enrollment {
                    id,
                    execution,
                    initial_job,
                    account,
                    state,
                    ordinal,
                    version,
                    policy: decode(policy)?,
                })
            },
        )
        .transpose()
}

fn for_job(db: &Connection, job: i64) -> DataResult<Option<Enrollment>> {
    lookup(
        db,
        "n.initial_job_id=?1 OR n.id=(SELECT enrollment_id FROM sequence_followups WHERE job_id=?1)",
        job,
    )
}

fn ongoing(state: &str) -> bool {
    matches!(
        state,
        "pending_initial" | "active" | "waiting" | "follow_up_due" | "paused" | "review_required"
    )
}

fn transition(
    db: &Connection,
    row: &Enrollment,
    state: &str,
    ordinal: u16,
    due: Option<i64>,
    reason: &str,
    now: i64,
) -> DataResult<()> {
    if db.execute(
        "UPDATE sequence_enrollments SET state=?2,ordinal=?3,due_ms=?4,reason=?5,updated_ms=?6,revision=revision+1
         WHERE id=?1 AND state=?7",
        params![row.id, state, ordinal, due, reason, now, row.state],
    )? != 1 { return Err(DataError::Conflict); }
    Ok(())
}

fn withdraw(db: &Connection, enrollment: i64, reason: &str) -> DataResult<()> {
    db.execute(
        "UPDATE delivery_jobs SET state='cancelled',reason=?2 WHERE id IN
         (SELECT job_id FROM sequence_followups WHERE enrollment_id=?1) AND state IN ('queued','scheduled','retry_wait')",
        params![enrollment, reason],
    )?;
    Ok(())
}

pub(crate) fn signal(db: &Connection, conversation: i64, kind: &str, now: i64) -> DataResult<()> {
    let root: i64 = db.query_row(
        "SELECT root_job_id FROM inbox_conversations WHERE id=?1",
        [conversation],
        |r| r.get(0),
    )?;
    let Some(row) = lookup(db, "n.initial_job_id=?1", root)? else {
        return Ok(());
    };
    if !ongoing(&row.state) {
        return Ok(());
    }
    let (state, reason) = match kind {
        "reply" => ("replied", "human_reply_received"),
        "bounce" => ("bounced", "permanent_bounce_received"),
        "opt_out" => ("opted_out", "verified_opt_out"),
        "review" => ("review_required", "incoming_message_review"),
        _ => return Err(DataError::InvalidField),
    };
    let due = if state == "review_required" {
        db.query_row(
            "SELECT due_ms FROM sequence_enrollments WHERE id=?1",
            [row.id],
            |r| r.get(0),
        )?
    } else {
        withdraw(db, row.id, reason)?;
        None
    };
    transition(db, &row, state, row.ordinal, due, reason, now)
}

pub(crate) fn hold_account_coverage(db: &Connection, account: i64, now: i64) -> DataResult<()> {
    db.execute(
        "UPDATE sequence_enrollments SET state='review_required',reason='mailbox_coverage_review',
         revision=revision+1,updated_ms=?2 WHERE account_id=?1 AND state IN ('active','waiting','follow_up_due','paused')",
        params![account, now],
    )?;
    Ok(())
}

fn schedule(
    db: &Connection,
    row: &Enrollment,
    ordinal: u16,
    accepted_job: i64,
    accepted_ms: i64,
    delay_base_ms: i64,
    now: i64,
) -> DataResult<()> {
    let Some(snapshot) = step(db, row.version, ordinal)? else {
        return transition(
            db,
            row,
            "completed",
            row.ordinal,
            None,
            "sequence_completed",
            now,
        );
    };
    let due = due_at(&row.policy, delay_base_ms, &snapshot.step)?;
    if db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sequence_followups WHERE enrollment_id=?1 AND ordinal=?2)",
        params![row.id, ordinal],
        |r| r.get::<_, bool>(0),
    )? {
        return Ok(());
    }
    let child_sequence = row
        .execution
        .checked_mul(4)
        .and_then(|id| id.checked_add(CHILD_SEQUENCE_BASE + i64::from(ordinal)))
        .ok_or(DataError::InvalidField)?;
    let child = db.query_row(
        "INSERT INTO delivery_executions(campaign_id,revision_id,account_id,sequence,confirmation_key,confirmation_digest,
           config_fingerprint,policy,state,created_at_ms,updated_at_ms,sequence_parent_id,sequence_ordinal)
         SELECT campaign_id,revision_id,account_id,?3,?4,confirmation_digest,config_fingerprint,policy,'active',?5,?5,id,?2
           FROM delivery_executions WHERE id=?1 AND state<>'cancelled'
         ON CONFLICT(sequence_parent_id,sequence_ordinal) WHERE sequence_parent_id IS NOT NULL
         DO UPDATE SET state='active',updated_at_ms=excluded.updated_at_ms,scheduler_after_ms=0
         WHERE delivery_executions.state<>'cancelled' RETURNING id",
        params![row.execution, ordinal, child_sequence, uuid::Uuid::new_v4().to_string(), now], |r| r.get::<_, i64>(0),
    ).optional()?.ok_or(DataError::Conflict)?;
    let job = db.query_row(
        "INSERT INTO delivery_jobs(execution_id,revision_id,account_id,position,email_key,message_id,state,due_ms)
         SELECT ?2,revision_id,account_id,position,email_key,'<'||lower(hex(randomblob(16)))||'@pigeon.local>','scheduled',?3
         FROM delivery_jobs WHERE id=?1 RETURNING id",
        params![row.initial_job, child, due], |r| r.get::<_, i64>(0),
    )?;
    db.execute(
        "INSERT INTO sequence_followups(enrollment_id,ordinal,job_id,parent_job_id,accepted_parent_ms,planned_ms,created_ms)
         VALUES(?1,?2,?3,?4,?5,?6,?7)", params![row.id, ordinal, job, accepted_job, accepted_ms, due, now],
    )?;
    let thread = inbox::conversation(db, row.initial_job, row.account, now)?;
    inbox::link_outgoing(db, thread, job)?;
    let (next, reason) = match row.state.as_str() {
        "paused" => ("paused", "enrollment_paused"),
        "review_required" => ("review_required", "incoming_message_review"),
        _ => ("waiting", "waiting_for_follow_up"),
    };
    transition(db, row, next, ordinal, Some(due), reason, now)
}

pub(crate) fn on_outcome(db: &Connection, job: i64, state: &str, now: i64) -> DataResult<()> {
    let Some(row) = for_job(db, job)? else {
        return Ok(());
    };
    if !ongoing(&row.state) {
        return Ok(());
    }
    let parent_open = db.query_row(
        "SELECT state<>'cancelled' FROM delivery_executions WHERE id=?1",
        [row.execution],
        |r| r.get::<_, bool>(0),
    )?;
    let suppressed = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM suppressions s JOIN sequence_enrollments n ON n.email_key=s.email_key WHERE n.id=?1)",
        [row.id], |r| r.get::<_,bool>(0),
    )?;
    if !parent_open || suppressed {
        return transition(
            db,
            &row,
            "cancelled",
            row.ordinal,
            None,
            "recipient_or_campaign_stopped",
            now,
        );
    }
    match state {
        "accepted" => {
            if job == row.initial_job {
                if row.ordinal != 0 {
                    return Ok(());
                }
                let thread = inbox::conversation(db, job, row.account, now)?;
                let review: bool = db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM inbox_followup_signals WHERE conversation_id=?1 AND kind='review' AND resolved=0)",
                    [thread], |r| r.get(0),
                )?;
                if review && row.state != "review_required" {
                    transition(
                        db,
                        &row,
                        "review_required",
                        row.ordinal,
                        None,
                        "incoming_message_review",
                        now,
                    )?;
                    let updated = lookup(db, "n.id=?1", row.id)?.ok_or(DataError::NotFound)?;
                    return schedule(db, &updated, 1, job, now, now, now);
                }
            } else {
                let prior_step: u16 = db.query_row(
                    "SELECT ordinal FROM sequence_followups WHERE job_id=?1",
                    [job],
                    |r| r.get(0),
                )?;
                if prior_step != row.ordinal {
                    return Ok(());
                }
            }
            schedule(db, &row, row.ordinal + 1, job, now, now, now)
        }
        "uncertain" => transition(
            db,
            &row,
            "review_required",
            row.ordinal,
            None,
            "previous_submission_uncertain",
            now,
        ),
        "cancelled" | "failed" | "suppressed" => transition(
            db,
            &row,
            "cancelled",
            row.ordinal,
            None,
            if job == row.initial_job {
                "initial_message_ineligible"
            } else {
                "previous_step_failed"
            },
            now,
        ),
        _ => Ok(()),
    }
}

pub fn recover(db: &Connection, now: i64) -> DataResult<()> {
    db.execute(
        "UPDATE sequence_enrollments SET state='review_required',reason='previous_submission_uncertain',
         revision=revision+1,updated_ms=?1,due_ms=NULL
         WHERE state IN ('pending_initial','waiting','follow_up_due','active','paused')
           AND (EXISTS(SELECT 1 FROM delivery_jobs j WHERE j.id=initial_job_id AND j.state='uncertain')
               OR EXISTS(SELECT 1 FROM sequence_followups f JOIN delivery_jobs j ON j.id=f.job_id
                 WHERE f.enrollment_id=sequence_enrollments.id AND j.state='uncertain'))",
        [now],
    )?;
    Ok(())
}

#[derive(Clone, Copy)]
pub(crate) enum Gate {
    Ready,
    Cancel(&'static str),
    Wait(&'static str),
}

pub fn is_followup(db: &Connection, job: i64) -> DataResult<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sequence_followups WHERE job_id=?1)",
        [job],
        |r| r.get(0),
    )?)
}

pub(crate) fn gate(db: &Connection, claim: &Claim, now: i64) -> DataResult<Gate> {
    let Some((state, parent_state, accepted, parent_job_state)) = db.query_row(
        "SELECT n.state,e.state,f.accepted_parent_ms,j.state
         FROM sequence_followups f JOIN sequence_enrollments n ON n.id=f.enrollment_id
         JOIN delivery_executions e ON e.id=n.execution_id JOIN delivery_jobs j ON j.id=f.parent_job_id
         WHERE f.job_id=?1", [claim.job_id],
        |r| Ok((r.get::<_,String>(0)?, r.get::<_,String>(1)?, r.get::<_,i64>(2)?, r.get::<_,String>(3)?)),
    ).optional()? else { return Ok(Gate::Ready); };
    if !ongoing(&state) || parent_state == "cancelled" || parent_job_state == "bounced" {
        return Ok(Gate::Cancel("follow_up_stopped"));
    }
    if !matches!(state.as_str(), "waiting" | "follow_up_due" | "active")
        || parent_state == "paused"
        || parent_job_state != "accepted"
    {
        return Ok(Gate::Wait("follow_up_on_hold"));
    }
    let fresh = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM inbox_settings s JOIN email_accounts a ON a.id=s.account_id
            JOIN delivery_attempts t ON t.id=?2 WHERE s.account_id=?1 AND s.state='healthy'
            AND s.account_revision=a.revision AND s.run_started_ms>=t.started_at_ms AND s.run_started_ms<=?3
            AND s.last_success_ms>=?3-?4 AND s.last_success_ms<=?3 AND s.run_started_ms>=?3-?4
            AND EXISTS(SELECT 1 FROM inbox_mailboxes b WHERE b.account_id=s.account_id AND b.tracked=1 AND b.kind='inbound')
            AND NOT EXISTS(SELECT 1 FROM inbox_mailboxes b WHERE b.account_id=s.account_id AND b.tracked=1
              AND (b.finished_generation IS NOT s.generation OR b.reset_pending=1 OR (b.kind='inbound' AND
              (b.coverage_from_ms IS NULL OR b.coverage_from_ms>?5)))))",
        params![claim.account_id, claim.attempt_id, now, inbox::FRESH_MS, accepted], |r| r.get::<_, bool>(0),
    )?;
    Ok(if fresh {
        Gate::Ready
    } else {
        Gate::Wait("waiting_for_fresh_inbox")
    })
}

pub(crate) struct FollowupContent {
    pub rendered: Rendered,
    pub attachments: Vec<crate::attachments::Attachment>,
    pub assets: Vec<crate::attachments::Asset>,
    pub parent: String,
    pub references: Vec<String>,
}

pub(crate) fn content(
    db: &Connection,
    job: i64,
    prepared: &Prepared,
    position: usize,
) -> DataResult<Option<FollowupContent>> {
    let Some((version, ordinal, parent, enrollment, initial_job)) = db.query_row(
        "SELECT r.version_id,f.ordinal,p.message_id,n.id,n.initial_job_id FROM sequence_followups f
         JOIN sequence_enrollments n ON n.id=f.enrollment_id JOIN sequence_runs r ON r.execution_id=n.execution_id
         JOIN delivery_jobs p ON p.id=f.parent_job_id WHERE f.job_id=?1", [job],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_,u16>(1)?, r.get::<_, String>(2)?, r.get::<_,i64>(3)?, r.get::<_,i64>(4)?)),
    ).optional()? else { return Ok(None); };
    let step = step(db, version, ordinal)?.ok_or(DataError::NotFound)?;
    let values = context(
        prepared,
        db.query_row(
            "SELECT render_context FROM campaign_recipients WHERE revision_id=?1 AND position=?2",
            params![
                prepared.id,
                u32::try_from(position).map_err(|_| DataError::InvalidField)?
            ],
            |r| r.get::<_, String>(0),
        )?,
    )?;
    let mut references = vec![db.query_row(
        "SELECT message_id FROM delivery_jobs WHERE id=?1",
        [initial_job],
        |r| r.get::<_, String>(0),
    )?];
    references.extend(db.prepare_cached(
        "SELECT j.message_id FROM sequence_followups f JOIN delivery_jobs j ON j.id=f.job_id
         WHERE f.enrollment_id=?1 AND f.ordinal<?2 AND j.accepted_at_ms IS NOT NULL ORDER BY f.ordinal",
    )?.query_map(params![enrollment, ordinal], |r| r.get::<_,String>(0))?.collect::<Result<Vec<_>, _>>()?);
    if references.last() != Some(&parent) {
        references.push(parent.clone());
    }
    let program = compiler(prepared, &step)?;
    let (attachments, assets) = step_assets(prepared, &step, &program)?;
    Ok(Some(FollowupContent {
        rendered: render(&program, &initial_compiler(prepared)?, &step, &values),
        attachments,
        assets,
        parent,
        references,
    }))
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Pause,
    Resume,
    Skip,
    Reschedule,
    Stop,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Change {
    pub id: i64,
    pub expected: i64,
    pub action: Action,
    pub at_ms: Option<i64>,
    pub confirmed: bool,
}

pub fn change(db: &mut Connection, input: Change, now: i64) -> DataResult<()> {
    if !input.confirmed {
        return Err(DataError::InvalidInput);
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row = lookup(&tx, "n.id=?1", input.id)?.ok_or(DataError::NotFound)?;
    let (revision, due, reason): (i64, Option<i64>, String) = tx.query_row(
        "SELECT revision,due_ms,reason FROM sequence_enrollments WHERE id=?1",
        [row.id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    if input.expected != revision || !ongoing(&row.state) {
        return Err(DataError::Conflict);
    }
    match input.action {
        Action::Pause
            if matches!(
                row.state.as_str(),
                "pending_initial" | "waiting" | "follow_up_due" | "active"
            ) =>
        {
            transition(
                &tx,
                &row,
                "paused",
                row.ordinal,
                due,
                "operator_paused",
                now,
            )?
        }
        Action::Resume if matches!(row.state.as_str(), "paused" | "review_required") => {
            if reason == "previous_submission_uncertain" {
                return Err(DataError::Conflict);
            }
            let signal: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM inbox_conversations c JOIN inbox_followup_signals s ON s.conversation_id=c.id
                 WHERE c.root_job_id=?1 AND s.resolved=0)", [row.initial_job], |r| r.get(0),
            )?;
            if signal && reason != "incoming_message_review" {
                return Err(DataError::Conflict);
            }
            if signal {
                // Explicit resume can clear a documented out-of-office, but an ambiguous
                // association keeps the enrollment on hold until its message is reviewed.
                let ambiguous: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM inbox_conversations c JOIN inbox_followup_signals s ON s.conversation_id=c.id
                     JOIN inbox_messages m ON m.id=s.message_id WHERE c.root_job_id=?1 AND s.resolved=0
                       AND (s.kind<>'review' OR m.classification<>'out_of_office'))",
                    [row.initial_job], |r| r.get(0),
                )?;
                if ambiguous {
                    return Err(DataError::Conflict);
                }
                tx.execute(
                    "UPDATE inbox_followup_signals SET resolved=1 WHERE kind='review' AND conversation_id IN
                     (SELECT id FROM inbox_conversations WHERE root_job_id=?1)", [row.initial_job],
                )?;
            }
            let next = if row.ordinal == 0 {
                "pending_initial"
            } else {
                "waiting"
            };
            transition(&tx, &row, next, row.ordinal, due, "operator_resumed", now)?;
        }
        Action::Stop => {
            withdraw(&tx, row.id, "operator_stopped_sequence")?;
            transition(
                &tx,
                &row,
                "cancelled",
                row.ordinal,
                None,
                "operator_stopped_sequence",
                now,
            )?;
        }
        Action::Skip | Action::Reschedule
            if row.ordinal > 0
                && matches!(
                    row.state.as_str(),
                    "waiting" | "follow_up_due" | "active" | "paused"
                ) =>
        {
            let (job, parent, accepted_ms, planned_ms): (i64, i64, i64, i64) = tx.query_row(
                "SELECT f.job_id,f.parent_job_id,f.accepted_parent_ms,f.planned_ms FROM sequence_followups f
                 JOIN delivery_jobs j ON j.id=f.job_id WHERE f.enrollment_id=?1 AND f.ordinal=?2
                 AND j.state IN ('scheduled','queued','retry_wait')",
                params![row.id, row.ordinal], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
            ).optional()?.ok_or(DataError::Conflict)?;
            if matches!(input.action, Action::Skip) {
                tx.execute("UPDATE delivery_jobs SET state='cancelled',reason='operator_skipped_step' WHERE id=?1", [job])?;
                tx.execute(
                    "INSERT INTO sequence_events(enrollment_id,state,code,ordinal,occurred_ms)
                    VALUES(?1,?2,'operator_skipped_step',?3,?4)",
                    params![row.id, row.state, row.ordinal, now],
                )?;
                schedule(
                    &tx,
                    &row,
                    row.ordinal + 1,
                    parent,
                    accepted_ms,
                    now.max(accepted_ms),
                    now,
                )?;
            } else {
                let requested = input
                    .at_ms
                    .filter(|at| *at >= now && *at >= planned_ms && *at <= now + 180 * 86_400_000)
                    .ok_or(DataError::InvalidField)?;
                let due = next_window(&row.policy, requested)?;
                tx.execute(
                    "UPDATE delivery_jobs SET due_ms=?2,reason='operator_rescheduled' WHERE id=?1",
                    params![job, due],
                )?;
                transition(
                    &tx,
                    &row,
                    &row.state,
                    row.ordinal,
                    Some(due),
                    "operator_rescheduled",
                    now,
                )?;
            }
        }
        _ => return Err(DataError::Conflict),
    }
    tx.commit()?;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnrollmentView {
    pub id: i64,
    pub email: String,
    pub state: String,
    pub ordinal: u16,
    pub due_ms: Option<i64>,
    pub reason: String,
    pub revision: i64,
    pub execution_id: i64,
    pub campaign_name: String,
    pub initial_job_id: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EnrollmentQuery {
    pub sequence_id: Option<i64>,
    pub initial_job_id: Option<i64>,
    pub after: Option<i64>,
    pub search: String,
}

pub fn enrollments(
    db: &Connection,
    input: EnrollmentQuery,
    now: i64,
) -> DataResult<Vec<EnrollmentView>> {
    let search = clean(&input.search, 128)?.to_lowercase();
    Ok(db.prepare_cached(
        "SELECT n.id,n.email_key,
            CASE WHEN n.state='waiting' AND n.due_ms<=?5 THEN 'follow_up_due' ELSE n.state END,n.ordinal,n.due_ms,
            CASE WHEN n.state IN ('waiting','follow_up_due','active') AND n.due_ms<=?5
              AND (s.state IS NOT 'healthy' OR s.last_success_ms IS NULL OR s.last_success_ms<?5-60000)
              THEN 'waiting_for_fresh_inbox' ELSE n.reason END,n.revision,n.execution_id,c.name,n.initial_job_id
         FROM sequence_enrollments n JOIN sequence_runs r ON r.execution_id=n.execution_id
         JOIN sequence_versions v ON v.id=r.version_id JOIN delivery_executions e ON e.id=n.execution_id
         JOIN campaigns c ON c.id=e.campaign_id LEFT JOIN inbox_settings s ON s.account_id=n.account_id
         WHERE (?1 IS NULL OR v.sequence_id=?1) AND (?2 IS NULL OR n.initial_job_id=?2) AND n.id>?3
         AND (?4='' OR instr(n.email_key,?4)>0) ORDER BY n.id LIMIT 51",
    )?.query_map(params![input.sequence_id, input.initial_job_id, input.after.unwrap_or(0), search, now], |r| Ok(EnrollmentView {
        id: r.get(0)?, email: r.get(1)?, state: r.get(2)?, ordinal: r.get(3)?, due_ms: r.get(4)?,
        reason: r.get(5)?, revision: r.get(6)?, execution_id: r.get(7)?, campaign_name: r.get(8)?, initial_job_id: r.get(9)?,
    }))?.collect::<Result<Vec<_>, _>>()?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: i64,
    pub state: String,
    pub code: String,
    pub ordinal: u16,
    pub occurred_ms: i64,
}

pub fn timeline(db: &Connection, enrollment: i64, before: Option<i64>) -> DataResult<Vec<Event>> {
    Ok(db.prepare_cached(
        "SELECT id,state,code,ordinal,occurred_ms FROM sequence_events WHERE enrollment_id=?1 AND id<?2 ORDER BY id DESC LIMIT 51",
    )?.query_map(params![enrollment, before.unwrap_or(i64::MAX)], |r| Ok(Event {
        id: r.get(0)?, state: r.get(1)?, code: r.get(2)?, ordinal: r.get(3)?, occurred_ms: r.get(4)?,
    }))?.collect::<Result<Vec<_>, _>>()?)
}

pub fn counts(
    db: &Connection,
    sequence: i64,
    now: i64,
) -> DataResult<std::collections::BTreeMap<String, u32>> {
    Ok(db.prepare_cached(
        "SELECT CASE WHEN n.state='waiting' AND n.due_ms<=?2 THEN 'follow_up_due' ELSE n.state END,count(*)
         FROM sequence_enrollments n JOIN sequence_runs r ON r.execution_id=n.execution_id
         JOIN sequence_versions v ON v.id=r.version_id WHERE v.sequence_id=?1 GROUP BY 1",
    )?.query_map(params![sequence, now], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub initial_accepted: u32,
    pub follow_ups_accepted: u32,
    pub unique_contacted: u32,
    pub human_replies: u32,
    pub automatic_replies: u32,
    pub bounces: u32,
    pub opt_outs: u32,
    pub active: u32,
    pub stopped: u32,
    pub upcoming: u32,
}

pub fn metrics(db: &Connection, campaign: i64) -> DataResult<Metrics> {
    let mut result = db.query_row(
        "SELECT count(*) FILTER(WHERE e.sequence_parent_id IS NULL),count(*) FILTER(WHERE e.sequence_parent_id IS NOT NULL),
          count(DISTINCT j.email_key), count(*) FILTER(WHERE j.state='bounced')
         FROM delivery_jobs j JOIN delivery_executions e ON e.id=j.execution_id WHERE e.campaign_id=?1 AND j.accepted_at_ms IS NOT NULL",
        [campaign], |r| Ok(Metrics { initial_accepted: r.get(0)?, follow_ups_accepted: r.get(1)?, unique_contacted: r.get(2)?,
            bounces: r.get(3)?, human_replies: 0, automatic_replies: 0, opt_outs: 0, active: 0, stopped: 0, upcoming: 0 }),
    )?;
    (result.human_replies, result.automatic_replies, result.opt_outs) = db.query_row(
        "SELECT count(DISTINCT j.email_key) FILTER(WHERE m.classification='human_reply' AND m.confidence='confirmed'),
          count(*) FILTER(WHERE m.classification IN ('automatic_reply','out_of_office') AND m.confidence='confirmed'),
          count(DISTINCT j.email_key) FILTER(WHERE m.classification='opt_out' AND m.confidence='confirmed')
         FROM inbox_messages m JOIN delivery_jobs j ON j.id=m.outgoing_job_id JOIN delivery_executions e ON e.id=j.execution_id
         WHERE e.campaign_id=?1 AND j.accepted_at_ms IS NOT NULL",
        [campaign], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
    )?;
    (result.active, result.stopped, result.upcoming) = db.query_row(
        &format!("SELECT count(*) FILTER(WHERE n.state IN {ONGOING}),
          count(*) FILTER(WHERE n.state IN ('replied','bounced','opted_out','cancelled')),
          count(*) FILTER(WHERE n.due_ms IS NOT NULL AND n.state IN ('waiting','follow_up_due','active'))
         FROM sequence_enrollments n JOIN delivery_executions e ON e.id=n.execution_id WHERE e.campaign_id=?1"),
        [campaign], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
    )?;
    Ok(result)
}

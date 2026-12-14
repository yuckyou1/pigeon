use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;

use crate::{
    contacts::{DataError, DataResult},
    templates::decode,
};

use super::{
    Entity,
    activate::live_fingerprint,
    audit,
    schedule::{self, Policy},
};

const MAX_SAFE_RETRIES: u32 = 5;
const CLOCK_TOLERANCE_MS: i64 = 2_000;

#[derive(Clone, Debug)]
pub struct Claim {
    pub job_id: i64,
    pub attempt_id: i64,
    pub generation: i64,
    pub owner: String,
    pub execution_id: i64,
    pub campaign_id: i64,
    pub revision_id: i64,
    pub account_id: i64,
    pub position: u32,
    pub email_key: String,
    pub message_id: String,
    pub created_at_ms: i64,
    pub fingerprint: String,
    pub policy: Policy,
}

impl Claim {
    fn entity(&self) -> Entity {
        Entity {
            campaign: Some(self.campaign_id),
            execution: Some(self.execution_id),
            job: Some(self.job_id),
            account: Some(self.account_id),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Accepted {
        code: u16,
        queue_id: Option<String>,
    },
    Retry {
        reason: &'static str,
        code: Option<u16>,
        account_cooldown: bool,
    },
    Failed {
        reason: &'static str,
        code: Option<u16>,
        pause_account: bool,
    },
    Uncertain {
        reason: &'static str,
    },
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    ConfirmAccepted,
    Cancel,
    Retry,
    ResendUncertain,
}

fn control_clock(db: &Connection, now: i64) -> DataResult<bool> {
    let (suspended, last): (bool, i64) = db.query_row(
        "SELECT suspended,last_clock_ms FROM dispatch_control WHERE singleton=1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if suspended {
        return Ok(false);
    }
    if now.saturating_add(CLOCK_TOLERANCE_MS) < last {
        db.execute(
            "UPDATE dispatch_control SET suspended=1,updated_at_ms=?1 WHERE singleton=1",
            [now],
        )?;
        audit(
            db,
            now,
            "warning",
            "dispatch",
            "clock_moved_backward",
            Entity::default(),
            None,
        )?;
        return Ok(false);
    }
    Ok(true)
}

pub(super) fn complete(db: &Connection, execution: i64, now: i64) -> DataResult<()> {
    if db.execute(
        "UPDATE delivery_executions SET state='complete',updated_at_ms=?2
        WHERE id=?1 AND state IN ('active','paused')
        AND NOT EXISTS(SELECT 1 FROM delivery_jobs WHERE execution_id=?1 AND state IN ('queued','scheduled','retry_wait','sending','uncertain'))
        AND NOT EXISTS(SELECT 1 FROM sequence_enrollments WHERE execution_id=?1
             AND state IN ('pending_initial','active','waiting','follow_up_due','paused','review_required'))",
        params![execution,now],
    )?==1 {
        let campaign = db.query_row("SELECT campaign_id FROM delivery_executions WHERE id=?1",[execution],|r| r.get(0))?;
        audit(db,now,"info","campaign","execution_complete",Entity {campaign:Some(campaign),execution:Some(execution),..Entity::default()},None)?;
    }
    Ok(())
}

pub(super) fn sweep_completed(db: &Connection, now: i64) -> DataResult<()> {
    // Suppression may have closed the last pending job while the scheduler was suspended.
    let ids = db.prepare_cached("SELECT id FROM delivery_executions e WHERE state IN ('active','paused')
        AND NOT EXISTS(SELECT 1 FROM delivery_jobs j WHERE j.execution_id=e.id AND j.state IN ('queued','scheduled','retry_wait','sending','uncertain'))
        AND NOT EXISTS(SELECT 1 FROM sequence_enrollments n WHERE n.execution_id=e.id
             AND n.state IN ('pending_initial','active','waiting','follow_up_due','paused','review_required')) LIMIT 128")?
        .query_map([],|r| r.get::<_,i64>(0))?.collect::<Result<Vec<_>,_>>()?;
    for id in ids {
        complete(db, id, now)?;
    }
    Ok(())
}

pub fn claim(db: &mut Connection, owner: &str, now: i64) -> DataResult<Option<Claim>> {
    if owner.len() != 36 {
        return Err(DataError::InvalidInput);
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    sweep_completed(&tx, now)?;
    if !control_clock(&tx, now)? {
        tx.commit()?;
        return Ok(None);
    }
    let candidates = tx.prepare_cached(
        "SELECT j.id,j.attempt_count,e.id,e.campaign_id,e.revision_id,e.account_id,j.position,j.email_key,j.message_id,
            coalesce(f.created_ms,e.created_at_ms),e.config_fingerprint,e.policy
         FROM delivery_executions e JOIN delivery_accounts a ON a.account_id=e.account_id
         JOIN campaigns c ON c.id=e.campaign_id
         JOIN delivery_jobs j ON j.id=(SELECT pending.id FROM delivery_jobs pending
            WHERE pending.execution_id=e.id AND pending.state IN ('queued','scheduled','retry_wait')
            AND (e.sequence_parent_id IS NULL OR EXISTS(
                SELECT 1 FROM sequence_followups f JOIN sequence_enrollments n ON n.id=f.enrollment_id
                JOIN delivery_executions parent ON parent.id=n.execution_id
                WHERE f.job_id=pending.id AND n.state IN ('waiting','follow_up_due','active')
                  AND parent.state IN ('active','complete')))
            ORDER BY pending.due_ms,pending.id LIMIT 1)
         LEFT JOIN sequence_followups f ON f.job_id=j.id
         WHERE e.state='active' AND e.scheduler_after_ms<=?1 AND a.paused=0 AND c.archived=0 AND j.due_ms<=?1
           AND NOT EXISTS(SELECT 1 FROM delivery_jobs owned WHERE owned.account_id=e.account_id AND owned.state='sending')
         ORDER BY coalesce(a.last_submission_ms,0),j.due_ms,j.id LIMIT 64",
    )?.query_map([now],|r| Ok((
        r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?,r.get::<_,i64>(4)?,
        r.get::<_,i64>(5)?,r.get::<_,u32>(6)?,r.get::<_,String>(7)?,r.get::<_,String>(8)?,
        r.get::<_,i64>(9)?,r.get::<_,String>(10)?,r.get::<_,String>(11)?,
    )))?.collect::<Result<Vec<_>,_>>()?;
    for (
        job,
        generation,
        execution,
        campaign,
        revision,
        account,
        position,
        email,
        message,
        created,
        fingerprint,
        policy,
    ) in candidates
    {
        let policy: Policy = decode(policy)?;
        let due = schedule::next_available(&tx, account, &policy, now)?;
        if due > now {
            tx.execute(
                "UPDATE delivery_executions SET scheduler_after_ms=?1 WHERE id=?2",
                params![due.min(now.saturating_add(15000)), execution],
            )?;
            continue;
        }
        let generation = generation + 1;
        if tx.execute(
            "UPDATE delivery_jobs SET state='sending',attempt_count=?2,reason=NULL
            WHERE id=?1 AND state IN ('queued','scheduled','retry_wait')",
            params![job, generation],
        )? != 1
        {
            continue;
        }
        tx.execute("INSERT INTO delivery_attempts(job_id,generation,owner,started_at_ms) VALUES(?1,?2,?3,?4)",
            params![job,generation,owner,now])?;
        let claim = Claim {
            job_id: job,
            attempt_id: tx.last_insert_rowid(),
            generation,
            owner: owner.into(),
            execution_id: execution,
            campaign_id: campaign,
            revision_id: revision,
            account_id: account,
            position,
            email_key: email,
            message_id: message,
            created_at_ms: created,
            fingerprint,
            policy,
        };
        audit(
            &tx,
            now,
            "info",
            "job",
            "attempt_claimed",
            claim.entity(),
            None,
        )?;
        tx.commit()?;
        return Ok(Some(claim));
    }
    tx.commit()?;
    Ok(None)
}

fn owned(db: &Connection, claim: &Claim) -> DataResult<(Option<i64>, u32)> {
    Ok(db.query_row(
        "SELECT a.submission_at_ms,j.retry_count FROM delivery_attempts a
         JOIN delivery_jobs j ON j.id=a.job_id WHERE a.id=?1 AND a.job_id=?2 AND a.generation=?3 AND a.owner=?4
         AND a.finished_at_ms IS NULL AND j.state='sending' AND j.attempt_count=?3",
        params![claim.attempt_id,claim.job_id,claim.generation,claim.owner],|r| Ok((r.get(0)?,r.get(1)?)),
    )?)
}

fn release(
    db: &Connection,
    claim: &Claim,
    now: i64,
    due: i64,
    job_state: &str,
    reason: &'static str,
) -> DataResult<()> {
    let attempt_outcome = if matches!(job_state, "cancelled" | "suppressed" | "failed") {
        job_state
    } else {
        "released"
    };
    db.execute(
        "UPDATE delivery_attempts SET finished_at_ms=?1,outcome=?2,reason=?3 WHERE id=?4",
        params![now, attempt_outcome, reason, claim.attempt_id],
    )?;
    db.execute(
        "UPDATE delivery_jobs SET state=?1,due_ms=?2,reason=?3 WHERE id=?4",
        params![job_state, due, reason, claim.job_id],
    )?;
    audit(db, now, "warning", "job", reason, claim.entity(), None)?;
    complete(db, claim.execution_id, now)
}

fn suppressed(db: &Connection, claim: &Claim) -> DataResult<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM suppressions WHERE email_key=?1)",
        [&claim.email_key],
        |r| r.get(0),
    )?)
}

fn pause_bad_account(
    db: &Connection,
    claim: &Claim,
    now: i64,
    reason: &'static str,
) -> DataResult<()> {
    db.execute(
        "UPDATE delivery_accounts SET paused=1,health=?2 WHERE account_id=?1",
        params![claim.account_id, reason],
    )?;
    audit(
        db,
        now,
        "error",
        "account",
        "account_paused_by_engine",
        claim.entity(),
        None,
    )
}

pub fn defer(db: &mut Connection, claim: &Claim, now: i64, reason: &'static str) -> DataResult<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if owned(&tx, claim)?.0.is_some() {
        return Err(DataError::Conflict);
    }
    let cancelled = tx.query_row(
        "SELECT state='cancelled' FROM delivery_executions WHERE id=?1",
        [claim.execution_id],
        |r| r.get::<_, bool>(0),
    )?;
    let (state, reason) = if cancelled {
        ("cancelled", "execution_cancelled")
    } else if suppressed(&tx, claim)? {
        ("suppressed", "recipient_suppressed")
    } else {
        ("queued", reason)
    };
    release(&tx, claim, now, now, state, reason)?;
    tx.commit()?;
    Ok(())
}

pub fn inbox_ready(db: &mut Connection, claim: &Claim, now: i64) -> DataResult<bool> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if owned(&tx, claim)?.0.is_some() {
        return Err(DataError::Conflict);
    }
    let ready = inbox_boundary(&tx, claim, now)?;
    tx.commit()?;
    Ok(ready)
}

fn inbox_boundary(db: &Connection, claim: &Claim, now: i64) -> DataResult<bool> {
    use crate::sequences::Gate;
    match crate::sequences::gate(db, claim, now)? {
        Gate::Ready => return Ok(true),
        Gate::Cancel(reason) => release(db, claim, now, now, "cancelled", reason)?,
        Gate::Wait(reason) => {
            release(db, claim, now, now.saturating_add(30_000), "queued", reason)?
        }
    }
    Ok(false)
}

/// Commits the last global, campaign, suppression, ownership and pacing checks
/// before allowing the worker to write any SMTP message data.
pub fn begin_submission(
    db: &mut Connection,
    claim: &Claim,
    now: i64,
    actual_bytes: u64,
    largest_file_bytes: u64,
) -> DataResult<bool> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if owned(&tx, claim)?.0.is_some() {
        return Err(DataError::Conflict);
    }
    let (state,paused,archived): (String,bool,bool) = tx.query_row(
        "SELECT e.state,a.paused,c.archived FROM delivery_executions e
         JOIN delivery_accounts a ON a.account_id=e.account_id JOIN campaigns c ON c.id=e.campaign_id WHERE e.id=?1",
        [claim.execution_id],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
    )?;
    let enabled = control_clock(&tx, now)?;
    let blocked = if state == "cancelled" {
        Some(("cancelled", "execution_cancelled", now))
    } else if suppressed(&tx, claim)? {
        Some(("suppressed", "recipient_suppressed", now))
    } else if !enabled || state != "active" || paused || archived {
        Some(("queued", "dispatch_held", now))
    } else {
        None
    };
    if let Some((job_state, reason, due)) = blocked {
        release(&tx, claim, now, due, job_state, reason)?;
        tx.commit()?;
        return Ok(false);
    }
    if !inbox_boundary(&tx, claim, now)? {
        tx.commit()?;
        return Ok(false);
    }
    match live_fingerprint(&tx, claim.account_id) {
        Ok(print) if print == claim.fingerprint => {}
        Ok(_) | Err(DataError::NotFound | DataError::CredentialRequired) => {
            pause_bad_account(&tx, claim, now, "account_configuration_changed")?;
            release(
                &tx,
                claim,
                now,
                now,
                "failed",
                "account_configuration_changed",
            )?;
            tx.commit()?;
            return Ok(false);
        }
        Err(error) => return Err(error),
    }
    let eligible = tx.query_row("SELECT eligible FROM campaign_recipients WHERE revision_id=?1 AND position=?2 AND email_key=?3",
        params![claim.revision_id,claim.position,claim.email_key],|r| r.get::<_,bool>(0)).optional()?.unwrap_or(false);
    let limits = crate::attachments::limits(&tx)?;
    if !eligible
        || actual_bytes > limits.message_bytes.min(claim.policy.message_limit)
        || largest_file_bytes > limits.file_bytes
    {
        release(
            &tx,
            claim,
            now,
            now,
            "failed",
            if eligible {
                "message_too_large"
            } else {
                "recipient_ineligible"
            },
        )?;
        tx.commit()?;
        return Ok(false);
    }
    let due = schedule::next_available(&tx, claim.account_id, &claim.policy, now)?;
    if due > now {
        release(&tx, claim, now, due, "queued", "schedule_recalculated")?;
        tx.commit()?;
        return Ok(false);
    }
    if tx.execute(
        "UPDATE delivery_attempts SET submission_at_ms=?1 WHERE id=?2 AND submission_at_ms IS NULL",
        params![now, claim.attempt_id],
    )? != 1
    {
        return Err(DataError::Conflict);
    }
    tx.execute(
        "INSERT INTO delivery_reservations(attempt_id,account_id,reservation_ms) VALUES(?1,?2,?3)",
        params![claim.attempt_id, claim.account_id, now],
    )?;
    tx.execute(
        "UPDATE delivery_accounts SET last_submission_ms=?1 WHERE account_id=?2",
        params![now, claim.account_id],
    )?;
    tx.execute(
        "UPDATE dispatch_control SET last_clock_ms=max(last_clock_ms,?1) WHERE singleton=1",
        [now],
    )?;
    audit(
        &tx,
        now,
        "info",
        "job",
        "submission_authorized",
        claim.entity(),
        None,
    )?;
    tx.commit()?;
    Ok(true)
}

fn retry_delay(retries: u32) -> i64 {
    (60_000_i64 * 2_i64.pow(retries.saturating_sub(1).min(6))).min(3_600_000)
}

fn safe_queue_id(value: Option<&str>) -> Option<&str> {
    value.filter(|v| {
        (1..=80).contains(&v.len())
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    })
}

pub fn finish(db: &mut Connection, claim: &Claim, outcome: &Outcome, now: i64) -> DataResult<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (boundary, mut retries) = owned(&tx, claim)?;
    let cancelled = tx.query_row(
        "SELECT state='cancelled' FROM delivery_executions WHERE id=?1",
        [claim.execution_id],
        |r| r.get::<_, bool>(0),
    )?;
    let mut due = now;
    let mut provider = None;
    let (state, reason, code, severity) = match outcome {
        Outcome::Accepted { code, queue_id } if boundary.is_some() && *code == 250 => {
            provider = safe_queue_id(queue_id.as_deref());
            tx.execute("UPDATE delivery_accounts SET last_accepted_ms=?1,health='accepted' WHERE account_id=?2",
                params![now,claim.account_id])?;
            ("accepted", "smtp_accepted", Some(*code), "info")
        }
        Outcome::Accepted { .. } => return Err(DataError::InvalidInput),
        Outcome::Uncertain { reason } if boundary.is_some() => {
            ("uncertain", *reason, None, "warning")
        }
        Outcome::Uncertain { .. } => return Err(DataError::InvalidInput),
        Outcome::Retry {
            reason,
            code,
            account_cooldown,
        } => {
            if boundary.is_some() && !code.is_some_and(|c| (400..500).contains(&c)) {
                return Err(DataError::InvalidInput);
            }
            retries += 1;
            due = now.saturating_add(retry_delay(retries));
            if *account_cooldown {
                tx.execute("UPDATE delivery_accounts SET cooldown_ms=max(cooldown_ms,?2),health='temporary_rejection' WHERE account_id=?1",
                    params![claim.account_id,due])?;
            }
            if cancelled {
                ("cancelled", "execution_cancelled", *code, "info")
            } else if suppressed(&tx, claim)? {
                ("suppressed", "recipient_suppressed", *code, "warning")
            } else if retries >= MAX_SAFE_RETRIES {
                ("failed", "retry_budget_exhausted", *code, "error")
            } else {
                ("retry_wait", *reason, *code, "warning")
            }
        }
        Outcome::Failed {
            reason,
            code,
            pause_account,
        } => {
            if boundary.is_some() && !code.is_some_and(|c| (500..600).contains(&c)) {
                return Err(DataError::InvalidInput);
            }
            if *pause_account {
                pause_bad_account(&tx, claim, now, reason)?;
            }
            ("failed", *reason, *code, "error")
        }
    };
    tx.execute("UPDATE delivery_attempts SET finished_at_ms=?1,outcome=?2,reason=?3,smtp_code=?4,provider_queue_id=?5 WHERE id=?6",
        params![now,state,reason,code,provider,claim.attempt_id])?;
    tx.execute(
        "UPDATE delivery_jobs SET state=?1,due_ms=?2,retry_count=?3,last_code=?4,reason=?5,
        accepted_at_ms=CASE WHEN ?1='accepted' THEN ?6 ELSE accepted_at_ms END WHERE id=?7",
        params![state, due, retries, code, reason, now, claim.job_id],
    )?;
    crate::sequences::on_outcome(&tx, claim.job_id, state, now)?;
    audit(&tx, now, severity, "job", reason, claim.entity(), code)?;
    if state == "retry_wait" {
        audit(
            &tx,
            now,
            "info",
            "job",
            "retry_scheduled",
            claim.entity(),
            code,
        )?;
    }
    complete(&tx, claim.execution_id, now)?;
    tx.commit()?;
    Ok(())
}

/// Only call after acquiring the exclusive workspace profile lock and before starting workers.
pub fn recover(db: &mut Connection, now: i64) -> DataResult<(usize, usize)> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if tx.execute("UPDATE dispatch_control SET suspended=1,updated_at_ms=?1 WHERE singleton=1 AND suspended=0",[now])?==1 {
        audit(&tx,now,"warning","recovery","restart_dispatch_suspended",Entity::default(),None)?;
    }
    let rows = tx
        .prepare(
            "SELECT j.id,a.id,j.execution_id,e.campaign_id,j.account_id,a.submission_at_ms,e.state,
        EXISTS(SELECT 1 FROM suppressions WHERE email_key=j.email_key)
        FROM delivery_jobs j JOIN delivery_attempts a ON a.job_id=j.id AND a.finished_at_ms IS NULL
        JOIN delivery_executions e ON e.id=j.execution_id WHERE j.state='sending' ORDER BY j.id",
        )?
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, bool>(7)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut uncertain = 0;
    let mut released = 0;
    for (job, attempt, execution, campaign, account, boundary, state, suppressed) in rows {
        let (job_state, attempt_state, reason) = if boundary.is_some() {
            uncertain += 1;
            ("uncertain", "uncertain", "recovered_possible_submission")
        } else {
            released += 1;
            if state == "cancelled" {
                ("cancelled", "cancelled", "execution_cancelled")
            } else if suppressed {
                ("suppressed", "suppressed", "recipient_suppressed")
            } else {
                ("queued", "released", "recovered_before_submission")
            }
        };
        tx.execute(
            "UPDATE delivery_attempts SET finished_at_ms=?1,outcome=?2,reason=?3 WHERE id=?4",
            params![now, attempt_state, reason, attempt],
        )?;
        tx.execute(
            "UPDATE delivery_jobs SET state=?1,due_ms=?2,reason=?3 WHERE id=?4",
            params![job_state, now, reason, job],
        )?;
        audit(
            &tx,
            now,
            "warning",
            "recovery",
            reason,
            Entity {
                campaign: Some(campaign),
                execution: Some(execution),
                job: Some(job),
                account: Some(account),
            },
            None,
        )?;
    }
    sweep_completed(&tx, now)?;
    audit(
        &tx,
        now,
        "info",
        "recovery",
        "workspace_opened",
        Entity::default(),
        None,
    )?;
    tx.commit()?;
    Ok((released, uncertain))
}

pub fn resolve(
    db: &mut Connection,
    job: i64,
    expected: &str,
    action: Resolution,
    confirmed: bool,
    now: i64,
) -> DataResult<()> {
    if !confirmed {
        return Err(DataError::InvalidInput);
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (state,execution,campaign,account,execution_state,suppressed): (String,i64,i64,i64,String,bool) = tx.query_row(
        "SELECT j.state,j.execution_id,e.campaign_id,j.account_id,e.state,EXISTS(SELECT 1 FROM suppressions WHERE email_key=j.email_key)
        FROM delivery_jobs j JOIN delivery_executions e ON e.id=j.execution_id WHERE j.id=?1",
        [job],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?)),
    )?;
    if state != expected {
        return Err(DataError::Conflict);
    }
    let (next, reason) = match (state.as_str(), action) {
        ("uncertain", Resolution::ConfirmAccepted) => ("accepted", "operator_confirmed_acceptance"),
        ("uncertain" | "failed", Resolution::Cancel) => ("cancelled", "operator_cancelled_job"),
        ("failed", Resolution::Retry) if !suppressed && execution_state != "cancelled" => {
            ("queued", "operator_authorized_retry")
        }
        ("uncertain", Resolution::ResendUncertain)
            if !suppressed && execution_state != "cancelled" =>
        {
            ("queued", "operator_authorized_possible_duplicate")
        }
        _ => return Err(DataError::Conflict),
    };
    if next == "queued" && execution_state == "complete" {
        tx.execute(
            "UPDATE delivery_executions SET state='paused',updated_at_ms=?2 WHERE id=?1",
            params![execution, now],
        )?;
    }
    tx.execute("UPDATE delivery_jobs SET state=?2,due_ms=?3,reason=?4,retry_count=CASE WHEN ?2='queued' THEN 0 ELSE retry_count END,
        accepted_at_ms=CASE WHEN ?2='accepted' THEN ?3 ELSE accepted_at_ms END WHERE id=?1",
        params![job,next,now,reason])?;
    audit(
        &tx,
        now,
        "warning",
        "job",
        reason,
        Entity {
            campaign: Some(campaign),
            execution: Some(execution),
            job: Some(job),
            account: Some(account),
        },
        None,
    )?;
    complete(&tx, execution, now)?;
    tx.commit()?;
    Ok(())
}

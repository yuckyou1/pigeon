use rusqlite::{Connection, Row, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::{
    contacts::{DataError, DataResult, clean},
    templates::decode,
};

use super::{Entity, audit, queue::complete, schedule::Policy};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Controls {
    pub suspended: bool,
    pub updated_at_ms: i64,
}

pub fn control(db: &Connection) -> DataResult<Controls> {
    Ok(db.query_row(
        "SELECT suspended,updated_at_ms FROM dispatch_control WHERE singleton=1",
        [],
        |r| {
            Ok(Controls {
                suspended: r.get(0)?,
                updated_at_ms: r.get(1)?,
            })
        },
    )?)
}

pub fn set_suspended(
    db: &mut Connection,
    suspended: bool,
    confirmed: bool,
    now: i64,
) -> DataResult<Controls> {
    if !suspended && !confirmed {
        return Err(DataError::InvalidInput);
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let last = tx.query_row(
        "SELECT last_clock_ms FROM dispatch_control WHERE singleton=1",
        [],
        |r| r.get::<_, i64>(0),
    )?;
    if !suspended && now.saturating_add(2000) < last {
        return Err(DataError::Conflict);
    }
    if tx.execute("UPDATE dispatch_control SET suspended=?1,updated_at_ms=?2 WHERE singleton=1 AND suspended<>?1",
        params![suspended,now])?==1 {
        audit(&tx,now,"warning","dispatch",if suspended {"dispatch_suspended"} else {"dispatch_resumed"},Entity::default(),None)?;
    }
    let result = control(&tx)?;
    tx.commit()?;
    Ok(result)
}

pub fn set_account_pause(
    db: &mut Connection,
    account: i64,
    paused: bool,
    now: i64,
) -> DataResult<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if tx.execute("UPDATE delivery_accounts SET paused=?2,health=CASE WHEN ?2=0 THEN 'configured' ELSE health END WHERE account_id=?1",
        params![account,paused])?!=1 {
        return Err(DataError::NotFound);
    }
    audit(
        &tx,
        now,
        "warning",
        "account",
        if paused {
            "account_paused"
        } else {
            "account_resumed"
        },
        Entity {
            account: Some(account),
            ..Entity::default()
        },
        None,
    )?;
    tx.commit()?;
    Ok(())
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionAction {
    Pause,
    Resume,
    Cancel,
}

pub fn execution_action(
    db: &mut Connection,
    id: i64,
    expected: &str,
    action: ExecutionAction,
    now: i64,
) -> DataResult<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (campaign, account, state): (i64, i64, String) = tx.query_row(
        "SELECT campaign_id,account_id,state FROM delivery_executions WHERE id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    if state != expected {
        return Err(DataError::Conflict);
    }
    let (next, code) = match (state.as_str(), action) {
        ("active", ExecutionAction::Pause) => ("paused", "execution_paused"),
        ("paused", ExecutionAction::Resume) => ("active", "execution_resumed"),
        ("active" | "paused", ExecutionAction::Cancel) => ("cancelled", "execution_cancelled"),
        _ => return Err(DataError::Conflict),
    };
    tx.execute(
        "UPDATE delivery_executions SET state=?1,updated_at_ms=?2,scheduler_after_ms=0 WHERE id=?3",
        params![next, now, id],
    )?;
    if next == "cancelled" {
        tx.execute("INSERT INTO operational_events(occurred_at_ms,severity,category,code,campaign_id,execution_id,job_id,account_id)
            SELECT ?2,'info','job','execution_cancelled',?3,execution_id,id,account_id FROM delivery_jobs
            WHERE execution_id=?1 AND state IN ('queued','scheduled','retry_wait')",params![id,now,campaign])?;
        tx.execute("UPDATE delivery_jobs SET state='cancelled',reason='execution_cancelled' WHERE execution_id=?1
            AND state IN ('queued','scheduled','retry_wait')",[id])?;
    }
    audit(
        &tx,
        now,
        "info",
        "campaign",
        code,
        Entity {
            campaign: Some(campaign),
            execution: Some(id),
            account: Some(account),
            ..Entity::default()
        },
        None,
    )?;
    complete(&tx, id, now)?;
    tx.commit()?;
    Ok(())
}

#[derive(Default, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub queued: u32,
    pub scheduled: u32,
    pub sending: u32,
    pub retry_wait: u32,
    pub accepted: u32,
    pub failed: u32,
    pub uncertain: u32,
    pub suppressed: u32,
    pub cancelled: u32,
    pub bounced: u32,
    pub total: u32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Execution {
    pub id: i64,
    pub revision_id: i64,
    pub revision_number: i64,
    pub sequence: i64,
    pub state: String,
    pub status: &'static str,
    pub account_id: i64,
    pub account_paused: bool,
    pub account_health: String,
    pub global_suspended: bool,
    pub created_at_ms: i64,
    pub next_eligible_ms: Option<i64>,
    pub last_accepted_ms: Option<i64>,
    pub metrics: Metrics,
}

pub fn executions(
    db: &Connection,
    campaign: i64,
    offset: u32,
    now: i64,
) -> DataResult<Vec<Execution>> {
    let suspended = control(db)?.suspended;
    let rows = db.prepare_cached("SELECT e.id,e.revision_id,r.version,e.sequence,e.state,e.account_id,e.created_at_ms,
        a.paused,a.health,e.policy FROM delivery_executions e JOIN delivery_accounts a ON a.account_id=e.account_id
        JOIN campaign_revisions r ON r.id=e.revision_id WHERE e.campaign_id=?1 AND e.sequence_parent_id IS NULL ORDER BY e.id DESC LIMIT 20 OFFSET ?2")?
        .query_map(params![campaign,offset],|r| Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?,
            r.get::<_,String>(4)?,r.get::<_,i64>(5)?,r.get::<_,i64>(6)?,r.get::<_,bool>(7)?,r.get::<_,String>(8)?,r.get::<_,String>(9)?)))?
        .collect::<Result<Vec<_>,_>>()?;
    let mut result = Vec::new();
    for (
        id,
        revision_id,
        revision_number,
        sequence,
        state,
        account_id,
        created_at_ms,
        account_paused,
        account_health,
        policy,
    ) in rows
    {
        let mut metrics = Metrics::default();
        let mut queued_at = None;
        let mut last_accepted_ms = None;
        for r in db.prepare_cached("SELECT state,count(*),min(due_ms),max(CASE WHEN reason='smtp_accepted' THEN accepted_at_ms END)
            FROM delivery_jobs WHERE execution_id=?1 GROUP BY state")?
            .query_map([id],|r| Ok((r.get::<_,String>(0)?,r.get::<_,u32>(1)?,r.get::<_,i64>(2)?,r.get::<_,Option<i64>>(3)?)))? {
            let (status,count,due,accepted) = r?;
            metrics.total+=count;
            if matches!(status.as_str(),"queued"|"scheduled"|"retry_wait") {
                queued_at = Some(queued_at.map_or(due, |prev: i64| prev.min(due)));
            }
            if status=="accepted" { last_accepted_ms=accepted; }
            match status.as_str() {
                "queued"=>metrics.queued=count, "scheduled"=>metrics.scheduled=count, "sending"=>metrics.sending=count,
                "retry_wait"=>metrics.retry_wait=count, "accepted"=>metrics.accepted=count, "failed"=>metrics.failed=count,
                "uncertain"=>metrics.uncertain=count, "suppressed"=>metrics.suppressed=count, "cancelled"=>metrics.cancelled=count,
                "bounced"=>metrics.bounced=count, _=>return Err(DataError::Unavailable),
            }
        }
        let next_followup: Option<i64> = db.query_row(
            "SELECT min(j.due_ms) FROM delivery_executions e JOIN delivery_jobs j ON j.execution_id=e.id
             JOIN sequence_followups f ON f.job_id=j.id JOIN sequence_enrollments n ON n.id=f.enrollment_id
             WHERE e.sequence_parent_id=?1 AND j.state IN ('queued','scheduled','retry_wait')
               AND n.state IN ('waiting','follow_up_due','active')", [id], |r| r.get(0),
        )?;
        if let Some(due) = next_followup {
            queued_at = Some(queued_at.map_or(due, |current| current.min(due)));
        }
        let sequence_review: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sequence_enrollments WHERE execution_id=?1 AND state='review_required')",
            [id], |r| r.get(0),
        )?;
        let next_eligible_ms =
            if state == "active" && !account_paused && !suspended && metrics.sending == 0 {
                queued_at
                    .map(|due| {
                        let policy: Policy = decode(policy)?;
                        super::schedule::next_available(db, account_id, &policy, now.max(due))
                    })
                    .transpose()?
            } else {
                None
            };
        let status = match state.as_str() {
            "cancelled" => "Cancelled",
            "complete" if metrics.failed + metrics.bounced > 0 => "Completed with failures",
            "complete" => "Completed",
            _ if metrics.uncertain > 0 || (sequence_review && next_eligible_ms.is_none()) => {
                "Needs attention"
            }
            _ if state == "paused" || account_paused || suspended => "Paused",
            _ if next_eligible_ms.is_some_and(|due| due > now) => "Scheduled",
            _ => "Running",
        };
        result.push(Execution {
            id,
            revision_id,
            revision_number,
            sequence,
            state,
            status,
            account_id,
            account_paused,
            account_health,
            global_suspended: suspended,
            created_at_ms,
            next_eligible_ms,
            last_accepted_ms,
            metrics,
        });
    }
    Ok(result)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobQuery {
    pub execution_id: i64,
    pub after_id: i64,
    pub search: String,
    pub state: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: i64,
    pub email: String,
    pub message_id: String,
    pub state: String,
    pub due_ms: i64,
    pub accepted_at_ms: Option<i64>,
    pub attempt_count: u32,
    pub reason: Option<String>,
    pub smtp_code: Option<u16>,
}

pub fn jobs(db: &Connection, input: &JobQuery) -> DataResult<Vec<Job>> {
    let search = clean(&input.search, 128)?;
    Ok(db.prepare_cached("SELECT j.id,json_extract(r.summary,'$.email'),j.message_id,j.state,j.due_ms,
        j.accepted_at_ms,j.attempt_count,j.reason,j.last_code
        FROM delivery_jobs j JOIN campaign_recipients r ON r.revision_id=j.revision_id AND r.position=j.position
        WHERE j.execution_id=?1 AND j.id>?2 AND (?3 IS NULL OR j.state=?3)
        AND (?4='' OR instr(lower(j.email_key),lower(?4))>0)
        ORDER BY j.id LIMIT 51")?
        .query_map(params![input.execution_id,input.after_id,input.state,search],|r| Ok(Job {
            id:r.get(0)?,email:r.get(1)?,message_id:r.get(2)?,state:r.get(3)?,due_ms:r.get(4)?,accepted_at_ms:r.get(5)?,
            attempt_count:r.get(6)?,reason:r.get(7)?,smtp_code:r.get(8)?,
        }))?.collect::<Result<Vec<_>,_>>()?)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attempt {
    pub id: i64,
    pub generation: i64,
    pub started_at_ms: i64,
    pub submission_at_ms: Option<i64>,
    pub finished_at_ms: Option<i64>,
    pub outcome: Option<String>,
    pub reason: Option<String>,
    pub smtp_code: Option<u16>,
    pub provider_queue_id: Option<String>,
}

pub fn attempt_history(db: &Connection, job: i64, before: Option<i64>) -> DataResult<Vec<Attempt>> {
    Ok(db.prepare_cached("SELECT id,generation,started_at_ms,submission_at_ms,finished_at_ms,outcome,reason,smtp_code,provider_queue_id
        FROM delivery_attempts WHERE job_id=?1 AND id<?2 ORDER BY id DESC LIMIT 51")?
        .query_map(params![job,before.unwrap_or(i64::MAX)],|r| Ok(Attempt {
            id:r.get(0)?,generation:r.get(1)?,started_at_ms:r.get(2)?,submission_at_ms:r.get(3)?,finished_at_ms:r.get(4)?,
            outcome:r.get(5)?,reason:r.get(6)?,smtp_code:r.get(7)?,provider_queue_id:r.get(8)?,
        }))?.collect::<Result<Vec<_>,_>>()?)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: i64,
    pub occurred_at_ms: i64,
    pub severity: String,
    pub category: String,
    pub code: String,
    pub campaign_id: Option<i64>,
    pub execution_id: Option<i64>,
    pub job_id: Option<i64>,
    pub account_id: Option<i64>,
    pub smtp_code: Option<u16>,
}

fn event(r: &Row<'_>) -> rusqlite::Result<Event> {
    Ok(Event {
        id: r.get(0)?,
        occurred_at_ms: r.get(1)?,
        severity: r.get(2)?,
        category: r.get(3)?,
        code: r.get(4)?,
        campaign_id: r.get(5)?,
        execution_id: r.get(6)?,
        job_id: r.get(7)?,
        account_id: r.get(8)?,
        smtp_code: r.get(9)?,
    })
}

pub fn events(
    db: &Connection,
    before: Option<i64>,
    category: Option<&str>,
    search: &str,
    export: bool,
) -> DataResult<Vec<Event>> {
    let search = clean(search, 80)?.to_ascii_lowercase();
    let limit = if export { 1000 } else { 51 };
    Ok(db.prepare_cached("SELECT id,occurred_at_ms,severity,category,code,campaign_id,execution_id,job_id,account_id,smtp_code
        FROM operational_events WHERE id<?1 AND (?2 IS NULL OR category=?2)
        AND (?3='' OR instr(code,?3)>0 OR severity=?3 OR CAST(execution_id AS TEXT)=?3 OR CAST(job_id AS TEXT)=?3)
        ORDER BY id DESC LIMIT ?4")?
        .query_map(params![before.unwrap_or(i64::MAX),category,search,limit],event)?
        .collect::<Result<Vec<_>,_>>()?)
}

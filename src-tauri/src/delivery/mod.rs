mod activate;
mod queue;
mod reports;
pub mod schedule;
pub mod transport;

use rusqlite::{Connection, params};

use crate::contacts::DataResult;

pub use activate::{Confirmation, LaunchPreview, launch, launch_preview, launch_with_sequence};
pub use queue::{
    Claim, Outcome, Resolution, begin_submission, claim, defer, finish, inbox_ready, recover,
    resolve,
};
pub use reports::{
    Attempt, Controls, Event, Execution, ExecutionAction, Job, JobQuery, attempt_history, control,
    events, execution_action, executions, jobs, set_account_pause, set_suspended,
};

#[derive(Clone, Copy, Default)]
pub(crate) struct Entity {
    pub campaign: Option<i64>,
    pub execution: Option<i64>,
    pub job: Option<i64>,
    pub account: Option<i64>,
}

pub(crate) fn audit(
    db: &Connection,
    now: i64,
    severity: &str,
    category: &str,
    code: &str,
    entity: Entity,
    smtp: Option<u16>,
) -> DataResult<()> {
    db.execute("INSERT INTO operational_events(occurred_at_ms,severity,category,code,campaign_id,execution_id,job_id,account_id,smtp_code)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![now,severity,category,code,entity.campaign,entity.execution,entity.job,entity.account,smtp])?;
    Ok(())
}

pub fn record_preparation(db: &Connection, now: i64, campaign: i64) -> DataResult<()> {
    audit(
        db,
        now,
        "info",
        "campaign",
        "revision_prepared",
        Entity {
            campaign: Some(campaign),
            ..Entity::default()
        },
        None,
    )
}

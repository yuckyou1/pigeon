use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    accounts::{self, Endpoint},
    attachments::Attachment,
    campaigns::{self, Prepared, Rate},
    contacts::{self, DataError, DataResult},
    storage::digest_hex,
    templates,
};

use super::{
    Entity, audit,
    schedule::{self, Policy},
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchPreview {
    pub campaign_id: i64,
    pub revision_id: i64,
    pub revision_number: i64,
    pub digest: String,
    pub sender_email: String,
    pub sender_name: String,
    pub eligible: u32,
    pub excluded: u32,
    pub newly_suppressed: u32,
    pub previous_execution: Option<i64>,
    pub previous_state: Option<String>,
    pub possible_overlap: u32,
    pub account_timezone: String,
    pub earliest_ms: i64,
    pub estimated_calendar_days: u32,
    pub policy: Policy,
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Confirmation {
    pub campaign_id: i64,
    pub revision_id: i64,
    pub confirmation_key: String,
    pub digest: String,
    pub previous_execution: Option<i64>,
    pub eligible: u32,
    pub responsible_use: bool,
    pub confirm_repeat: bool,
}

pub(super) fn fingerprint(endpoint: &Endpoint, email: &str, name: &str) -> DataResult<String> {
    Ok(digest_hex(&Sha256::digest(templates::encode(&(
        endpoint, email, name,
    ))?)))
}

pub(super) fn live_fingerprint(db: &Connection, id: i64) -> DataResult<String> {
    let smtp = accounts::smtp_configuration(db, id)?;
    if !smtp.has_credential {
        return Err(DataError::CredentialRequired);
    }
    let (email, name): (String, String) = db.query_row(
        "SELECT sender_email,sender_name FROM email_accounts WHERE id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    fingerprint(&smtp.endpoint, &email, &name)
}

fn policy(prepared: &Prepared) -> Policy {
    Policy {
        schedule: prepared.frozen.draft.content.schedule.clone(),
        rate: prepared.frozen.effective_rate.clone(),
        start_ms: prepared.frozen.scheduled_start_ms,
        message_limit: prepared.validation.message_limit_bytes,
    }
}

fn estimated_days(policy: &Policy, rate: &Rate, count: u32) -> u32 {
    let minutes = |value: &str| -> u32 {
        value
            .split_once(':')
            .and_then(|(h, m)| Some(h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?))
            .unwrap_or(0)
    };
    let window = minutes(&policy.schedule.closes).saturating_sub(minutes(&policy.schedule.opens));
    let volume = u32::from(rate.daily)
        .min(window.div_ceil(60) * u32::from(rate.hourly))
        .min((window * 60).div_ceil(rate.interval_seconds.max(1)))
        .max(1);
    let working_days = count.div_ceil(volume).saturating_sub(1);
    1 + (working_days * 7).div_ceil(policy.schedule.days.len().max(1) as u32)
}

fn latest(db: &Connection, revision: i64) -> DataResult<Option<(i64, i64, String)>> {
    Ok(db.query_row(
         "SELECT id,sequence,state FROM delivery_executions WHERE revision_id=?1 AND sequence_parent_id IS NULL ORDER BY sequence DESC LIMIT 1",
        [revision], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
    ).optional()?)
}

pub(super) fn allowed_target(endpoint: &Endpoint, controlled: bool) -> bool {
    !controlled || matches!(endpoint.host.as_str(), "localhost" | "127.0.0.1" | "::1")
}

pub(super) fn synthetic_address(email: &str) -> bool {
    email
        .rsplit_once('@')
        .is_some_and(|(_, domain)| domain.to_ascii_lowercase().ends_with(".test"))
}

fn inspect(
    db: &Connection,
    prepared: &Prepared,
    now: i64,
    controlled: bool,
) -> DataResult<LaunchPreview> {
    let sender = prepared
        .frozen
        .sender
        .as_ref()
        .ok_or(DataError::InvalidField)?;
    let configured = accounts::smtp_configuration(db, sender.account_id)?;
    if !configured.has_credential {
        return Err(DataError::CredentialRequired);
    }
    let (email, name): (String, String) = db.query_row(
        "SELECT sender_email,sender_name FROM email_accounts WHERE id=?1",
        [sender.account_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if contacts::email_key(&email)? != contacts::email_key(&sender.email)?
        || name != sender.name
        || !allowed_target(&configured.endpoint, controlled)
        || (controlled
            && (!synthetic_address(&email)
                || (!sender.reply_to.is_empty() && !synthetic_address(&sender.reply_to))))
    {
        return Err(DataError::InvalidField);
    }
    if controlled
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM campaign_recipients
        WHERE revision_id=?1 AND eligible=1 AND NOT email_key LIKE '%.test')",
            [prepared.id],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(DataError::InvalidEmail);
    }
    if db.query_row(
        "SELECT archived FROM campaigns WHERE id=?1",
        [prepared.campaign_id],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(DataError::Conflict);
    }
    let (currently_eligible,newly_suppressed): (u32,u32) = db.query_row(
        "SELECT count(*) FILTER(WHERE s.email_key IS NULL),count(*) FILTER(WHERE s.email_key IS NOT NULL)
         FROM campaign_recipients r LEFT JOIN suppressions s ON r.email_key=s.email_key
         WHERE r.revision_id=?1 AND r.eligible=1",
        [prepared.id],|r| Ok((r.get(0)?,r.get(1)?)),
    )?;
    let previous = latest(db, prepared.id)?;
    let possible_overlap = db.query_row(
        "SELECT count(DISTINCT email_key) FROM delivery_jobs
        WHERE revision_id=?1 AND state IN ('accepted','uncertain','sending','bounced')",
        [prepared.id],
        |r| r.get(0),
    )?;
    let mut policy = policy(prepared);
    policy.message_limit = policy
        .message_limit
        .min(crate::attachments::limits(db)?.message_bytes);
    let rate = schedule::current_rate(db, sender.account_id, &policy.rate)?;
    policy.rate = rate.clone();
    let account_timezone: Option<String> = db
        .query_row(
            "SELECT timezone FROM delivery_accounts WHERE account_id=?1",
            [sender.account_id],
            |r| r.get(0),
        )
        .optional()?;
    let earliest_ms = if account_timezone.is_some() {
        schedule::next_available(db, sender.account_id, &policy, now)?
    } else {
        schedule::next_window(&policy, now)?
    };
    let mut digest = Sha256::new();
    digest.update(templates::encode(&(
        prepared.id,
        &email,
        &name,
        &configured.endpoint,
        &policy,
        &previous,
        possible_overlap,
        &account_timezone,
    ))?);
    let mut suppressed=db.prepare_cached("SELECT r.email_key FROM campaign_recipients r JOIN suppressions s ON s.email_key=r.email_key
        WHERE r.revision_id=?1 AND r.eligible=1 ORDER BY r.position")?;
    for row in suppressed.query_map([prepared.id], |r| r.get::<_, String>(0))? {
        let email = row?;
        digest.update((email.len() as u64).to_le_bytes());
        digest.update(email.as_bytes());
    }
    Ok(LaunchPreview {
        campaign_id: prepared.campaign_id,
        revision_id: prepared.id,
        revision_number: prepared.version,
        digest: digest_hex(&digest.finalize()),
        sender_email: sender.email.clone(),
        sender_name: sender.name.clone(),
        eligible: currently_eligible,
        excluded: (prepared.validation.counts.unique as u32).saturating_sub(currently_eligible),
        newly_suppressed,
        previous_execution: previous.as_ref().map(|o| o.0),
        previous_state: previous.map(|o| o.2),
        possible_overlap,
        account_timezone: account_timezone.unwrap_or_else(|| policy.schedule.timezone.clone()),
        earliest_ms,
        estimated_calendar_days: estimated_days(&policy, &rate, currently_eligible),
        policy,
        attachments: prepared.frozen.attachment_references(),
    })
}

pub fn launch_preview(
    db: &Connection,
    campaign: i64,
    revision: i64,
    now: i64,
    controlled: bool,
) -> DataResult<LaunchPreview> {
    inspect(
        db,
        &campaigns::prepared(db, campaign, revision)?,
        now,
        controlled,
    )
}

pub fn launch(
    db: &mut Connection,
    input: &Confirmation,
    now: i64,
    controlled: bool,
) -> DataResult<i64> {
    launch_with_sequence(db, input, now, controlled, None)
}

pub fn launch_with_sequence(
    db: &mut Connection,
    input: &Confirmation,
    now: i64,
    controlled: bool,
    sequence: Option<(&std::path::Path, &crate::sequences::Approval)>,
) -> DataResult<i64> {
    if !input.responsible_use
        || uuid::Uuid::parse_str(&input.confirmation_key).is_err()
        || input.confirmation_key.len() != 36
        || input.confirm_repeat != input.previous_execution.is_some()
        || sequence.is_some_and(|(_, approval)| !approval.confirmed)
    {
        return Err(DataError::InvalidInput);
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some((id,campaign,revision,seq,digest)) = tx.query_row(
        "SELECT id,campaign_id,revision_id,sequence,confirmation_digest FROM delivery_executions WHERE confirmation_key=?1 AND sequence_parent_id IS NULL",
        [&input.confirmation_key], |r| Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?,r.get::<_,String>(4)?))
    ).optional()? {
        let previous = if seq>1 { Some(tx.query_row("SELECT id FROM delivery_executions WHERE revision_id=?1 AND sequence=?2 AND sequence_parent_id IS NULL",
            params![revision,seq-1],|r| r.get::<_,i64>(0))?) } else { None };
        let prior: Option<(i64,String)> = tx.query_row("SELECT version_id,approval_digest FROM sequence_runs WHERE execution_id=?1",
            [id], |r| Ok((r.get(0)?,r.get(1)?))).optional()?;
        let same_sequence = prior.as_ref().map(|(id,digest)| (*id,digest.as_str()))
            == sequence.map(|(_, approval)| (approval.version_id,approval.digest.as_str()));
        if campaign==input.campaign_id && revision==input.revision_id && previous==input.previous_execution && digest==input.digest && same_sequence {
            return Ok(id);
        }
        return Err(DataError::Conflict);
    }
    let prepared = campaigns::prepared(&tx, input.campaign_id, input.revision_id)?;
    let preview = inspect(&tx, &prepared, now, controlled)?;
    if preview.eligible == 0
        || preview.eligible != input.eligible
        || preview.previous_execution != input.previous_execution
        || preview.digest != input.digest
    {
        return Err(DataError::PreviewRequired);
    }
    if let Some(previous) = preview.previous_execution {
        if tx.query_row("SELECT EXISTS(SELECT 1 FROM delivery_jobs j JOIN delivery_executions e ON e.id=j.execution_id
            WHERE (j.execution_id=?1 OR e.sequence_parent_id=?1) AND j.state IN ('queued','scheduled','sending','retry_wait','uncertain'))",
            [previous], |r| r.get::<_,bool>(0))? {
            return Err(DataError::Conflict);
        }
        if !matches!(
            preview.previous_state.as_deref(),
            Some("complete" | "cancelled")
        ) {
            return Err(DataError::Conflict);
        }
    }
    if let Some((root, approval)) = sequence {
        let checked = crate::sequences::review(
            &tx,
            root,
            input.campaign_id,
            input.revision_id,
            approval.version_id,
        )?;
        if checked.digest != approval.digest {
            return Err(DataError::PreviewRequired);
        }
    }
    let sender = prepared
        .frozen
        .sender
        .as_ref()
        .ok_or(DataError::InvalidField)?;
    let account = sender.account_id;
    let print = live_fingerprint(&tx, account)?;
    tx.execute("INSERT INTO delivery_accounts(account_id,timezone) VALUES(?1,?2) ON CONFLICT(account_id) DO NOTHING",
        params![account,preview.account_timezone])?;
    tx.execute("INSERT INTO delivery_executions(campaign_id,revision_id,account_id,sequence,confirmation_key,confirmation_digest,config_fingerprint,policy,state,created_at_ms,updated_at_ms)
        VALUES(?1,?2,?3,(SELECT coalesce(max(sequence),0)+1 FROM delivery_executions WHERE revision_id=?2 AND sequence_parent_id IS NULL),?4,?5,?6,?7,'active',?8,?8)",
        params![input.campaign_id,input.revision_id,account,input.confirmation_key,input.digest,print,templates::encode(&preview.policy)?,now])?;
    let id = tx.last_insert_rowid();
    let created = tx.execute(
        "INSERT INTO delivery_jobs(execution_id,revision_id,account_id,position,email_key,message_id,state,due_ms,reason)
         SELECT ?1,r.revision_id,?2,r.position,r.email_key,'<'||lower(hex(randomblob(16)))||'@pigeon.local>',
         CASE WHEN s.email_key IS NOT NULL THEN 'suppressed' WHEN ?4>?5 THEN 'scheduled' ELSE 'queued' END,?4,
         CASE WHEN s.email_key IS NOT NULL THEN 'recipient_suppressed' END
         FROM campaign_recipients r LEFT JOIN suppressions s ON r.email_key=s.email_key WHERE r.revision_id=?3 AND r.eligible=1",
        params![id,account,input.revision_id,preview.earliest_ms,now],
    )?;
    if created != prepared.validation.counts.eligible {
        return Err(DataError::Conflict);
    }
    if let Some((_, approval)) = sequence {
        crate::sequences::enroll(&tx, id, approval, now)?;
    }
    let entity = Entity {
        campaign: Some(input.campaign_id),
        execution: Some(id),
        account: Some(account),
        ..Entity::default()
    };
    audit(
        &tx,
        now,
        "info",
        "campaign",
        "execution_launched",
        entity,
        None,
    )?;
    audit(&tx, now, "info", "campaign", "queue_created", entity, None)?;
    tx.commit()?;
    Ok(id)
}

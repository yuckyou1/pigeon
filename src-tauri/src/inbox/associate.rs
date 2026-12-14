use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;

use super::mime::{Parsed, Payload};
use crate::contacts::{DataError, DataResult, email_key};

const CLOCK_SKEW: i64 = 5 * 60_000;
const HINT_AGE: i64 = 90 * 86_400_000;

#[derive(Debug)]
struct Job {
    id: i64,
    account: i64,
    root: i64,
    campaign: i64,
    email: String,
    sender: Option<String>,
    reply_to: Option<String>,
    authorized_ms: i64,
    accepted_ms: Option<i64>,
}

const JOB_FIELDS: &str = "j.id,j.account_id,coalesce(c.root_job_id,j.id),e.campaign_id,j.email_key,
    json_extract(r.frozen,'$.sender.email'),json_extract(r.frozen,'$.sender.replyTo'),
    coalesce(j.accepted_at_ms,(SELECT max(a.submission_at_ms) FROM delivery_attempts a WHERE a.job_id=j.id)),j.accepted_at_ms
    FROM delivery_jobs j JOIN delivery_executions e ON e.id=j.execution_id
    JOIN campaign_revisions r ON r.id=j.revision_id
    LEFT JOIN inbox_conversation_jobs cj ON cj.job_id=j.id LEFT JOIN inbox_conversations c ON c.id=cj.conversation_id";

fn job_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<Job>> {
    let authorized: Option<i64> = row.get(7)?;
    let Some(authorized_ms) = authorized else {
        return Ok(None);
    };
    Ok(Some(Job {
        id: row.get(0)?,
        account: row.get(1)?,
        root: row.get(2)?,
        campaign: row.get(3)?,
        email: row.get(4)?,
        sender: row.get(5)?,
        reply_to: row.get(6)?,
        authorized_ms,
        accepted_ms: row.get(8)?,
    }))
}

fn by_id(db: &Connection, job: i64) -> DataResult<Option<Job>> {
    Ok(db
        .prepare_cached(&format!("SELECT {JOB_FIELDS} WHERE j.id=?1"))?
        .query_row([job], job_row)
        .optional()?
        .flatten())
}

fn by_header(db: &Connection, message_id: &str) -> DataResult<Option<Job>> {
    Ok(db
        .prepare_cached(&format!("SELECT {JOB_FIELDS} WHERE j.message_id=?1"))?
        .query_row([message_id], job_row)
        .optional()?
        .flatten())
}

pub(crate) fn conversation(db: &Connection, job: i64, account: i64, now: i64) -> DataResult<i64> {
    db.execute(
        "INSERT INTO inbox_conversations(account_id,root_job_id,created_ms) VALUES(?1,?2,?3) ON CONFLICT DO NOTHING",
        params![account, job, now],
    )?;
    let id = db.query_row(
        "SELECT id FROM inbox_conversations WHERE root_job_id=?1 AND account_id=?2",
        params![job, account],
        |row| row.get(0),
    )?;
    link_outgoing(db, id, job)?;
    Ok(id)
}

pub(crate) fn link_outgoing(db: &Connection, conversation_id: i64, job: i64) -> DataResult<()> {
    if db.execute(
        "INSERT INTO inbox_conversation_jobs(job_id,conversation_id)
         SELECT j.id,c.id FROM delivery_jobs j JOIN inbox_conversations c ON j.account_id=c.account_id
         WHERE j.id=?1 AND c.id=?2
         ON CONFLICT(job_id) DO UPDATE SET conversation_id=excluded.conversation_id
         WHERE inbox_conversation_jobs.conversation_id=excluded.conversation_id",
        params![job, conversation_id],
    )? != 1 { return Err(DataError::Conflict); }
    Ok(())
}

fn at_mailbox(db: &Connection, job: &Job, to: &[String]) -> DataResult<bool> {
    let username: Option<String> = db
        .query_row(
            "SELECT username FROM email_endpoints WHERE account_id=?1 AND protocol='imap'",
            [job.account],
            |row| row.get(0),
        )
        .optional()?;
    Ok([
        job.sender.as_deref(),
        job.reply_to.as_deref(),
        username.as_deref(),
    ]
    .into_iter()
    .flatten()
    .filter_map(|identity| email_key(identity).ok())
    .any(|key| to.contains(&key)))
}

struct Decision {
    classification: &'static str,
    confidence: &'static str,
    evidence: &'static str,
    job: Option<Job>,
    candidates: Vec<Job>,
}

impl Decision {
    fn unmatched(
        classification: &'static str,
        confidence: &'static str,
        evidence: &'static str,
        candidates: Vec<Job>,
    ) -> Self {
        Self {
            classification,
            confidence,
            evidence,
            job: None,
            candidates,
        }
    }
    fn confirmed(job: Job, classification: &'static str, evidence: &'static str) -> Self {
        Self {
            classification,
            confidence: "confirmed",
            evidence,
            job: Some(job),
            candidates: Vec::new(),
        }
    }
}

fn decide(db: &Connection, account: i64, message: &Parsed) -> DataResult<Decision> {
    let payload = &message.payload;
    let mut cross_account = false;
    let mut matches = BTreeMap::new();
    let mut references = payload
        .in_reply_to
        .iter()
        .map(|id| (id, true))
        .chain(payload.references.iter().rev().map(|id| (id, false)))
        .collect::<Vec<_>>();
    if payload.report
        && let Some(original) = &payload.original_id
    {
        references.insert(0, (original, true));
    }
    for (header, direct) in references {
        if let Some(job) = by_header(db, header)? {
            if job.account != account {
                cross_account = true;
                continue;
            }
            matches.entry(job.root).or_insert((job, direct));
        }
    }
    if matches.len() > 1 || (cross_account && !matches.is_empty()) {
        return Ok(Decision::unmatched(
            "ambiguous",
            "ambiguous",
            "conflicting_thread_headers",
            matches.into_values().map(|(job, _)| job).collect(),
        ));
    }
    if let Some((_, (job, direct))) = matches.pop_first() {
        let addressed = at_mailbox(db, &job, &payload.to)?;
        let same_sender = payload.sender.as_deref() == Some(job.email.as_str());
        let too_early = message.received_ms.saturating_add(CLOCK_SKEW) < job.authorized_ms;
        if payload.malformed || too_early || !addressed {
            return Ok(Decision::unmatched(
                "ambiguous",
                "ambiguous",
                "incomplete_identity_evidence",
                vec![job],
            ));
        }
        if payload.report {
            if let Some(notice) = &payload.notice
                && notice.email == job.email
                && job.accepted_ms.is_some()
                && payload
                    .original_id
                    .as_deref()
                    .map(|id| by_header(db, id))
                    .transpose()?
                    .flatten()
                    .is_some_and(|original| original.id == job.id)
            {
                return Ok(Decision::confirmed(
                    job,
                    if notice.permanent {
                        "permanent_bounce"
                    } else {
                        "temporary_failure"
                    },
                    "original_message_and_recipient",
                ));
            }
            return Ok(Decision::unmatched(
                "delivery_notice",
                "ambiguous",
                "unverified_delivery_report",
                vec![job],
            ));
        }
        if !same_sender && !direct {
            return Ok(Decision::unmatched(
                "ambiguous",
                "probable",
                "alternate_sender_indirect_reference",
                vec![job],
            ));
        }
        if payload.explicit_opt_out && !same_sender {
            return Ok(Decision::unmatched(
                "ambiguous",
                "probable",
                "alternate_sender_opt_out_review",
                vec![job],
            ));
        }
        let classification = if payload.out_of_office {
            "out_of_office"
        } else if payload.automatic {
            "automatic_reply"
        } else if payload.explicit_opt_out {
            "opt_out"
        } else {
            "human_reply"
        };
        let evidence = if !same_sender {
            "direct_header_alternate_sender"
        } else if direct {
            "direct_header_and_sender"
        } else {
            "reference_header_and_sender"
        };
        return Ok(Decision::confirmed(job, classification, evidence));
    }
    if cross_account {
        return Ok(Decision::unmatched(
            "unrelated",
            "unrelated",
            "foreign_account_header",
            Vec::new(),
        ));
    }
    if let Some(thread) = payload.provider_thread.as_deref() {
        let known = db.prepare_cached(
            "SELECT DISTINCT outgoing_job_id FROM inbox_messages
             WHERE account_id=?1 AND outgoing_job_id IS NOT NULL AND json_extract(payload,'$.providerThread')=?2 LIMIT 24",
        )?.query_map(params![account, thread], |row| row.get::<_, i64>(0))?.collect::<Result<Vec<_>, _>>()?;
        let mut candidates = Vec::new();
        for id in known {
            if let Some(job) = by_id(db, id)?
                && job.account == account
                && payload.sender.as_deref() == Some(job.email.as_str())
                && at_mailbox(db, &job, &payload.to)?
            {
                candidates.push(job);
            }
        }
        if !candidates.is_empty() {
            return Ok(Decision::unmatched(
                "ambiguous",
                "probable",
                "provider_thread_and_sender_hint",
                candidates,
            ));
        }
    }
    if let Some(sender) = payload.sender.as_deref()
        && (message.subject.to_ascii_lowercase().starts_with("re:")
            || payload.explicit_opt_out
            || payload.out_of_office)
    {
        let candidates = db
            .prepare_cached(&format!(
            "SELECT {JOB_FIELDS} WHERE j.account_id=?1 AND j.email_key=?2 AND j.accepted_at_ms>=?3
             AND j.accepted_at_ms<=?4 ORDER BY j.accepted_at_ms DESC LIMIT 32",
        ))?
            .query_map(
                params![
                    account,
                    sender,
                    message.received_ms - HINT_AGE,
                    message.received_ms + CLOCK_SKEW
                ],
                job_row,
            )?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .filter(|job| at_mailbox(db, job, &payload.to).unwrap_or(false))
            .collect::<Vec<_>>();
        if !candidates.is_empty() {
            return Ok(Decision::unmatched(
                "ambiguous",
                "probable",
                "sender_and_reply_hint",
                candidates,
            ));
        }
    }
    if payload.malformed {
        return Ok(Decision::unmatched(
            "ambiguous",
            "ambiguous",
            "malformed_message",
            Vec::new(),
        ));
    }
    Ok(Decision::unmatched(
        if payload.report {
            "delivery_notice"
        } else {
            "unrelated"
        },
        "unrelated",
        "no_matching_thread",
        Vec::new(),
    ))
}

fn apply(
    db: &Connection,
    account: i64,
    id: i64,
    decision: Decision,
    payload: &Payload,
    actor: &str,
    now: i64,
) -> DataResult<()> {
    let job_id = decision.job.as_ref().map(|job| job.id);
    db.execute(
        "UPDATE inbox_messages SET classification=?2,confidence=?3,reason=?4,outgoing_job_id=?5,reviewed=?6 WHERE id=?1",
        params![id, decision.classification, decision.confidence, decision.evidence, job_id, actor == "operator"],
    )?;
    let reference = |job: Option<i64>| -> DataResult<()> {
        db.execute(
            "INSERT INTO inbox_correlations(message_id,job_id,classification,confidence,evidence,actor,occurred_at_ms)
             VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![id, job, decision.classification, decision.confidence, decision.evidence, actor, now],
        )?;
        Ok(())
    };
    reference(job_id)?;
    for candidate in decision.candidates {
        reference(Some(candidate.id))?;
        let conversation = conversation(db, candidate.root, account, now)?;
        signal(db, conversation, id, "review", now)?;
    }
    if let Some(job) = decision.job {
        let conversation = conversation(db, job.root, account, now)?;
        db.execute(
            "INSERT INTO inbox_conversation_messages(message_id,conversation_id) VALUES(?1,?2)
             ON CONFLICT(message_id) DO UPDATE SET conversation_id=excluded.conversation_id",
            params![id, conversation],
        )?;
        let kind = match decision.classification {
            "human_reply" => Some("reply"),
            "opt_out" => Some("opt_out"),
            "permanent_bounce" => Some("bounce"),
            "out_of_office" | "temporary_failure" | "delivery_notice" | "ambiguous" => {
                Some("review")
            }
            _ => None,
        };
        if let Some(kind) = kind {
            signal(db, conversation, id, kind, now)?;
        }
        if decision.classification == "human_reply" && decision.confidence == "confirmed" {
            crate::operations::confirmed_reply(db, conversation, now)?;
        }
        effects(db, &job, id, decision.classification, payload, actor, now)?;
    } else if actor == "operator" {
        db.execute(
            "DELETE FROM inbox_conversation_messages WHERE message_id=?1",
            [id],
        )?;
    }
    Ok(())
}

fn signal(db: &Connection, conversation: i64, id: i64, kind: &str, now: i64) -> DataResult<()> {
    db.execute(
        "INSERT INTO inbox_followup_signals(conversation_id,message_id,kind,occurred_ms)
         VALUES(?1,?2,?3,?4) ON CONFLICT DO NOTHING",
        params![conversation, id, kind, now],
    )?;
    crate::sequences::signal(db, conversation, kind, now)
}

pub fn classify(
    db: &Connection,
    account: i64,
    id: i64,
    received: &Parsed,
    now: i64,
) -> DataResult<()> {
    let decision = decide(db, account, received)?;
    apply(db, account, id, decision, &received.payload, "sync", now)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DecisionInput {
    pub account_id: i64,
    pub message_id: i64,
    pub job_id: Option<i64>,
    pub expected: String,
    pub classification: String,
    pub confirmed: bool,
}

pub fn review(db: &mut Connection, input: DecisionInput, now: i64) -> DataResult<()> {
    if !input.confirmed {
        return Err(DataError::InvalidInput);
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (classification, stored): (String, String) = tx.query_row(
        "SELECT classification,payload FROM inbox_messages WHERE id=?1 AND account_id=?2 AND origin='inbound'",
        params![input.message_id, input.account_id], |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional()?.ok_or(DataError::NotFound)?;
    if classification != input.expected {
        return Err(DataError::Conflict);
    }
    let payload: Payload = serde_json::from_str(&stored).map_err(|_| DataError::InvalidField)?;
    let job = input.job_id.map(|id| by_id(&tx, id)).transpose()?.flatten();
    if job
        .as_ref()
        .is_some_and(|job| job.account != input.account_id)
    {
        return Err(DataError::Conflict);
    }
    let decision = match (input.classification.as_str(), job) {
        ("human_reply", Some(job)) => {
            Decision::confirmed(job, "human_reply", "operator_associated")
        }
        ("automatic_reply", Some(job)) => {
            Decision::confirmed(job, "automatic_reply", "operator_associated")
        }
        ("out_of_office", Some(job)) => {
            Decision::confirmed(job, "out_of_office", "operator_associated")
        }
        ("opt_out", Some(job)) => Decision::confirmed(job, "opt_out", "operator_confirmed_opt_out"),
        ("unrelated", None) => {
            Decision::unmatched("unrelated", "unrelated", "operator_excluded", Vec::new())
        }
        _ => return Err(DataError::InvalidInput),
    };
    tx.execute(
        "UPDATE inbox_followup_signals SET resolved=1 WHERE message_id=?1 AND kind='review'",
        [input.message_id],
    )?;
    apply(
        &tx,
        input.account_id,
        input.message_id,
        decision,
        &payload,
        "operator",
        now,
    )?;
    tx.commit()?;
    Ok(())
}

fn effects(
    db: &Connection,
    job: &Job,
    id: i64,
    classification: &str,
    payload: &Payload,
    actor: &str,
    now: i64,
) -> DataResult<()> {
    let code = match classification {
        "human_reply" => "inbox_human_reply",
        "automatic_reply" => "inbox_automatic_reply",
        "out_of_office" => "inbox_out_of_office",
        "opt_out" => {
            db.execute(
                "INSERT INTO inbox_opt_outs(message_id,email_key,source,occurred_at_ms)
                VALUES(?1,?2,?3,?4) ON CONFLICT DO NOTHING",
                params![
                    id,
                    job.email,
                    if actor == "sync" { "reply" } else { "operator" },
                    now
                ],
            )?;
            crate::suppression::from_inbox(db, &job.email, "Verified opt-out", now)?;
            "inbox_verified_opt_out"
        }
        "permanent_bounce" | "temporary_failure" => {
            let notice = payload.notice.as_ref().ok_or(DataError::InvalidField)?;
            db.execute("INSERT INTO inbox_delivery_notices(message_id,job_id,disposition,status,occurred_at_ms)
                VALUES(?1,?2,?3,?4,?5) ON CONFLICT DO NOTHING",
                params![id, job.id, if notice.permanent { "permanent" } else { "temporary" }, notice.code, now])?;
            if notice.permanent {
                db.execute(
                    "UPDATE delivery_jobs SET state='bounced',reason='confirmed_permanent_bounce'
                    WHERE id=?1 AND state='accepted'",
                    [job.id],
                )?;
                if notice.address_failure {
                    crate::suppression::from_inbox(
                        db,
                        &job.email,
                        "Confirmed address bounce",
                        now,
                    )?;
                }
                "inbox_permanent_bounce"
            } else {
                "inbox_temporary_failure"
            }
        }
        _ => return Ok(()),
    };
    db.execute("INSERT INTO operational_events(occurred_at_ms,severity,category,code,campaign_id,job_id,account_id)
        VALUES(?1,'info','job',?2,?3,?4,?5)", params![now, code, job.campaign, job.id, job.account])?;
    Ok(())
}

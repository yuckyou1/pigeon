use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use super::mime::Payload;
use crate::{
    campaigns,
    contacts::{DataError, DataResult, clean, email_key},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InboxQuery {
    pub account_id: i64,
    pub before: Option<i64>,
    pub search: String,
    pub campaign_id: Option<i64>,
    pub classification: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: i64,
    pub subject: String,
    pub sender: Option<String>,
    pub received_ms: i64,
    pub origin: String,
    pub classification: String,
    pub confidence: String,
    pub reason: String,
    pub campaign_id: Option<i64>,
    pub campaign_name: Option<String>,
    pub conversation_id: Option<i64>,
    pub reviewed: bool,
}

const FIELDS: &str =
    "m.id,m.subject,m.sender_key,m.received_ms,m.origin,m.classification,m.confidence,m.reason,
    c.id,c.name,a.conversation_id,m.reviewed";
const JOINS: &str = "FROM inbox_messages m LEFT JOIN inbox_conversation_messages a ON a.message_id=m.id
    LEFT JOIN delivery_jobs j ON j.id=m.outgoing_job_id LEFT JOIN delivery_executions e ON e.id=j.execution_id
    LEFT JOIN campaigns c ON c.id=e.campaign_id";

fn summary(row: &Row<'_>) -> rusqlite::Result<Summary> {
    Ok(Summary {
        id: row.get(0)?,
        subject: row.get(1)?,
        sender: row.get(2)?,
        received_ms: row.get(3)?,
        origin: row.get(4)?,
        classification: row.get(5)?,
        confidence: row.get(6)?,
        reason: row.get(7)?,
        campaign_id: row.get(8)?,
        campaign_name: row.get(9)?,
        conversation_id: row.get(10)?,
        reviewed: row.get(11)?,
    })
}

pub fn messages(db: &Connection, input: InboxQuery) -> DataResult<Vec<Summary>> {
    let term = clean(&input.search, 128)?.to_lowercase();
    if input.classification.as_deref().is_some_and(|class| {
        !matches!(
            class,
            "human_reply"
                | "automatic_reply"
                | "out_of_office"
                | "permanent_bounce"
                | "temporary_failure"
                | "delivery_notice"
                | "opt_out"
                | "ambiguous"
                | "unrelated"
                | "provider_sent"
                | "review"
        )
    }) {
        return Err(DataError::InvalidField);
    }
    let mut query = db.prepare_cached(&format!(
        "WITH matches AS (SELECT {FIELDS} {JOINS}
        WHERE m.account_id=?1 AND (?3='' OR instr(lower(m.subject),?3)>0 OR instr(coalesce(m.sender_key,''),?3)>0)
          AND (?4 IS NULL OR c.id=?4)
          AND (?5 IS NULL OR (?5='review' AND m.confidence IN ('probable','ambiguous') AND m.reviewed=0) OR m.classification=?5))
        SELECT * FROM matches WHERE id<?2 AND (conversation_id IS NULL OR id=(
            SELECT max(r.id) FROM matches r WHERE r.conversation_id=matches.conversation_id))
        ORDER BY id DESC LIMIT 51",
    ))?;
    Ok(query
        .query_map(
            params![
                input.account_id,
                input.before.unwrap_or(i64::MAX),
                term,
                input.campaign_id,
                input.classification
            ],
            summary,
        )?
        .collect::<Result<Vec<_>, _>>()?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outgoing {
    pub job_id: i64,
    pub message_id: String,
    pub to: String,
    pub sender: Option<String>,
    pub state: String,
    pub accepted_ms: Option<i64>,
    pub created_ms: i64,
    pub subject: String,
    pub plain: String,
    pub html: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub summary: Summary,
    pub payload: Payload,
    pub incoming: Vec<Summary>,
    pub outgoing: Vec<Outgoing>,
    pub candidates: Vec<Candidate>,
    pub contact_id: Option<i64>,
    pub contact_name: Option<String>,
    pub contact_email: Option<String>,
    pub suppressed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub job_id: i64,
    pub email: String,
    pub campaign: String,
    pub accepted_ms: Option<i64>,
}

pub fn candidates(
    db: &Connection,
    account: i64,
    search: &str,
    before: Option<i64>,
) -> DataResult<Vec<Candidate>> {
    let term = clean(search, 128)?.to_lowercase();
    Ok(db
        .prepare_cached(
            "SELECT j.id,j.email_key,c.name,j.accepted_at_ms FROM delivery_jobs j
         JOIN delivery_executions e ON e.id=j.execution_id JOIN campaigns c ON c.id=e.campaign_id
         WHERE j.account_id=?1 AND j.id<?2 AND j.accepted_at_ms IS NOT NULL
            AND (?3='' OR instr(j.email_key,?3)>0 OR instr(lower(c.name),?3)>0)
         ORDER BY j.id DESC LIMIT 24",
        )?
        .query_map(params![account, before.unwrap_or(i64::MAX), term], |r| {
            Ok(Candidate {
                job_id: r.get(0)?,
                email: r.get(1)?,
                campaign: r.get(2)?,
                accepted_ms: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?)
}

pub fn detail(db: &Connection, root: &Path, account: i64, message: i64) -> DataResult<Detail> {
    let current = db
        .prepare_cached(&format!(
            "SELECT {FIELDS} {JOINS} WHERE m.account_id=?1 AND m.id=?2"
        ))?
        .query_row(params![account, message], summary)
        .optional()?
        .ok_or(DataError::NotFound)?;
    let (stored, linked): (String, Option<i64>) = db.query_row(
        "SELECT payload,outgoing_job_id FROM inbox_messages WHERE account_id=?1 AND id=?2",
        params![account, message],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let payload: Payload = serde_json::from_str(&stored).map_err(|_| DataError::InvalidField)?;
    let mut incoming = Vec::new();
    let mut outgoing = Vec::new();
    if let Some(conversation) = current.conversation_id {
        incoming = db.prepare_cached(&format!(
            "SELECT {FIELDS} {JOINS} WHERE a.conversation_id=?1 AND m.account_id=?2 ORDER BY m.id DESC LIMIT 24",
        ))?.query_map(params![conversation, account], summary)?.collect::<Result<Vec<_>, _>>()?;
        let entries = db.prepare_cached(
            "SELECT j.id,j.message_id,j.email_key,j.state,j.accepted_at_ms,e.created_at_ms,e.campaign_id,j.revision_id,j.position
             FROM inbox_conversation_jobs a JOIN delivery_jobs j ON j.id=a.job_id
             JOIN delivery_executions e ON e.id=j.execution_id WHERE a.conversation_id=?1 AND j.account_id=?2
             ORDER BY j.id LIMIT 12",
        )?.query_map(params![conversation, account], |row| Ok((
            row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?, row.get::<_, String>(3)?,
            row.get::<_, Option<i64>>(4)?, row.get::<_, i64>(5)?, row.get::<_, i64>(6)?, row.get::<_, i64>(7)?, row.get::<_, u32>(8)?,
        )))?.collect::<Result<Vec<_>, _>>()?;
        for (
            job_id,
            message_id,
            to,
            state,
            accepted_ms,
            created_ms,
            campaign,
            revision,
            position,
        ) in entries
        {
            let preview =
                campaigns::preview(db, root, campaign, position as usize, Some(revision)).ok();
            let sender = preview
                .as_ref()
                .and_then(|item| item.sender.as_ref().map(|sender| sender.email.clone()));
            let followup = if crate::sequences::is_followup(db, job_id)? {
                let prepared = campaigns::prepared(db, campaign, revision)?;
                crate::sequences::content(db, job_id, &prepared, position as usize)?
            } else {
                None
            };
            let (subject, plain, html) = followup
                .map(|item| item.rendered)
                .or_else(|| preview.map(|item| item.rendered))
                .map(|item| (item.subject, item.plain, item.html))
                .unwrap_or_default();
            outgoing.push(Outgoing {
                job_id,
                message_id,
                to,
                sender,
                state,
                accepted_ms,
                created_ms,
                subject,
                plain,
                html,
            });
        }
    }
    let job_email: Option<String> = linked
        .map(|id| {
            db.query_row(
                "SELECT email_key FROM delivery_jobs WHERE id=?1 AND account_id=?2",
                params![id, account],
                |row| row.get(0),
            )
        })
        .transpose()?;
    let contact_email = job_email.or_else(|| current.sender.clone());
    let (contact_id, contact_name, suppressed) = if let Some(email) = &contact_email {
        let contact: Option<(i64, String)> = db
            .query_row(
                "SELECT id,trim(first_name||' '||last_name) FROM contacts WHERE email_key=?1",
                [email],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let suppressed = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM suppressions WHERE email_key=?1)",
            [email],
            |r| r.get(0),
        )?;
        (
            contact.as_ref().map(|item| item.0),
            contact.map(|item| item.1),
            suppressed,
        )
    } else {
        (None, None, false)
    };
    let candidates = db
        .prepare_cached(
            "SELECT DISTINCT j.id,j.email_key,c.name,j.accepted_at_ms
         FROM inbox_correlations a JOIN delivery_jobs j ON j.id=a.job_id
         JOIN delivery_executions e ON e.id=j.execution_id JOIN campaigns c ON c.id=e.campaign_id
         WHERE a.message_id=?1 AND j.account_id=?2 ORDER BY j.id DESC LIMIT 24",
        )?
        .query_map(params![message, account], |r| {
            Ok(Candidate {
                job_id: r.get(0)?,
                email: r.get(1)?,
                campaign: r.get(2)?,
                accepted_ms: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Detail {
        summary: current,
        payload,
        incoming,
        outgoing,
        candidates,
        contact_id,
        contact_name,
        contact_email,
        suppressed,
    })
}

pub fn opt_out(db: &mut Connection, email: &str, confirmed: bool, now: i64) -> DataResult<()> {
    if !confirmed {
        return Err(DataError::InvalidInput);
    }
    let key = email_key(email)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "INSERT INTO inbox_opt_outs(email_key,source,occurred_at_ms) VALUES(?1,'operator',?2)",
        params![key, now],
    )?;
    crate::suppression::from_inbox(&tx, &key, "Operator recorded opt-out", now)?;
    tx.commit()?;
    Ok(())
}

use crate::contacts::{self, DataError, DataResult, NOW};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub mod agenda;
pub mod analytics;
pub mod backup;
pub mod reports;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Preferences {
    pub timezone: String,
    pub currency: String,
    pub date_format: String,
    pub reminders: bool,
    pub auto_reply_leads: bool,
    pub compact_cards: bool,
    pub lead_view: String,
    pub sending_daily: u16,
    pub sending_hourly: u16,
    pub sending_interval: u32,
    pub inbox_days: u16,
    pub inbox_poll: u16,
    pub sequence_days: u16,
    pub sequence_unit: String,
}

pub fn preferences(db: &Connection) -> DataResult<Preferences> {
    Ok(db.query_row(
        "SELECT timezone,currency,date_format,reminders,auto_reply_leads,compact_cards,lead_view,
         sending_daily,sending_hourly,sending_interval,inbox_days,inbox_poll,sequence_days,sequence_unit
         FROM operations_preferences WHERE id=1", [], |r| Ok(Preferences {
            timezone: r.get(0)?, currency: r.get(1)?, date_format: r.get(2)?,
            reminders: r.get(3)?, auto_reply_leads: r.get(4)?, compact_cards: r.get(5)?, lead_view: r.get(6)?,
            sending_daily:r.get(7)?,sending_hourly:r.get(8)?,sending_interval:r.get(9)?,inbox_days:r.get(10)?,
            inbox_poll:r.get(11)?,sequence_days:r.get(12)?,sequence_unit:r.get(13)?,
        }))?)
}

pub fn save_preferences(db: &Connection, input: Preferences) -> DataResult<Preferences> {
    agenda::timezone(&input.timezone)?;
    currency(&input.currency)?;
    if !matches!(input.date_format.as_str(), "locale" | "iso")
        || !matches!(input.lead_view.as_str(), "board" | "table")
        || !(1..=1000).contains(&input.sending_daily)
        || !(1..=input.sending_daily).contains(&input.sending_hourly)
        || !(15..=86400).contains(&input.sending_interval)
        || !(7..=365).contains(&input.inbox_days)
        || (input.inbox_poll != 0 && !(2..=120).contains(&input.inbox_poll))
        || !(1..=30).contains(&input.sequence_days)
        || !matches!(input.sequence_unit.as_str(), "calendar" | "business")
    {
        return Err(DataError::InvalidInput);
    }
    db.execute(
        "UPDATE operations_preferences SET timezone=?1,currency=?2,date_format=?3,
        reminders=?4,auto_reply_leads=?5,compact_cards=?6,lead_view=?7,
        sending_daily=?8,sending_hourly=?9,sending_interval=?10,inbox_days=?11,inbox_poll=?12,
        sequence_days=?13,sequence_unit=?14 WHERE id=1",
        params![
            input.timezone,
            input.currency,
            input.date_format,
            input.reminders,
            input.auto_reply_leads,
            input.compact_cards,
            input.lead_view,
            input.sending_daily,
            input.sending_hourly,
            input.sending_interval,
            input.inbox_days,
            input.inbox_poll,
            input.sequence_days,
            input.sequence_unit
        ],
    )?;
    Ok(input)
}

fn required(value: &str, max: usize) -> DataResult<String> {
    let value = contacts::clean(value, max)?;
    if value.is_empty() {
        return Err(DataError::InvalidField);
    }
    Ok(value)
}

fn now(db: &Connection) -> DataResult<i64> {
    Ok(db.query_row(&format!("SELECT {NOW}"), [], |r| r.get(0))?)
}

fn currency(value: &str) -> DataResult<()> {
    if matches!(value, "NPR" | "USD" | "GBP" | "EUR" | "AUD") {
        Ok(())
    } else {
        Err(DataError::InvalidField)
    }
}

fn minor(value: &str) -> DataResult<i64> {
    let (major, fraction) = value.split_once('.').unwrap_or((value, ""));
    if major.is_empty()
        || major.len() > 10
        || fraction.len() > 2
        || !major
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err(DataError::InvalidField);
    }
    let major: i64 = major.parse().map_err(|_| DataError::InvalidField)?;
    let fraction: i64 = fraction.parse().unwrap_or(0);
    let units = 100 * major
        + fraction
            * if value.rsplit_once('.').is_some_and(|(_, f)| f.len() == 1) {
                10
            } else {
                1
            };
    if units > 100_000_000_000 {
        return Err(DataError::InvalidField);
    }
    Ok(units)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stage {
    id: i64,
    code: Option<String>,
    name: String,
    position: i64,
}

pub fn stages(db: &Connection) -> DataResult<Vec<Stage>> {
    let mut s = db.prepare("SELECT id,code,name,position FROM lead_stages ORDER BY position,id")?;
    Ok(s.query_map([], |r| {
        Ok(Stage {
            id: r.get(0)?,
            code: r.get(1)?,
            name: r.get(2)?,
            position: r.get(3)?,
        })
    })?
    .collect::<rusqlite::Result<_>>()?)
}

pub fn save_stage(
    db: &Connection,
    id: Option<i64>,
    name: &str,
    position: i64,
) -> DataResult<Vec<Stage>> {
    let name = required(name, 80)?;
    if !(1..=1000).contains(&position) {
        return Err(DataError::InvalidInput);
    }
    if let Some(id) = id {
        if db.execute("UPDATE lead_stages SET name=?2,position=?3 WHERE id=?1 AND code IS NOT 'do_not_contact'", params![id,name,position])? != 1 {
            return Err(DataError::InvalidInput);
        }
    } else {
        if db.query_row("SELECT count(*) FROM lead_stages", [], |r| {
            r.get::<_, i64>(0)
        })? >= 24
        {
            return Err(DataError::FileLimit);
        }
        db.execute(
            "INSERT INTO lead_stages(name,position) VALUES(?1,?2)",
            params![name, position],
        )?;
    }
    stages(db)
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct LeadQuery {
    search: String,
    stage_id: Option<i64>,
    campaign_id: Option<i64>,
    suppressed: Option<bool>,
    review_required: Option<bool>,
    sort: LeadSort,
    offset: u32,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum LeadSort {
    #[default]
    Updated,
    Organization,
    Contact,
    Email,
    Stage,
    Campaign,
    Interaction,
    NextAction,
    Value,
    Currency,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeadRow {
    id: i64,
    revision: i64,
    title: String,
    email: String,
    contact_id: Option<i64>,
    contact: String,
    organization: String,
    stage_id: i64,
    stage: String,
    campaign_id: Option<i64>,
    campaign: Option<String>,
    updated_ms: i64,
    last_interaction_ms: Option<i64>,
    next_action_ms: Option<i64>,
    next_action: Option<String>,
    minor: Option<i64>,
    currency: Option<String>,
    suppressed: bool,
    review_required: bool,
}

const FROM: &str = "FROM leads l
    LEFT JOIN contacts c ON c.id=l.contact_id AND c.email_key=l.email_key
    JOIN lead_stages s ON s.id=l.stage_id LEFT JOIN campaigns p ON p.id=l.campaign_id
    LEFT JOIN opportunity_values v ON v.lead_id=l.id AND v.kind='estimated'
    LEFT JOIN suppressions x ON x.email_key=l.email_key";
const FILTER_FROM: &str = "FROM leads l
    LEFT JOIN contacts c ON c.id=l.contact_id AND c.email_key=l.email_key
    LEFT JOIN suppressions x ON x.email_key=l.email_key";
const FILTER: &str = "WHERE (?1='' OR instr(l.email_key,?1)>0 OR instr(lower(l.title),?1)>0
    OR instr(lower(coalesce(c.organization,l.manual_organization)),?1)>0
    OR instr(lower(coalesce(trim(c.first_name||' '||c.last_name),l.manual_name)),?1)>0)
    AND (?2 IS NULL OR l.stage_id=?2)
    AND (?3 IS NULL OR EXISTS(SELECT 1 FROM lead_attributions a WHERE a.lead_id=l.id AND a.campaign_id=?3))
    AND (?4 IS NULL OR (x.email_key IS NOT NULL)=?4)
    AND (?5 IS NULL OR l.review_required=?5)";
const FIELDS: &str = "l.id,l.revision,l.title,l.email_key,c.id,
    coalesce(trim(c.first_name||' '||c.last_name),l.manual_name) AS person,
    coalesce(c.organization,l.manual_organization) AS organization,s.id,s.name,p.id,p.name,l.updated_ms,
    max(coalesce((SELECT max(j.accepted_at_ms) FROM delivery_jobs j
        WHERE j.email_key=l.email_key AND j.accepted_at_ms IS NOT NULL),0),
        coalesce((SELECT max(m.received_ms) FROM lead_conversations lc
            JOIN inbox_conversation_messages cm ON cm.conversation_id=lc.conversation_id
            JOIN inbox_messages m ON m.id=cm.message_id WHERE lc.lead_id=l.id
            AND m.classification='human_reply' AND m.confidence='confirmed'),0)) AS interaction,
    (SELECT t.due_ms FROM crm_tasks t WHERE t.lead_id=l.id AND t.status='open' ORDER BY t.due_ms,t.id LIMIT 1) AS next_due,
    (SELECT t.title FROM crm_tasks t WHERE t.lead_id=l.id AND t.status='open' ORDER BY t.due_ms,t.id LIMIT 1),
    v.minor,v.currency,x.email_key IS NOT NULL,l.review_required";

fn lead_row(r: &Row<'_>) -> rusqlite::Result<LeadRow> {
    Ok(LeadRow {
        id: r.get(0)?,
        revision: r.get(1)?,
        title: r.get(2)?,
        email: r.get(3)?,
        contact_id: r.get(4)?,
        contact: r.get(5)?,
        organization: r.get(6)?,
        stage_id: r.get(7)?,
        stage: r.get(8)?,
        campaign_id: r.get(9)?,
        campaign: r.get(10)?,
        updated_ms: r.get(11)?,
        last_interaction_ms: Some(r.get::<_, i64>(12)?).filter(|v| *v > 0),
        next_action_ms: r.get(13)?,
        next_action: r.get(14)?,
        minor: r.get(15)?,
        currency: r.get(16)?,
        suppressed: r.get(17)?,
        review_required: r.get(18)?,
    })
}

#[derive(Serialize)]
pub struct LeadPage {
    pub rows: Vec<LeadRow>,
    pub total: i64,
}

fn filtered(db: &Connection, filter: &LeadQuery, limit: i64) -> DataResult<LeadPage> {
    if filter.offset > 1_000_000 {
        return Err(DataError::InvalidInput);
    }
    let text = contacts::clean(&filter.search, 200)?.to_lowercase();
    let parameters = params![
        text,
        filter.stage_id,
        filter.campaign_id,
        filter.suppressed,
        filter.review_required
    ];
    let simple = text.is_empty()
        && filter.campaign_id.is_none()
        && filter.suppressed.is_none()
        && filter.review_required.is_none();
    let stage = if filter.stage_id.is_some() {
        "AND l.stage_id=?2"
    } else {
        ""
    };
    let total = if simple {
        if let Some(id) = filter.stage_id {
            db.prepare_cached("SELECT count(*) FROM leads WHERE stage_id=?1")?
                .query_row([id], |r| r.get(0))?
        } else {
            db.prepare_cached("SELECT count(*) FROM leads")?
                .query_row([], |r| r.get(0))?
        }
    } else {
        db.prepare_cached(&format!("SELECT count(*) {FILTER_FROM} {FILTER} {stage}"))?
            .query_row(parameters, |r| r.get(0))?
    };
    let order = match filter.sort {
        LeadSort::Updated => "l.updated_ms DESC",
        LeadSort::Organization => "organization COLLATE NOCASE",
        LeadSort::Contact => "person COLLATE NOCASE",
        LeadSort::Email => "l.email_key",
        LeadSort::Stage => "s.position",
        LeadSort::Campaign => "p.name COLLATE NOCASE",
        LeadSort::Interaction => "interaction DESC",
        LeadSort::NextAction => "next_due NULLS LAST",
        LeadSort::Value => "v.currency,v.minor DESC",
        LeadSort::Currency => "v.currency",
    };
    // Resolve the bounded window before looking up conversations, accepted messages, and tasks.
    let sql = if matches!(filter.sort, LeadSort::Updated) {
        format!("WITH selected AS MATERIALIZED (
            SELECT l.id {FILTER_FROM} {FILTER} {stage} ORDER BY l.updated_ms DESC,l.id DESC LIMIT ?6 OFFSET ?7
        ) SELECT {FIELDS} {FROM} JOIN selected z ON z.id=l.id ORDER BY l.updated_ms DESC,l.id DESC")
    } else {
        format!(
            "SELECT {FIELDS} {FROM} {FILTER} {stage} ORDER BY {order},l.id DESC LIMIT ?6 OFFSET ?7"
        )
    };
    let mut statement = db.prepare_cached(&sql)?;
    let rows = statement
        .query_map(
            params![
                text,
                filter.stage_id,
                filter.campaign_id,
                filter.suppressed,
                filter.review_required,
                limit,
                filter.offset
            ],
            lead_row,
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(LeadPage { rows, total })
}

pub fn leads(db: &Connection, filter: LeadQuery) -> DataResult<LeadPage> {
    filtered(db, &filter, 40)
}

#[derive(Serialize)]
pub struct MoneyTotal {
    pub kind: String,
    pub currency: String,
    pub minor: i64,
}

#[derive(Serialize)]
pub struct Column {
    stage: Stage,
    rows: Vec<LeadRow>,
    total: i64,
    values: Vec<MoneyTotal>,
}

pub fn board(db: &Connection, filter: LeadQuery) -> DataResult<Vec<Column>> {
    let text = contacts::clean(&filter.search, 200)?.to_lowercase();
    let mut sums = db.prepare_cached(&format!(
        "SELECT v.kind,v.currency,sum(v.minor) {FROM} {FILTER}
        AND l.stage_id=?2 AND v.currency IS NOT NULL GROUP BY v.kind,v.currency ORDER BY v.currency"
    ))?;
    let mut columns = Vec::new();
    for stage in stages(db)? {
        if filter.stage_id.is_some_and(|id| id != stage.id) {
            continue;
        }
        let scoped = LeadQuery {
            stage_id: Some(stage.id),
            sort: LeadSort::Updated,
            ..filter.clone()
        };
        let page = filtered(db, &scoped, 15)?;
        let values = sums
            .query_map(
                params![
                    text,
                    stage.id,
                    filter.campaign_id,
                    filter.suppressed,
                    filter.review_required
                ],
                |r| {
                    Ok(MoneyTotal {
                        kind: r.get(0)?,
                        currency: r.get(1)?,
                        minor: r.get(2)?,
                    })
                },
            )?
            .collect::<rusqlite::Result<_>>()?;
        columns.push(Column {
            stage,
            rows: page.rows,
            total: page.total,
            values,
        });
    }
    Ok(columns)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LeadInput {
    pub id: Option<i64>,
    pub revision: Option<i64>,
    pub contact_id: Option<i64>,
    pub campaign_id: Option<i64>,
    pub conversation_id: Option<i64>,
    pub email: String,
    pub name: String,
    pub organization: String,
    pub title: String,
}

fn conversation_origin(db: &Connection, conversation: i64) -> DataResult<(String, i64)> {
    Ok(db.query_row("SELECT j.email_key,e.campaign_id FROM inbox_conversations c
        JOIN delivery_jobs j ON j.id=c.root_job_id AND j.account_id=c.account_id
        JOIN delivery_executions e ON e.id=j.execution_id AND e.account_id=c.account_id WHERE c.id=?1",
        [conversation], |r| Ok((r.get(0)?,r.get(1)?)))?)
}

fn campaign_recipient(db: &Connection, campaign: i64, email: &str) -> DataResult<()> {
    let matches = db.query_row("SELECT EXISTS(SELECT 1 FROM campaign_revisions r
        JOIN campaign_recipients p ON p.revision_id=r.id WHERE r.campaign_id=?1 AND p.email_key=?2)",
        params![campaign,email], |r| r.get::<_,bool>(0))?;
    if !matches {
        return Err(DataError::InvalidInput);
    }
    Ok(())
}

fn record(db: &Connection, lead: i64, kind: &str, at: i64) -> DataResult<()> {
    db.execute(
        "INSERT INTO lead_activity(lead_id,kind,occurred_ms) VALUES(?1,?2,?3)",
        params![lead, kind, at],
    )?;
    Ok(())
}

fn history(
    db: &Connection,
    lead: i64,
    from: Option<i64>,
    to: i64,
    source: &str,
    at: i64,
) -> DataResult<()> {
    db.execute(
        "INSERT INTO lead_stage_history(lead_id,from_stage_id,to_stage_id,changed_ms,source)
        VALUES(?1,?2,?3,?4,?5)",
        params![lead, from, to, at, source],
    )?;
    record(
        db,
        lead,
        if from.is_some() {
            "stage_changed"
        } else {
            "lead_created"
        },
        at,
    )
}

fn attribute(
    db: &Connection,
    lead: i64,
    campaign: i64,
    conversation: Option<i64>,
    source: &str,
    at: i64,
) -> DataResult<()> {
    db.execute(
        "INSERT INTO lead_attributions VALUES(?1,?2,?3,?4) ON CONFLICT DO NOTHING",
        params![lead, campaign, source, at],
    )?;
    if let Some(id) = conversation {
        db.execute(
            "INSERT INTO lead_conversations VALUES(?1,?2) ON CONFLICT DO NOTHING",
            params![lead, id],
        )?;
    }
    Ok(())
}

pub fn save_lead(db: &mut Connection, input: LeadInput) -> DataResult<LeadDetail> {
    let title = required(&input.title, 160)?;
    let key = title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let at = now(&tx)?;
    let id = if let Some(id) = input.id {
        if input.contact_id.is_some()
            || input.campaign_id.is_some()
            || input.conversation_id.is_some()
            || !input.email.is_empty()
        {
            return Err(DataError::InvalidInput);
        }
        let name = contacts::clean(&input.name, 160)?;
        let organization = contacts::clean(&input.organization, 160)?;
        if tx.execute("UPDATE leads SET title=?2,opportunity_key=?3,
            manual_name=CASE WHEN EXISTS(SELECT 1 FROM contacts c WHERE c.id=leads.contact_id AND c.email_key=leads.email_key) THEN '' ELSE ?4 END,
            manual_organization=CASE WHEN EXISTS(SELECT 1 FROM contacts c WHERE c.id=leads.contact_id AND c.email_key=leads.email_key) THEN '' ELSE ?5 END,
            updated_ms=?6,review_required=0,revision=revision+1 WHERE id=?1 AND revision=?7",
            params![id,title,key,name,organization,at,input.revision])? != 1 { return Err(DataError::Conflict); }
        record(&tx, id, "lead_updated", at)?;
        id
    } else {
        let contact_email = input
            .contact_id
            .map(|id| {
                tx.query_row("SELECT email_key FROM contacts WHERE id=?1", [id], |r| {
                    r.get::<_, String>(0)
                })
            })
            .transpose()?;
        let origin = input
            .conversation_id
            .map(|id| conversation_origin(&tx, id))
            .transpose()?;
        let email = if let Some((email, campaign)) = &origin {
            if contact_email.as_ref().is_some_and(|value| value != email)
                || input.campaign_id.is_some_and(|value| value != *campaign)
                || (!input.email.is_empty() && contacts::email_key(&input.email)? != *email)
            {
                return Err(DataError::InvalidInput);
            }
            email.clone()
        } else if let Some(email) = contact_email {
            if !input.email.is_empty() && contacts::email_key(&input.email)? != email {
                return Err(DataError::InvalidInput);
            }
            email
        } else {
            contacts::email_key(&input.email)?
        };
        let campaign = origin.as_ref().map(|v| v.1).or(input.campaign_id);
        if origin.is_none()
            && let Some(campaign) = campaign
        {
            campaign_recipient(&tx, campaign, &email)?;
        }
        let contact = tx
            .query_row(
                "SELECT id FROM contacts WHERE email_key=?1",
                [&email],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        let name = if contact.is_none() {
            contacts::clean(&input.name, 160)?
        } else {
            String::new()
        };
        let organization = if contact.is_none() {
            contacts::clean(&input.organization, 160)?
        } else {
            String::new()
        };
        let stage: i64 = tx.query_row("SELECT id FROM lead_stages WHERE code='new'", [], |r| {
            r.get(0)
        })?;
        tx.execute("INSERT INTO leads(contact_id,email_key,manual_name,manual_organization,title,opportunity_key,
            campaign_id,stage_id,created_ms,updated_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?9)",
            params![contact,email,name,organization,title,key,campaign,stage,at])?;
        let id = tx.last_insert_rowid();
        history(&tx, id, None, stage, "operator", at)?;
        if let Some(campaign) = campaign {
            attribute(
                &tx,
                id,
                campaign,
                input.conversation_id,
                if origin.is_some() {
                    "conversation"
                } else {
                    "campaign"
                },
                at,
            )?;
        }
        id
    };
    tx.commit()?;
    lead_detail(db, id)
}

pub(crate) fn confirmed_reply(db: &Connection, conversation: i64, at: i64) -> DataResult<()> {
    if !db.query_row(
        "SELECT auto_reply_leads FROM operations_preferences WHERE id=1",
        [],
        |r| r.get::<_, bool>(0),
    )? {
        return Ok(());
    }
    let (email, campaign) = conversation_origin(db, conversation)?;
    let stage: i64 = db.query_row("SELECT id FROM lead_stages WHERE code='replied'", [], |r| {
        r.get(0)
    })?;
    if db.execute("INSERT INTO leads(contact_id,email_key,title,opportunity_key,campaign_id,stage_id,review_required,created_ms,updated_ms)
        SELECT (SELECT id FROM contacts WHERE email_key=?1),?1,'Reply review','reply review',?2,?3,1,?4,?4
        WHERE NOT EXISTS(SELECT 1 FROM leads WHERE email_key=?1 AND campaign_id=?2)
        ON CONFLICT DO NOTHING",params![email,campaign,stage,at])? == 1
    {
        let id = db.last_insert_rowid();
        history(db,id,None,stage,"confirmed_reply",at)?;
        attribute(db,id,campaign,Some(conversation),"confirmed_reply",at)?;
    }
    Ok(())
}

pub fn link_lead(
    db: &mut Connection,
    id: i64,
    campaign: Option<i64>,
    conversation: Option<i64>,
) -> DataResult<LeadDetail> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let email: String = tx.query_row("SELECT email_key FROM leads WHERE id=?1", [id], |r| {
        r.get(0)
    })?;
    let (campaign, source) = if let Some(conversation) = conversation {
        let (address, origin) = conversation_origin(&tx, conversation)?;
        if address != email || campaign.is_some_and(|id| id != origin) {
            return Err(DataError::InvalidInput);
        }
        (origin, "conversation")
    } else {
        let campaign = campaign.ok_or(DataError::InvalidInput)?;
        campaign_recipient(&tx, campaign, &email)?;
        (campaign, "campaign")
    };
    let at = now(&tx)?;
    attribute(&tx, id, campaign, conversation, source, at)?;
    record(&tx, id, "attribution_linked", at)?;
    tx.commit()?;
    lead_detail(db, id)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeadRevision {
    pub id: i64,
    pub revision: i64,
}

pub fn move_leads(db: &mut Connection, leads: Vec<LeadRevision>, stage: i64) -> DataResult<()> {
    if leads.is_empty()
        || leads.len() > 40
        || leads.iter().map(|l| l.id).collect::<BTreeSet<_>>().len() != leads.len()
    {
        return Err(DataError::InvalidInput);
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let code: Option<String> =
        tx.query_row("SELECT code FROM lead_stages WHERE id=?1", [stage], |r| {
            r.get(0)
        })?;
    let at = now(&tx)?;
    for lead in leads {
        let (old, email): (i64, String) = tx
            .query_row(
                "SELECT stage_id,email_key FROM leads WHERE id=?1 AND revision=?2",
                params![lead.id, lead.revision],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(DataError::Conflict)?;
        if old == stage {
            continue;
        }
        if code.as_deref() == Some("do_not_contact") {
            crate::suppression::from_inbox(&tx, &email, "CRM do not contact", at)?;
        }
        tx.execute("UPDATE leads SET stage_id=?2,updated_ms=?3,revision=revision+1,review_required=0 WHERE id=?1",
            params![lead.id,stage,at])?;
        history(&tx, lead.id, Some(old), stage, "operator", at)?;
    }
    tx.commit()?;
    Ok(())
}

pub fn add_note(db: &mut Connection, id: i64, body: &str) -> DataResult<LeadDetail> {
    let body = required(body, 5000)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let at = now(&tx)?;
    tx.execute(
        "INSERT INTO lead_notes(lead_id,body,created_ms) VALUES(?1,?2,?3)",
        params![id, body, at],
    )?;
    record(&tx, id, "note_added", at)?;
    tx.execute(
        "UPDATE leads SET updated_ms=?2 WHERE id=?1",
        params![id, at],
    )?;
    tx.commit()?;
    lead_detail(db, id)
}

pub fn set_value(
    db: &mut Connection,
    id: i64,
    kind: &str,
    unit: &str,
    amount: Option<&str>,
) -> DataResult<LeadDetail> {
    if !matches!(kind, "estimated" | "confirmed" | "received") {
        return Err(DataError::InvalidInput);
    }
    currency(unit)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(amount) = amount {
        let minor = minor(amount)?;
        tx.execute(
            "INSERT INTO opportunity_values VALUES(?1,?2,?3,?4) ON CONFLICT(lead_id,kind)
            DO UPDATE SET currency=excluded.currency,minor=excluded.minor",
            params![id, kind, unit, minor],
        )?;
    } else {
        tx.execute(
            "DELETE FROM opportunity_values WHERE lead_id=?1 AND kind=?2",
            params![id, kind],
        )?;
    }
    let at = now(&tx)?;
    record(&tx, id, "value_updated", at)?;
    tx.execute(
        "UPDATE leads SET updated_ms=?2 WHERE id=?1",
        params![id, at],
    )?;
    tx.commit()?;
    lead_detail(db, id)
}

pub(crate) fn json_rows(
    db: &Connection,
    sql: &str,
    parameters: impl rusqlite::Params,
) -> DataResult<Vec<serde_json::Value>> {
    let mut statement = db.prepare_cached(sql)?;
    let mut rows = statement.query(parameters)?;
    let mut results = Vec::new();
    while let Some(row) = rows.next()? {
        let value: String = row.get(0)?;
        results.push(serde_json::from_str(&value).map_err(|_| DataError::Unavailable)?);
    }
    Ok(results)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeadDetail {
    pub lead: LeadRow,
    pub notes: Vec<serde_json::Value>,
    pub history: Vec<serde_json::Value>,
    pub activity: Vec<serde_json::Value>,
    pub campaigns: Vec<serde_json::Value>,
    pub conversations: Vec<serde_json::Value>,
    pub enrollments: Vec<serde_json::Value>,
    pub values: Vec<serde_json::Value>,
    pub tasks: Vec<agenda::Task>,
    pub meetings: Vec<agenda::Meeting>,
}

pub fn lead_detail(db: &Connection, id: i64) -> DataResult<LeadDetail> {
    let lead = db
        .prepare_cached(&format!("SELECT {FIELDS} {FROM} WHERE l.id=?1"))?
        .query_row([id], lead_row)?;
    let notes = json_rows(
        db,
        "SELECT json_object('id',id,'body',body,'at',created_ms) FROM lead_notes
        WHERE lead_id=?1 ORDER BY id DESC LIMIT 50",
        [id],
    )?;
    let history = json_rows(db,"SELECT json_object('from',f.name,'to',s.name,'at',h.changed_ms,'source',h.source)
        FROM lead_stage_history h JOIN lead_stages s ON s.id=h.to_stage_id LEFT JOIN lead_stages f ON f.id=h.from_stage_id
        WHERE h.lead_id=?1 ORDER BY h.id DESC LIMIT 50",[id])?;
    let activity = json_rows(
        db,
        "SELECT json_object('kind',kind,'at',at) FROM (
        SELECT kind,occurred_ms AS at FROM lead_activity WHERE lead_id=?1
        UNION ALL SELECT o.code,o.occurred_at_ms FROM lead_conversations l
            JOIN inbox_conversation_jobs j ON j.conversation_id=l.conversation_id
            JOIN operational_events o ON o.job_id=j.job_id WHERE l.lead_id=?1
        ) ORDER BY at DESC LIMIT 50",
        [id],
    )?;
    let campaigns = json_rows(db,"SELECT json_object('id',c.id,'name',c.name,'source',a.source)
        FROM lead_attributions a JOIN campaigns c ON c.id=a.campaign_id WHERE a.lead_id=?1 ORDER BY a.linked_ms DESC LIMIT 50",[id])?;
    let conversations = json_rows(db,"SELECT json_object('id',c.id,'accountId',c.account_id,'messageId',
        (SELECT cm.message_id FROM inbox_conversation_messages cm WHERE cm.conversation_id=c.id ORDER BY cm.message_id DESC LIMIT 1))
        FROM lead_conversations l JOIN inbox_conversations c ON c.id=l.conversation_id
        WHERE l.lead_id=?1 ORDER BY c.id DESC LIMIT 50",[id])?;
    let enrollments = json_rows(db,"SELECT json_object('id',e.id,'state',e.state,'dueMs',e.due_ms,'reason',e.reason)
        FROM lead_attributions a JOIN delivery_executions x ON x.campaign_id=a.campaign_id
        JOIN sequence_enrollments e ON e.execution_id=x.id JOIN leads l ON l.id=a.lead_id AND l.email_key=e.email_key
        WHERE l.id=?1 ORDER BY e.id DESC LIMIT 20",[id])?;
    let values = json_rows(
        db,
        "SELECT json_object('kind',kind,'currency',currency,'minor',minor)
        FROM opportunity_values WHERE lead_id=?1 ORDER BY kind",
        [id],
    )?;
    Ok(LeadDetail {
        lead,
        notes,
        history,
        activity,
        campaigns,
        conversations,
        enrollments,
        values,
        tasks: agenda::lead_tasks(db, id)?,
        meetings: agenda::lead_meetings(db, id)?,
    })
}

pub fn saved_views(db: &Connection) -> DataResult<Vec<serde_json::Value>> {
    json_rows(
        db,
        "SELECT json_object('id',id,'name',name,'query',json(configuration)) FROM crm_saved_views ORDER BY name",
        [],
    )
}

pub fn save_view(db: &Connection, name: &str, mut configuration: LeadQuery) -> DataResult<()> {
    let name = required(name, 80)?;
    contacts::clean(&configuration.search, 200)?;
    configuration.offset = 0;
    if db.query_row("SELECT count(*) FROM crm_saved_views", [], |r| {
        r.get::<_, i64>(0)
    })? >= 50
    {
        return Err(DataError::FileLimit);
    }
    let json = serde_json::to_string(&configuration).map_err(|_| DataError::InvalidInput)?;
    db.execute(
        "INSERT INTO crm_saved_views(name,configuration) VALUES(?1,?2)
        ON CONFLICT(name) DO UPDATE SET configuration=excluded.configuration",
        params![name, json],
    )?;
    Ok(())
}

pub fn delete_view(db: &Connection, id: i64) -> DataResult<()> {
    db.execute("DELETE FROM crm_saved_views WHERE id=?1", [id])?;
    Ok(())
}

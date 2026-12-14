use super::{MoneyTotal, agenda, json_rows, preferences};
use crate::contacts::{DataError, DataResult};
use jiff::{Span, civil::Date};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Interval {
    #[default]
    Daily,
    Weekly,
    Monthly,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    pub campaign_id: Option<i64>,
    pub account_id: Option<i64>,
    pub from: Option<String>,
    pub through: Option<String>,
    pub timezone: Option<String>,
    pub(super) interval: Interval,
}

const SCOPE: &str = "WITH scope AS NOT MATERIALIZED (
    SELECT j.id,j.email_key,j.state,j.accepted_at_ms,e.sequence_parent_id,j.account_id,e.campaign_id
    FROM delivery_jobs j JOIN delivery_executions e ON e.id=j.execution_id
    WHERE (?1 IS NULL OR e.campaign_id=?1) AND (?2 IS NULL OR j.account_id=?2)
), accepted AS NOT MATERIALIZED (
    SELECT * FROM scope WHERE accepted_at_ms>=?3 AND accepted_at_ms<?4
), cohort AS MATERIALIZED (SELECT DISTINCT email_key FROM accepted),
linked_leads AS NOT MATERIALIZED (
    SELECT l.id,l.email_key,s.code,l.stage_id,l.created_ms FROM leads l JOIN lead_stages s ON s.id=l.stage_id
    WHERE (?1 IS NULL OR EXISTS(SELECT 1 FROM lead_attributions a WHERE a.lead_id=l.id AND a.campaign_id=?1))
    AND (?2 IS NULL OR EXISTS(SELECT 1 FROM scope j JOIN lead_attributions a ON a.campaign_id=j.campaign_id
        AND a.lead_id=l.id WHERE j.email_key=l.email_key))
), responses AS NOT MATERIALIZED (
    SELECT j.email_key,m.classification,m.received_ms FROM inbox_messages m
    JOIN scope j ON j.id=m.outgoing_job_id AND j.account_id=m.account_id
    WHERE m.confidence='confirmed' AND m.received_ms>=?3 AND m.received_ms<?4
    AND m.classification IN ('human_reply','automatic_reply','out_of_office','opt_out')
)";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    total_contacts: i64,
    active_contacts: i64,
    suppressed_addresses: i64,
    prepared_campaigns: i64,
    running_campaigns: i64,
    paused_campaigns: i64,
    accepted_initial: i64,
    accepted_follow_ups: i64,
    unique_contacted: i64,
    human_respondents: i64,
    automatic_replies: i64,
    permanent_bounces: i64,
    opted_out: i64,
    uncertain_submissions: i64,
    active_enrollments: i64,
    upcoming_follow_ups: i64,
    meetings_scheduled: i64,
    converted_leads: i64,
    interested_leads: i64,
    converted_recipients: i64,
    bounced_recipients: i64,
    opted_out_recipients: i64,
    original_audience: Option<i64>,
    eligible_recipients: Option<i64>,
    excluded_recipients: Option<i64>,
    reply_rate: Option<f64>,
    bounce_rate: Option<f64>,
    opt_out_rate: Option<f64>,
    conversion_rate: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Analytics {
    timezone: String,
    pub counts: Counts,
    stages: Vec<Value>,
    pub(super) values: Vec<MoneyTotal>,
    trend: Vec<Value>,
}

pub(super) fn boundaries(
    db: &Connection,
    from: Option<&str>,
    through: Option<&str>,
    zone: Option<&str>,
) -> DataResult<(i64, i64, String)> {
    let zone = zone.map(str::to_owned).unwrap_or(preferences(db)?.timezone);
    let tz = agenda::timezone(&zone)?;
    let first = from.map(agenda::date).transpose()?;
    let last = through.map(agenda::date).transpose()?;
    if first.zip(last).is_some_and(|(a, b)| a > b) {
        return Err(DataError::InvalidField);
    }
    let start = first
        .map(|date| agenda::start(date, &tz))
        .transpose()?
        .unwrap_or(i64::MIN);
    let end = last
        .map(|date| agenda::start(agenda::add_days(date, 1)?, &tz))
        .transpose()?
        .unwrap_or(i64::MAX);
    Ok((start, end, zone))
}

pub fn analytics(db: &Connection, query: Query, at: i64) -> DataResult<Analytics> {
    let (start, end, timezone) = boundaries(
        db,
        query.from.as_deref(),
        query.through.as_deref(),
        query.timezone.as_deref(),
    )?;
    if let Some(campaign) = query.campaign_id {
        db.query_row("SELECT id FROM campaigns WHERE id=?1", [campaign], |r| {
            r.get::<_, i64>(0)
        })?;
    }
    let arguments = params![query.campaign_id, query.account_id, start, end, at];
    let counts = db.prepare_cached(&format!("{SCOPE}
        SELECT
        (SELECT count(*) FROM contacts),
        (SELECT count(*) FROM contacts c WHERE NOT EXISTS(SELECT 1 FROM suppressions x WHERE x.email_key=c.email_key)),
        (SELECT count(*) FROM suppressions),
        (SELECT count(DISTINCT campaign_id) FROM campaign_revisions WHERE sealed=1 AND (?1 IS NULL OR campaign_id=?1)),
        (SELECT count(DISTINCT campaign_id) FROM delivery_executions WHERE state='active' AND (?1 IS NULL OR campaign_id=?1) AND (?2 IS NULL OR account_id=?2)),
        (SELECT count(DISTINCT campaign_id) FROM delivery_executions WHERE state='paused' AND (?1 IS NULL OR campaign_id=?1) AND (?2 IS NULL OR account_id=?2)),
        (SELECT count(*) FROM accepted WHERE sequence_parent_id IS NULL),
        (SELECT count(*) FROM accepted WHERE sequence_parent_id IS NOT NULL),
        (SELECT count(*) FROM cohort),
        (SELECT count(DISTINCT r.email_key) FROM responses r JOIN cohort c USING(email_key) WHERE r.classification='human_reply'),
        (SELECT count(*) FROM responses WHERE classification IN ('automatic_reply','out_of_office')),
        (SELECT count(DISTINCT j.id) FROM scope j JOIN inbox_delivery_notices n ON n.job_id=j.id
            WHERE n.disposition='permanent' AND n.occurred_at_ms>=?3 AND n.occurred_at_ms<?4),
        (SELECT count(DISTINCT o.email_key) FROM inbox_opt_outs o WHERE o.occurred_at_ms>=?3 AND o.occurred_at_ms<?4
            AND ((?1 IS NULL AND ?2 IS NULL) OR EXISTS(SELECT 1 FROM cohort c WHERE c.email_key=o.email_key))),
        (SELECT count(*) FROM scope j WHERE j.state='uncertain' AND EXISTS(SELECT 1 FROM delivery_attempts a WHERE a.job_id=j.id
            AND a.outcome='uncertain' AND a.finished_at_ms>=?3 AND a.finished_at_ms<?4)),
        (SELECT count(*) FROM sequence_enrollments n JOIN delivery_executions e ON e.id=n.execution_id
            WHERE n.state IN ('active','waiting','follow_up_due') AND (?1 IS NULL OR e.campaign_id=?1) AND (?2 IS NULL OR n.account_id=?2)),
        (SELECT count(*) FROM sequence_enrollments n JOIN delivery_executions e ON e.id=n.execution_id
            WHERE n.state IN ('active','waiting','follow_up_due') AND n.due_ms IS NOT NULL
            AND (?1 IS NULL OR e.campaign_id=?1) AND (?2 IS NULL OR n.account_id=?2)),
        (SELECT count(*) FROM crm_meetings m JOIN linked_leads l ON l.id=m.lead_id
            WHERE m.status IN ('scheduled','rescheduled') AND m.starts_ms>=max(?3,?5) AND m.starts_ms<?4),
        (SELECT count(*) FROM linked_leads WHERE code='converted'),
        (SELECT count(*) FROM linked_leads WHERE code='interested'),
        (SELECT count(DISTINCT l.email_key) FROM linked_leads l JOIN cohort c USING(email_key)
            WHERE l.code='converted' AND EXISTS(SELECT 1 FROM lead_stage_history h WHERE h.lead_id=l.id AND h.to_stage_id=l.stage_id
                AND h.changed_ms>=?3 AND h.changed_ms<?4)),
        (SELECT count(DISTINCT j.email_key) FROM accepted j JOIN inbox_delivery_notices n ON n.job_id=j.id
            WHERE n.disposition='permanent' AND n.occurred_at_ms>=?3 AND n.occurred_at_ms<?4),
        (SELECT count(DISTINCT c.email_key) FROM cohort c JOIN inbox_opt_outs o USING(email_key)
            WHERE o.occurred_at_ms>=?3 AND o.occurred_at_ms<?4),
        (SELECT count(*) FROM campaign_recipients WHERE revision_id=(SELECT id FROM campaign_revisions
            WHERE campaign_id=?1 AND sealed=1 ORDER BY version DESC LIMIT 1)),
        (SELECT count(*) FROM campaign_recipients WHERE eligible=1 AND revision_id=(SELECT id FROM campaign_revisions
            WHERE campaign_id=?1 AND sealed=1 ORDER BY version DESC LIMIT 1))"))?
        .query_row(arguments, |r| {
            let unique:i64 = r.get(8)?;
            let human:i64 = r.get(9)?;
            let converted:i64 = r.get(19)?;
            let bounced:i64 = r.get(20)?;
            let opted:i64 = r.get(21)?;
            let rate = |n:i64| (unique>0).then(|| n as f64 / unique as f64);
            let original:i64 = r.get(22)?;
            let eligible:i64 = r.get(23)?;
            Ok(Counts {
                total_contacts:r.get(0)?, active_contacts:r.get(1)?, suppressed_addresses:r.get(2)?,
                prepared_campaigns:r.get(3)?, running_campaigns:r.get(4)?, paused_campaigns:r.get(5)?,
                accepted_initial:r.get(6)?,accepted_follow_ups:r.get(7)?,unique_contacted:unique,
                human_respondents:human,automatic_replies:r.get(10)?,permanent_bounces:r.get(11)?,opted_out:r.get(12)?,
                uncertain_submissions:r.get(13)?,active_enrollments:r.get(14)?,upcoming_follow_ups:r.get(15)?,
                meetings_scheduled:r.get(16)?,converted_leads:r.get(17)?,interested_leads:r.get(18)?,
                converted_recipients:converted,bounced_recipients:bounced,opted_out_recipients:opted,
                original_audience:query.campaign_id.map(|_|original),eligible_recipients:query.campaign_id.map(|_|eligible),
                excluded_recipients:query.campaign_id.map(|_|original-eligible),
                reply_rate:rate(human),bounce_rate:rate(bounced),opt_out_rate:rate(opted),conversion_rate:rate(converted),
            })
        })?;
    let stages = json_rows(db,&format!("{SCOPE} SELECT json_object('name',s.name,'count',count(l.id))
        FROM lead_stages s LEFT JOIN linked_leads l ON l.stage_id=s.id GROUP BY s.id ORDER BY s.position,s.id
        LIMIT 24"),params![query.campaign_id,query.account_id,start,end])?;
    let mut statement = db.prepare_cached(&format!(
        "{SCOPE} SELECT v.kind,v.currency,sum(v.minor)
        FROM opportunity_values v JOIN linked_leads l ON l.id=v.lead_id GROUP BY v.kind,v.currency
        ORDER BY v.kind,v.currency"
    ))?;
    let values = statement
        .query_map(
            params![query.campaign_id, query.account_id, start, end],
            |r| {
                Ok(MoneyTotal {
                    kind: r.get(0)?,
                    currency: r.get(1)?,
                    minor: r.get(2)?,
                })
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    let trend = trend(db, &query, &timezone, at)?;
    Ok(Analytics {
        timezone,
        counts,
        stages,
        values,
        trend,
    })
}

fn bucket_end(date: Date, interval: Interval) -> DataResult<Date> {
    match interval {
        Interval::Daily => agenda::add_days(date, 1),
        Interval::Weekly => {
            agenda::add_days(date, 8 - i64::from(date.weekday().to_monday_one_offset()))
        }
        Interval::Monthly => date
            .with()
            .day(1)
            .build()
            .and_then(|first| first.checked_add(Span::new().months(1)))
            .map_err(|_| DataError::InvalidField),
    }
}

fn trend(db: &Connection, query: &Query, timezone: &str, at: i64) -> DataResult<Vec<Value>> {
    let zone = agenda::timezone(timezone)?;
    let today = agenda::local_date(at, &zone)?;
    let last = query
        .through
        .as_deref()
        .map(agenda::date)
        .transpose()?
        .unwrap_or(today);
    let mut first = query
        .from
        .as_deref()
        .map(agenda::date)
        .transpose()?
        .unwrap_or(agenda::add_days(last, -29)?);
    let through = agenda::add_days(last, 1)?;
    if first > last {
        return Ok(Vec::new());
    }
    let (start, end) = (agenda::start(first, &zone)?, agenda::start(through, &zone)?);
    let mut buckets = Vec::new();
    while first < through {
        if buckets.len() == 400 {
            return Err(DataError::FileLimit);
        }
        let next = bucket_end(first, query.interval)?.min(through);
        buckets.push((
            first.to_string(),
            agenda::start(first, &zone)?,
            agenda::start(next, &zone)?,
        ));
        first = next;
    }
    let buckets = serde_json::to_string(&buckets).map_err(|_| DataError::InvalidInput)?;
    json_rows(db,&format!("{SCOPE}, buckets AS (
        SELECT json_extract(value,'$[0]') AS label,json_extract(value,'$[1]') AS lo,json_extract(value,'$[2]') AS hi FROM json_each(?5)
    ) SELECT json_object('date',b.label,
        'accepted',(SELECT count(*) FROM accepted j WHERE j.accepted_at_ms>=b.lo AND j.accepted_at_ms<b.hi),
        'replies',(SELECT count(*) FROM responses r WHERE r.classification='human_reply' AND r.received_ms>=b.lo AND r.received_ms<b.hi),
        'bounces',(SELECT count(DISTINCT n.job_id) FROM inbox_delivery_notices n JOIN scope j ON j.id=n.job_id
            WHERE n.disposition='permanent' AND n.occurred_at_ms>=b.lo AND n.occurred_at_ms<b.hi),
        'optOuts',(SELECT count(DISTINCT o.email_key) FROM inbox_opt_outs o WHERE o.occurred_at_ms>=b.lo AND o.occurred_at_ms<b.hi
            AND ((?1 IS NULL AND ?2 IS NULL) OR EXISTS(SELECT 1 FROM cohort c WHERE c.email_key=o.email_key))),
        'leads',(SELECT count(*) FROM linked_leads l WHERE l.created_ms>=b.lo AND l.created_ms<b.hi),
        'meetings',(SELECT count(*) FROM crm_meetings m JOIN linked_leads l ON l.id=m.lead_id WHERE m.starts_ms>=b.lo AND m.starts_ms<b.hi
            AND m.status IN ('scheduled','rescheduled','completed')),
        'conversions',(SELECT count(DISTINCT h.lead_id) FROM lead_stage_history h JOIN linked_leads l ON l.id=h.lead_id
            JOIN lead_stages s ON s.id=h.to_stage_id AND s.code='converted' WHERE h.changed_ms>=b.lo AND h.changed_ms<b.hi)
    ) FROM buckets b ORDER BY b.lo"),params![query.campaign_id,query.account_id,start,end,buckets])
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    suspended: bool,
    campaigns: Vec<Value>,
    accepted: Vec<Value>,
    inbox_review: Vec<Value>,
    uncertain: Vec<Value>,
    follow_ups: Vec<Value>,
    accounts: Vec<Value>,
    today: agenda::TaskPage,
    overdue: agenda::TaskPage,
    meetings: Vec<agenda::Meeting>,
    lead_activity: Vec<Value>,
}

pub fn overview(db: &Connection, at: i64) -> DataResult<Overview> {
    let suspended = db.query_row(
        "SELECT suspended FROM dispatch_control WHERE singleton=1",
        [],
        |r| r.get(0),
    )?;
    let campaigns = json_rows(db,"SELECT json_object('id',c.id,'executionId',e.id,'name',c.name,'state',e.state)
        FROM delivery_executions e JOIN campaigns c ON c.id=e.campaign_id
        WHERE e.state IN ('active','paused') AND e.sequence_parent_id IS NULL ORDER BY e.id DESC LIMIT 8",[])?;
    let accepted = json_rows(db,"SELECT json_object('id',j.id,'email',j.email_key,'campaignId',e.campaign_id,
        'campaign',c.name,'at',j.accepted_at_ms)
        FROM delivery_jobs j JOIN delivery_executions e ON e.id=j.execution_id JOIN campaigns c ON c.id=e.campaign_id
        WHERE j.accepted_at_ms IS NOT NULL ORDER BY j.accepted_at_ms DESC,j.id DESC LIMIT 8",[])?;
    let inbox_review = json_rows(db,"SELECT json_object('id',id,'accountId',account_id,'sender',sender_key,
        'classification',classification,'confidence',confidence,'at',received_ms)
        FROM inbox_messages WHERE origin='inbound' AND reviewed=0
        AND (classification='human_reply' OR confidence='ambiguous') ORDER BY received_ms DESC,id DESC LIMIT 8",[])?;
    let uncertain = json_rows(db,"SELECT json_object('id',j.id,'email',j.email_key,'campaignId',e.campaign_id,'campaign',c.name)
        FROM delivery_jobs j JOIN delivery_executions e ON e.id=j.execution_id JOIN campaigns c ON c.id=e.campaign_id
        WHERE j.state='uncertain' ORDER BY j.id DESC LIMIT 8",[])?;
    let follow_ups = json_rows(db,"SELECT json_object('id',n.id,'email',n.email_key,'campaignId',e.campaign_id,
        'campaign',c.name,'at',n.due_ms,'state',n.state) FROM sequence_enrollments n
        JOIN delivery_executions e ON e.id=n.execution_id JOIN campaigns c ON c.id=e.campaign_id
        WHERE n.state IN ('active','waiting','follow_up_due','review_required') AND n.due_ms IS NOT NULL
        ORDER BY n.due_ms,n.id LIMIT 8",[])?;
    let accounts = json_rows(db,"SELECT json_object('id',a.id,'name',a.display_name,'smtp',p.health,'imap',q.health,
        'sync',i.state,'lastSuccess',i.last_success_ms,'stale',
        CASE WHEN i.state='healthy' AND i.account_revision=a.revision
            AND i.last_success_ms BETWEEN ?1-60000 AND ?1 THEN 0 ELSE 1 END)
        FROM email_accounts a LEFT JOIN email_endpoints p ON p.account_id=a.id AND p.protocol='smtp'
        LEFT JOIN email_endpoints q ON q.account_id=a.id AND q.protocol='imap'
        LEFT JOIN inbox_settings i ON i.account_id=a.id ORDER BY (p.health='verified' AND q.health='verified'),a.id LIMIT 16",[at])?;
    let lead_activity = json_rows(db,"SELECT json_object('id',l.id,'title',l.title,'kind',a.kind,'at',a.occurred_ms)
        FROM lead_activity a JOIN leads l ON l.id=a.lead_id ORDER BY a.occurred_ms DESC,a.id DESC LIMIT 8",[])?;
    Ok(Overview {
        suspended,
        campaigns,
        accepted,
        inbox_review,
        uncertain,
        follow_ups,
        accounts,
        lead_activity,
        today: agenda::tasks(db, agenda::TaskGroup::Today, 0, at)?,
        overdue: agenda::tasks(db, agenda::TaskGroup::Overdue, 0, at)?,
        meetings: agenda::upcoming_meetings(db, at)?,
    })
}

pub fn delivery_job(db: &Connection, campaign: i64, job: i64) -> DataResult<Value> {
    json_rows(db,"SELECT json_object('id',j.id,'email',j.email_key,'state',j.state,'messageId',j.message_id,
        'dueMs',j.due_ms,'acceptedAtMs',j.accepted_at_ms,'attemptCount',j.attempt_count,'reason',j.reason,'smtpCode',j.last_code,
        'executionState',e.state) FROM delivery_jobs j JOIN delivery_executions e ON e.id=j.execution_id
        WHERE j.id=?1 AND e.campaign_id=?2",params![job,campaign])?.pop().ok_or(DataError::NotFound)
}

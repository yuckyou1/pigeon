use super::{now, preferences, record, required};
use crate::contacts::{self, DataError, DataResult};
use jiff::{
    Span, Timestamp,
    civil::{Date, Time},
    tz::{TimeZone, TimeZoneDatabase},
};
use rusqlite::{Connection, Row, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

pub(super) fn timezone(name: &str) -> DataResult<TimeZone> {
    if name.len() > 80 {
        return Err(DataError::InvalidField);
    }
    TimeZoneDatabase::bundled()
        .get(name)
        .map_err(|_| DataError::InvalidField)
}

pub(super) fn date(value: &str) -> DataResult<Date> {
    if value.len() != 10 {
        return Err(DataError::InvalidField);
    }
    value.parse::<Date>().map_err(|_| DataError::InvalidField)
}

pub(super) fn add_days(date: Date, days: i64) -> DataResult<Date> {
    date.checked_add(Span::new().days(days))
        .map_err(|_| DataError::InvalidField)
}

pub(super) fn start(date: Date, zone: &TimeZone) -> DataResult<i64> {
    zone.to_ambiguous_timestamp(date.at(0, 0, 0, 0))
        .compatible()
        .map(|value| value.as_millisecond())
        .map_err(|_| DataError::InvalidField)
}

pub(super) fn local_date(ms: i64, zone: &TimeZone) -> DataResult<Date> {
    Ok(Timestamp::from_millisecond(ms)
        .map_err(|_| DataError::InvalidField)?
        .to_zoned_datetime(zone.clone())
        .date())
}

fn local_time(date: Date, time: &str, zone: &TimeZone) -> DataResult<i64> {
    if time.len() != 5 || time.as_bytes()[2] != b':' {
        return Err(DataError::InvalidField);
    }
    let time: Time = time.parse().map_err(|_| DataError::InvalidField)?;
    zone.to_ambiguous_timestamp(date.at(time.hour(), time.minute(), 0, 0))
        .unambiguous()
        .map(|value| value.as_millisecond())
        .map_err(|_| DataError::InvalidField)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskInput {
    id: Option<i64>,
    revision: Option<i64>,
    lead_id: Option<i64>,
    contact_id: Option<i64>,
    kind: String,
    title: String,
    description: String,
    due_date: String,
    due_time: Option<String>,
    timezone: String,
    priority: String,
    status: String,
    reminder: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    id: i64,
    revision: i64,
    lead_id: Option<i64>,
    contact_id: Option<i64>,
    kind: String,
    title: String,
    description: String,
    due_date: String,
    due_time: Option<String>,
    timezone: String,
    due_ms: i64,
    priority: String,
    status: String,
    completed_ms: Option<i64>,
    reminder: bool,
}

const TASK_FIELDS: &str =
    "id,revision,lead_id,contact_id,kind,title,description,due_date,due_time,timezone,due_ms,
    priority,status,completed_ms,reminder";

fn task_row(r: &Row<'_>) -> rusqlite::Result<Task> {
    Ok(Task {
        id: r.get(0)?,
        revision: r.get(1)?,
        lead_id: r.get(2)?,
        contact_id: r.get(3)?,
        kind: r.get(4)?,
        title: r.get(5)?,
        description: r.get(6)?,
        due_date: r.get(7)?,
        due_time: r.get(8)?,
        timezone: r.get(9)?,
        due_ms: r.get(10)?,
        priority: r.get(11)?,
        status: r.get(12)?,
        completed_ms: r.get(13)?,
        reminder: r.get(14)?,
    })
}

pub fn save_task(db: &mut Connection, input: TaskInput) -> DataResult<Task> {
    if !matches!(
        input.kind.as_str(),
        "call"
            | "review_reply"
            | "quotation"
            | "information"
            | "arrange_meeting"
            | "manual_follow_up"
            | "custom"
    ) || !matches!(input.priority.as_str(), "low" | "normal" | "high")
        || !matches!(input.status.as_str(), "open" | "completed" | "cancelled")
        || (input.id.is_none() && input.contact_id.is_none() && input.lead_id.is_none())
        || (input.contact_id.is_some() && input.lead_id.is_some())
    {
        return Err(DataError::InvalidInput);
    }
    let title = required(&input.title, 160)?;
    let description = contacts::clean(&input.description, 5000)?;
    let zone = timezone(&input.timezone)?;
    let day = date(&input.due_date)?;
    let day_start = start(day, &zone)?;
    let day_end = start(add_days(day, 1)?, &zone)?;
    if day_end <= day_start {
        return Err(DataError::InvalidField);
    }
    let (due, remind) = if let Some(time) = &input.due_time {
        let instant = local_time(day, time, &zone)?;
        (instant, instant)
    } else {
        (day_end - 1, day_start)
    };
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let at = now(&tx)?;
    let id = if let Some(id) = input.id {
        let changed = tx.execute("UPDATE crm_tasks SET kind=?2,title=?3,description=?4,due_date=?5,due_time=?6,
            timezone=?7,due_ms=?8,priority=?9,status=?10,reminder=?11,remind_ms=?12,
            completed_ms=CASE WHEN ?10='completed' THEN coalesce(completed_ms,?13) END,
            reminded_ms=CASE WHEN remind_ms=?12 AND reminder=?11 AND status=?10 THEN reminded_ms END,
            updated_ms=?13,revision=revision+1 WHERE id=?1 AND revision=?14
            AND lead_id IS ?15 AND contact_id IS ?16",
            params![id,input.kind,title,description,input.due_date,input.due_time,input.timezone,due,input.priority,
                input.status,input.reminder,remind,at,input.revision,input.lead_id,input.contact_id])?;
        if changed != 1 {
            return Err(DataError::Conflict);
        }
        id
    } else {
        tx.execute("INSERT INTO crm_tasks(lead_id,contact_id,kind,title,description,due_date,due_time,timezone,due_ms,
            priority,status,reminder,remind_ms,completed_ms,created_ms,updated_ms)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,CASE WHEN ?11='completed' THEN ?14 END,?14,?14)",
            params![input.lead_id,input.contact_id,input.kind,title,description,input.due_date,input.due_time,input.timezone,
                due,input.priority,input.status,input.reminder,remind,at])?;
        tx.last_insert_rowid()
    };
    if let Some(lead) = input.lead_id {
        let kind = match input.status.as_str() {
            "completed" => "task_completed",
            "cancelled" => "task_cancelled",
            _ if input.id.is_none() => "task_created",
            _ => "task_updated",
        };
        record(&tx, lead, kind, at)?;
    }
    let result = tx.query_row(
        &format!("SELECT {TASK_FIELDS} FROM crm_tasks WHERE id=?1"),
        [id],
        task_row,
    )?;
    tx.commit()?;
    Ok(result)
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskGroup {
    Overdue,
    Today,
    Upcoming,
    Completed,
    Cancelled,
}

#[derive(Serialize)]
pub struct TaskPage {
    pub rows: Vec<Task>,
    pub total: i64,
}

pub fn tasks(db: &Connection, group: TaskGroup, offset: u32, at: i64) -> DataResult<TaskPage> {
    if offset > 1_000_000 {
        return Err(DataError::InvalidInput);
    }
    let zone = timezone(&preferences(db)?.timezone)?;
    let tomorrow = start(add_days(local_date(at, &zone)?, 1)?, &zone)?;
    let (filter, order) = match group {
        TaskGroup::Overdue => ("status='open' AND due_ms<?1", "due_ms,id"),
        TaskGroup::Today => ("status='open' AND due_ms>=?1 AND due_ms<?2", "due_ms,id"),
        TaskGroup::Upcoming => ("status='open' AND due_ms>=?2", "due_ms,id"),
        TaskGroup::Completed => ("status='completed'", "completed_ms DESC,id DESC"),
        TaskGroup::Cancelled => ("status='cancelled'", "updated_ms DESC,id DESC"),
    };
    let scope = format!("FROM crm_tasks WHERE {filter} AND ?1 IS NOT NULL AND ?2 IS NOT NULL");
    let total = db
        .prepare_cached(&format!("SELECT count(*) {scope}"))?
        .query_row(params![at, tomorrow], |r| r.get(0))?;
    let mut s = db.prepare_cached(&format!(
        "SELECT {TASK_FIELDS} {scope} ORDER BY {order} LIMIT 30 OFFSET ?3"
    ))?;
    let rows = s
        .query_map(params![at, tomorrow, offset], task_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(TaskPage { rows, total })
}

pub(super) fn lead_tasks(db: &Connection, id: i64) -> DataResult<Vec<Task>> {
    let mut s = db.prepare_cached(&format!(
        "SELECT {TASK_FIELDS} FROM crm_tasks WHERE lead_id=?1
        ORDER BY status='open' DESC,due_ms,id LIMIT 30"
    ))?;
    Ok(s.query_map([id], task_row)?
        .collect::<rusqlite::Result<_>>()?)
}

pub fn due_reminders(db: &Connection, at: i64) -> DataResult<Vec<Task>> {
    let mut s = db.prepare_cached(&format!("SELECT {TASK_FIELDS} FROM crm_tasks
        WHERE status='open' AND reminder=1 AND reminded_ms IS NULL AND remind_ms<=?1
        AND (SELECT reminders FROM operations_preferences WHERE id=1) ORDER BY remind_ms,id LIMIT 5"))?;
    Ok(s.query_map([at], task_row)?
        .collect::<rusqlite::Result<_>>()?)
}

pub fn dismiss_reminder(db: &Connection, id: i64, revision: i64, at: i64) -> DataResult<()> {
    if db.execute(
        "UPDATE crm_tasks SET reminded_ms=?3 WHERE id=?1 AND revision=?2 AND reminder=1
        AND status='open' AND remind_ms<=?3",
        params![id, revision, at],
    )? != 1
    {
        return Err(DataError::Conflict);
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeetingInput {
    id: Option<i64>,
    revision: Option<i64>,
    lead_id: i64,
    title: String,
    date: String,
    time: String,
    timezone: String,
    duration_minutes: i64,
    location: String,
    notes: String,
    status: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    id: i64,
    revision: i64,
    lead_id: i64,
    title: String,
    date: String,
    time: String,
    timezone: String,
    starts_ms: i64,
    duration_minutes: i64,
    location: String,
    notes: String,
    status: String,
    #[serde(skip)]
    uid: String,
    #[serde(skip)]
    updated_ms: i64,
}

const MEETING_FIELDS: &str = "id,revision,lead_id,title,date,time,timezone,starts_ms,duration_minutes,location,notes,status,calendar_uid,updated_ms";
fn meeting_row(r: &Row<'_>) -> rusqlite::Result<Meeting> {
    Ok(Meeting {
        id: r.get(0)?,
        revision: r.get(1)?,
        lead_id: r.get(2)?,
        title: r.get(3)?,
        date: r.get(4)?,
        time: r.get(5)?,
        timezone: r.get(6)?,
        starts_ms: r.get(7)?,
        duration_minutes: r.get(8)?,
        location: r.get(9)?,
        notes: r.get(10)?,
        status: r.get(11)?,
        uid: r.get(12)?,
        updated_ms: r.get(13)?,
    })
}

pub fn save_meeting(db: &mut Connection, input: MeetingInput) -> DataResult<Meeting> {
    if !matches!(
        input.status.as_str(),
        "scheduled" | "completed" | "cancelled" | "rescheduled"
    ) || !(5..=1440).contains(&input.duration_minutes)
    {
        return Err(DataError::InvalidInput);
    }
    let title = required(&input.title, 160)?;
    let location = contacts::clean(&input.location, 1000)?;
    let notes = contacts::clean(&input.notes, 5000)?;
    let starts = local_time(date(&input.date)?, &input.time, &timezone(&input.timezone)?)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let at = now(&tx)?;
    let id = if let Some(id) = input.id {
        let changed = tx.execute("UPDATE crm_meetings SET title=?2,date=?3,time=?4,timezone=?5,starts_ms=?6,
            duration_minutes=?7,location=?8,notes=?9,status=CASE WHEN starts_ms<>?6 AND ?10='scheduled' THEN 'rescheduled' ELSE ?10 END,
            updated_ms=?11,revision=revision+1 WHERE id=?1 AND revision=?12 AND lead_id=?13",
            params![id,title,input.date,input.time,input.timezone,starts,input.duration_minutes,location,
                notes,input.status,at,input.revision,input.lead_id])?;
        if changed != 1 {
            return Err(DataError::Conflict);
        }
        id
    } else {
        tx.execute("INSERT INTO crm_meetings(lead_id,title,date,time,timezone,starts_ms,duration_minutes,location,notes,status,created_ms,updated_ms)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11)",
            params![input.lead_id,title,input.date,input.time,input.timezone,starts,input.duration_minutes,
                location,notes,input.status,at])?;
        tx.last_insert_rowid()
    };
    let result = meeting(&tx, id)?;
    record(
        &tx,
        input.lead_id,
        match result.status.as_str() {
            "cancelled" => "meeting_cancelled",
            "completed" => "meeting_completed",
            "rescheduled" => "meeting_rescheduled",
            _ => "meeting_scheduled",
        },
        at,
    )?;
    tx.commit()?;
    Ok(result)
}

fn meeting(db: &Connection, id: i64) -> DataResult<Meeting> {
    Ok(db
        .prepare_cached(&format!(
            "SELECT {MEETING_FIELDS} FROM crm_meetings WHERE id=?1"
        ))?
        .query_row([id], meeting_row)?)
}

pub(super) fn lead_meetings(db: &Connection, id: i64) -> DataResult<Vec<Meeting>> {
    let mut s = db.prepare_cached(&format!("SELECT {MEETING_FIELDS} FROM crm_meetings WHERE lead_id=?1 ORDER BY starts_ms DESC,id DESC LIMIT 30"))?;
    Ok(s.query_map([id], meeting_row)?
        .collect::<rusqlite::Result<_>>()?)
}

pub(super) fn upcoming_meetings(db: &Connection, at: i64) -> DataResult<Vec<Meeting>> {
    let mut s = db.prepare_cached(&format!("SELECT {MEETING_FIELDS} FROM crm_meetings
        WHERE starts_ms>=?1 AND status IN ('scheduled','rescheduled') ORDER BY starts_ms,id LIMIT 8"))?;
    Ok(s.query_map([at], meeting_row)?
        .collect::<rusqlite::Result<_>>()?)
}

fn ical_text(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\\n")
        .replace(',', "\\,")
        .replace(';', "\\;")
}

fn ical_time(ms: i64) -> DataResult<String> {
    let ts = Timestamp::from_millisecond(ms).map_err(|_| DataError::InvalidField)?;
    Ok(ts.strftime("%Y%m%dT%H%M%SZ").to_string())
}

fn ical_line(output: &mut String, line: &str) {
    let mut count = 0;
    for ch in line.chars() {
        if count + ch.len_utf8() > 75 {
            output.push_str("\r\n ");
            count = 1;
        }
        output.push(ch);
        count += ch.len_utf8();
    }
    output.push_str("\r\n");
}

pub fn ics(db: &Connection, id: i64) -> DataResult<Vec<u8>> {
    let m = meeting(db, id)?;
    let mut out = String::from(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Pigeon//Workspace meetings//EN\r\nBEGIN:VEVENT\r\n",
    );
    for line in [
        format!("UID:{}@pigeon.local", m.uid),
        format!("SEQUENCE:{}", m.revision - 1),
        format!("DTSTAMP:{}", ical_time(m.updated_ms)?),
        format!("DTSTART:{}", ical_time(m.starts_ms)?),
        format!(
            "DTEND:{}",
            ical_time(m.starts_ms + m.duration_minutes * 60_000)?
        ),
        format!("SUMMARY:{}", ical_text(&m.title)),
        format!("LOCATION:{}", ical_text(&m.location)),
        format!("DESCRIPTION:{}", ical_text(&m.notes)),
        format!("X-PIGEON-TIMEZONE:{}", ical_text(&m.timezone)),
        format!(
            "STATUS:{}",
            if m.status == "cancelled" {
                "CANCELLED"
            } else {
                "CONFIRMED"
            }
        ),
    ] {
        ical_line(&mut out, &line);
    }
    out.push_str("END:VEVENT\r\nEND:VCALENDAR\r\n");
    Ok(out.into_bytes())
}

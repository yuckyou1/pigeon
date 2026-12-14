use super::{analytics, json_rows, now};
use crate::contacts::{DataError, DataResult};
use rusqlite::{Connection, params, types::ValueRef};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{BufWriter, Seek, Write},
    path::{Path, PathBuf},
};
use zip::{ZipWriter, write::SimpleFileOptions};

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Contacts,
    ContactLists,
    Suppression,
    Campaigns,
    Delivery,
    Attempts,
    Sequences,
    HumanReplies,
    Leads,
    LeadHistory,
    Tasks,
    Meetings,
    Analytics,
}

#[derive(Serialize)]
pub struct Definition {
    kind: Kind,
    label: &'static str,
    columns: &'static [&'static str],
    filters: &'static [&'static str],
    #[serde(skip)]
    sql: &'static str,
}

const LEAD_LINK: &str = "EXISTS (SELECT 1 FROM lead_attributions a WHERE a.lead_id=source.lead
    AND (?3 IS NULL OR a.campaign_id=?3)
    AND (?4 IS NULL OR EXISTS(SELECT 1 FROM delivery_executions e JOIN delivery_jobs j ON j.execution_id=e.id
        WHERE e.campaign_id=a.campaign_id AND e.account_id=?4 AND j.email_key=source.email)))";

impl Kind {
    pub fn definition(self) -> Definition {
        let (label,columns,filters,sql): (_, &[_], &[_], _) = match self {
            Self::Contacts => ("Contacts",&["id","email","first_name","last_name","organization","job_title","website","phone","location","updated_ms"], &["date","list"],
                "SELECT id,email_key AS email,first_name,last_name,organization,job_title,website,phone,location,updated_at_ms AS updated_ms,
                 updated_at_ms AS stamp,id AS contact FROM contacts"),
            Self::ContactLists => ("Contact lists",&["id","list","email","organization"], &["list"],
                "SELECT q.id,q.label AS list,c.email_key AS email,c.organization,q.id AS list_id
                 FROM contact_lists q LEFT JOIN list_members m ON m.list_id=q.id LEFT JOIN contacts c ON c.id=m.contact_id"),
            Self::Suppression => ("Suppression registry",&["email","reason","source","added_ms"], &["date","list"],
                "SELECT s.email_key AS email,s.reason,s.source,s.added_at_ms AS added_ms,s.added_at_ms AS stamp,c.id AS contact
                 FROM suppressions s LEFT JOIN contacts c ON c.email_key=s.email_key"),
            Self::Campaigns => ("Campaign summaries",&["id","name","prepared_version","audience","eligible","accepted_initial","accepted_follow_ups","updated_ms"], &["date","campaign","account"],
                "SELECT c.id,c.name,r.version AS prepared_version,
                 (SELECT count(*) FROM campaign_recipients p WHERE p.revision_id=r.id) AS audience,
                 (SELECT count(*) FROM campaign_recipients p WHERE p.revision_id=r.id AND p.eligible=1) AS eligible,
                 (SELECT count(*) FROM delivery_executions e JOIN delivery_jobs j ON j.execution_id=e.id
                    WHERE e.campaign_id=c.id AND e.sequence_parent_id IS NULL AND j.accepted_at_ms IS NOT NULL AND (?4 IS NULL OR e.account_id=?4)) AS accepted_initial,
                 (SELECT count(*) FROM delivery_executions e JOIN delivery_jobs j ON j.execution_id=e.id
                    WHERE e.campaign_id=c.id AND e.sequence_parent_id IS NOT NULL AND j.accepted_at_ms IS NOT NULL AND (?4 IS NULL OR e.account_id=?4)) AS accepted_follow_ups,
                 c.updated_at_ms AS updated_ms,c.updated_at_ms AS stamp,c.id AS campaign
                 FROM campaigns c LEFT JOIN campaign_revisions r ON r.id=(SELECT id FROM campaign_revisions
                    WHERE campaign_id=c.id AND sealed=1 ORDER BY version DESC LIMIT 1)"),
            Self::Delivery => ("Recipient delivery results",&["id","email","campaign","account","state","due_ms","accepted_ms","attempts","reason"], &["date","campaign","account","list"],
                "SELECT j.id,j.email_key AS email,e.campaign_id AS campaign,j.account_id AS account,j.state,j.due_ms,
                 j.accepted_at_ms AS accepted_ms,j.attempt_count AS attempts,j.reason,coalesce(j.accepted_at_ms,j.due_ms) AS stamp,c.id AS contact
                 FROM delivery_jobs j JOIN delivery_executions e ON e.id=j.execution_id LEFT JOIN contacts c ON c.email_key=j.email_key"),
            Self::Attempts => ("Delivery attempts",&["id","job","email","campaign","account","started_ms","finished_ms","outcome","reason","smtp_code"], &["date","campaign","account","list"],
                "SELECT a.id,j.id AS job,j.email_key AS email,e.campaign_id AS campaign,j.account_id AS account,a.started_at_ms AS started_ms,
                 a.finished_at_ms AS finished_ms,a.outcome,a.reason,a.smtp_code,a.started_at_ms AS stamp,c.id AS contact FROM delivery_attempts a
                 JOIN delivery_jobs j ON j.id=a.job_id JOIN delivery_executions e ON e.id=j.execution_id LEFT JOIN contacts c ON c.email_key=j.email_key"),
            Self::Sequences => ("Sequence enrollment results",&["id","email","campaign","account","state","ordinal","due_ms","reason","updated_ms"], &["date","campaign","account","list"],
                "SELECT n.id,n.email_key AS email,e.campaign_id AS campaign,n.account_id AS account,n.state,n.ordinal,n.due_ms,n.reason,n.updated_ms,
                 n.updated_ms AS stamp,c.id AS contact FROM sequence_enrollments n
                 JOIN delivery_executions e ON e.id=n.execution_id LEFT JOIN contacts c ON c.email_key=n.email_key"),
            Self::HumanReplies => ("Human reply summaries",&["id","email","campaign","account","received_ms","reviewed"], &["date","campaign","account","list"],
                "SELECT m.id,j.email_key AS email,e.campaign_id AS campaign,m.account_id AS account,m.received_ms,m.reviewed,m.received_ms AS stamp,
                 c.id AS contact,substr(json_extract(m.payload,'$.plain'),1,8000) AS private_plain_text FROM inbox_messages m
                 JOIN delivery_jobs j ON j.id=m.outgoing_job_id AND j.account_id=m.account_id JOIN delivery_executions e ON e.id=j.execution_id
                 LEFT JOIN contacts c ON c.email_key=j.email_key WHERE m.classification='human_reply' AND m.confidence='confirmed'"),
            Self::Leads => ("Lead records",&["id","email","title","organization","person","stage","campaign","estimated_minor","estimated_currency",
                "confirmed_minor","confirmed_currency","received_minor","received_currency","created_ms","updated_ms"], &["date","campaign","account","list","stage"],
                "SELECT l.id,l.id AS lead,l.email_key AS email,l.title,coalesce(c.organization,l.manual_organization) AS organization,
                coalesce(trim(c.first_name||' '||c.last_name),l.manual_name) AS person,s.name AS stage,l.campaign_id AS campaign,
                v.minor AS estimated_minor,v.currency AS estimated_currency,k.minor AS confirmed_minor,k.currency AS confirmed_currency,
                p.minor AS received_minor,p.currency AS received_currency,l.created_ms,l.updated_ms,l.updated_ms AS stamp,l.stage_id,c.id AS contact
                FROM leads l JOIN lead_stages s ON s.id=l.stage_id LEFT JOIN contacts c ON c.id=l.contact_id AND c.email_key=l.email_key
                LEFT JOIN opportunity_values v ON v.lead_id=l.id AND v.kind='estimated'
                LEFT JOIN opportunity_values k ON k.lead_id=l.id AND k.kind='confirmed'
                LEFT JOIN opportunity_values p ON p.lead_id=l.id AND p.kind='received'"),
            Self::LeadHistory => ("Lead stage history",&["id","lead","email","from_stage","to_stage","source","changed_ms"], &["date","campaign","account","list","stage"],
                "SELECT h.id,l.id AS lead,l.email_key AS email,f.name AS from_stage,t.name AS to_stage,h.source,h.changed_ms,
                 h.changed_ms AS stamp,h.to_stage_id AS stage_id,l.contact_id AS contact FROM lead_stage_history h
                 JOIN leads l ON l.id=h.lead_id LEFT JOIN lead_stages f ON f.id=h.from_stage_id JOIN lead_stages t ON t.id=h.to_stage_id"),
            Self::Tasks => ("Tasks",&["id","lead","contact","email","kind","title","due_date","due_time","timezone","priority","status","completed_ms"],
                &["date","campaign","account","list","stage"],
                "SELECT t.id,t.lead_id AS lead,coalesce(t.contact_id,l.contact_id) AS contact,coalesce(l.email_key,c.email_key) AS email,
                 t.kind,t.title,t.due_date,t.due_time,t.timezone,t.priority,t.status,t.completed_ms,t.due_ms AS stamp,l.stage_id
                 FROM crm_tasks t LEFT JOIN leads l ON l.id=t.lead_id LEFT JOIN contacts c ON c.id=t.contact_id"),
            Self::Meetings => ("Meeting records",&["id","lead","email","title","date","time","timezone","duration_minutes","status"], &["date","campaign","account","list","stage"],
                "SELECT m.id,m.lead_id AS lead,l.email_key AS email,m.title,m.date,m.time,m.timezone,m.duration_minutes,m.status,m.starts_ms AS stamp,
                 l.stage_id,l.contact_id AS contact FROM crm_meetings m JOIN leads l ON l.id=m.lead_id"),
            Self::Analytics => ("Analytics summaries",&["metric","value"], &["date","campaign","account"],
                "SELECT key AS metric,value FROM json_each(?7)"),
        };
        Definition {
            kind: self,
            label,
            columns,
            filters,
            sql,
        }
    }
}

const REPORTS: &[Kind] = &[
    Kind::Contacts,
    Kind::ContactLists,
    Kind::Suppression,
    Kind::Campaigns,
    Kind::Delivery,
    Kind::Attempts,
    Kind::Sequences,
    Kind::HumanReplies,
    Kind::Leads,
    Kind::LeadHistory,
    Kind::Tasks,
    Kind::Meetings,
    Kind::Analytics,
];

pub fn definitions() -> Vec<Definition> {
    REPORTS.iter().map(|kind| kind.definition()).collect()
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    pub kind: Kind,
    columns: Vec<String>,
    from: Option<String>,
    through: Option<String>,
    campaign_id: Option<i64>,
    account_id: Option<i64>,
    list_id: Option<i64>,
    stage_id: Option<i64>,
    #[serde(default)]
    pub include_private: bool,
}

struct Prepared {
    sql: String,
    columns: Vec<String>,
    start: i64,
    end: i64,
    analytics: String,
}

fn prepare(db: &Connection, input: &Query, preview: bool) -> DataResult<Prepared> {
    let d = input.kind.definition();
    if input.include_private && input.kind != Kind::HumanReplies {
        return Err(DataError::InvalidInput);
    }
    let mut columns = if input.columns.is_empty() {
        d.columns.iter().map(|s| (*s).into()).collect()
    } else {
        input.columns.clone()
    };
    if columns.len() > 24
        || columns.iter().collect::<BTreeSet<_>>().len() != columns.len()
        || columns.iter().any(|s| {
            !d.columns.contains(&s.as_str())
                && !(input.include_private && s == "private_plain_text")
        })
    {
        return Err(DataError::InvalidInput);
    }
    if input.include_private && !columns.iter().any(|s| s == "private_plain_text") {
        columns.push("private_plain_text".into());
    }
    for (provided, filter) in [
        ((input.from.is_some() || input.through.is_some()), "date"),
        (input.campaign_id.is_some(), "campaign"),
        (input.account_id.is_some(), "account"),
        (input.list_id.is_some(), "list"),
        (input.stage_id.is_some(), "stage"),
    ] {
        if provided && !d.filters.contains(&filter) {
            return Err(DataError::InvalidInput);
        }
    }
    let (start, end, _) =
        analytics::boundaries(db, input.from.as_deref(), input.through.as_deref(), None)?;
    let mut values = String::new();
    let mut conditions = vec![
        "?1 IS NOT NULL",
        "?2 IS NOT NULL",
        "(?3 IS NULL OR ?3>0)",
        "(?4 IS NULL OR ?4>0)",
        "(?5 IS NULL OR ?5>0)",
        "(?6 IS NULL OR ?6>0)",
        "?7 IS NOT NULL",
    ];
    if input.kind == Kind::Analytics {
        let query = analytics::Query {
            campaign_id: input.campaign_id,
            account_id: input.account_id,
            from: input.from.clone(),
            through: input.through.clone(),
            ..Default::default()
        };
        let summary = analytics::analytics(db, query, now(db)?)?;
        let mut metrics =
            serde_json::to_value(&summary.counts).map_err(|_| DataError::Unavailable)?;
        if let Some(entries) = metrics.as_object_mut() {
            for value in summary.values {
                entries.insert(
                    format!("{}_{}_minor", value.kind, value.currency),
                    value.minor.into(),
                );
            }
        }
        values = metrics.to_string();
    } else {
        if d.filters.contains(&"date") {
            conditions.push("stamp>=?1 AND stamp<?2");
        }
        if input.kind == Kind::ContactLists {
            conditions.push("(?5 IS NULL OR list_id=?5)");
        } else if d.filters.contains(&"list") {
            conditions.push("(?5 IS NULL OR EXISTS(SELECT 1 FROM list_members m WHERE m.contact_id=source.contact AND m.list_id=?5))");
        }
        if d.filters.contains(&"stage") {
            conditions.push("(?6 IS NULL OR stage_id=?6)");
        }
        match input.kind {
            Kind::Campaigns => {
                conditions.push("(?3 IS NULL OR campaign=?3)");
                conditions.push("(?4 IS NULL OR EXISTS(SELECT 1 FROM delivery_executions e WHERE e.campaign_id=source.campaign AND e.account_id=?4))");
            }
            Kind::Delivery | Kind::Attempts | Kind::Sequences | Kind::HumanReplies => {
                conditions.push("(?3 IS NULL OR campaign=?3)");
                conditions.push("(?4 IS NULL OR account=?4)");
            }
            Kind::Leads | Kind::LeadHistory | Kind::Tasks | Kind::Meetings
                if input.campaign_id.is_some() || input.account_id.is_some() =>
            {
                conditions.push(LEAD_LINK);
            }
            _ => {}
        }
    }
    let limit = if preview { "LIMIT 20" } else { "" };
    let order = if input.kind == Kind::Analytics {
        "metric"
    } else if input.kind == Kind::Suppression {
        "added_ms DESC,email"
    } else if input.kind == Kind::ContactLists {
        "id,email"
    } else {
        "id DESC"
    };
    Ok(Prepared {
        sql: format!(
            "SELECT {} FROM ({}) source WHERE {} ORDER BY {order} {limit}",
            columns.join(","),
            d.sql,
            conditions.join(" AND ")
        ),
        columns,
        start,
        end,
        analytics: values,
    })
}

fn row_text(cell: ValueRef<'_>) -> String {
    match cell {
        ValueRef::Null | ValueRef::Blob(_) => String::new(),
        ValueRef::Integer(i) => i.to_string(),
        ValueRef::Real(n) => n.to_string(),
        ValueRef::Text(bytes) => String::from_utf8_lossy(bytes).into_owned(),
    }
}

#[derive(Serialize)]
pub struct Preview {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

pub fn preview(db: &Connection, input: &Query) -> DataResult<Preview> {
    let p = prepare(db, input, true)?;
    let mut statement = db.prepare(&p.sql)?;
    let rows = statement
        .query_map(
            params![
                p.start,
                p.end,
                input.campaign_id,
                input.account_id,
                input.list_id,
                input.stage_id,
                p.analytics
            ],
            |row| {
                (0..p.columns.len())
                    .map(|i| row.get_ref(i).map(row_text))
                    .collect()
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Preview {
        columns: p.columns,
        rows,
    })
}

pub fn filter_options(db: &Connection) -> DataResult<serde_json::Value> {
    Ok(serde_json::json!({
        "campaigns":json_rows(db,"SELECT json_object('id',id,'name',name) FROM campaigns ORDER BY updated_at_ms DESC LIMIT 200",[])?,
        "accounts":json_rows(db,"SELECT json_object('id',id,'name',display_name) FROM email_accounts ORDER BY display_name LIMIT 200",[])?,
        "lists":json_rows(db,"SELECT json_object('id',id,'name',label) FROM contact_lists ORDER BY label LIMIT 200",[])?,
        "stages":super::stages(db)?,
    }))
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Csv,
    Xlsx,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Xlsx => "xlsx",
        }
    }
}

fn csv_text(value: String) -> String {
    let dangerous = |c: char| {
        matches!(
            c,
            '=' | '+' | '-' | '@' | '\t' | '\r' | '\n' | '＝' | '＋' | '－' | '＠'
        )
    };
    if value.starts_with(dangerous)
        || value
            .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '\u{feff}' | '\u{200b}'))
            .starts_with(dangerous)
    {
        return format!("'{value}");
    }
    value
}

fn xml(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => result.push_str("&amp;"),
            '<' => result.push_str("&lt;"),
            '>' => result.push_str("&gt;"),
            '\r' => result.push_str("&#13;"),
            '\t'
            | '\n'
            | '\u{20}'..='\u{D7FF}'
            | '\u{E000}'..='\u{FFFD}'
            | '\u{10000}'..='\u{10FFFF}' => result.push(c),
            _ => {}
        }
    }
    result
}

fn io<T>(result: std::io::Result<T>) -> DataResult<T> {
    result.map_err(|_| DataError::FileAccess)
}

fn xlsx_entry<W: Write + Seek>(zip: &mut ZipWriter<W>, name: &str) -> DataResult<()> {
    zip.start_file(
        name,
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
    )
    .map_err(|_| DataError::FileAccess)
}

fn xlsx_row(
    w: &mut impl Write,
    row: usize,
    cells: impl Iterator<Item = (String, bool)>,
) -> DataResult<()> {
    io(write!(w, "<row r=\"{row}\">"))?;
    for (index, (value, numeric)) in cells.enumerate() {
        let col = (b'A' + index as u8) as char;
        if numeric {
            io(write!(w, "<c r=\"{col}{row}\"><v>{value}</v></c>"))?;
        } else {
            io(write!(
                w,
                "<c r=\"{col}{row}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                xml(&value)
            ))?;
        }
    }
    io(w.write_all(b"</row>"))
}

const XLSX_PARTS: &[(&str, &str)] = &[
    (
        "[Content_Types].xml",
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#,
    ),
    (
        "_rels/.rels",
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
    ),
    (
        "xl/workbook.xml",
        r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Pigeon report" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
    ),
    (
        "xl/_rels/workbook.xml.rels",
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
    ),
];

pub fn write(db: &Connection, input: &Query, format: Format, file: &mut File) -> DataResult<usize> {
    let p = prepare(db, input, false)?;
    let width = p.columns.len();
    let mut statement = db.prepare(&p.sql)?;
    let mut rows = statement.query(params![
        p.start,
        p.end,
        input.campaign_id,
        input.account_id,
        input.list_id,
        input.stage_id,
        p.analytics
    ])?;
    let mut count = 0;
    match format {
        Format::Csv => {
            let mut csv = csv::Writer::from_writer(file);
            csv.write_record(&p.columns)
                .map_err(|_| DataError::FileAccess)?;
            while let Some(row) = rows.next()? {
                let cells = (0..width)
                    .map(|i| {
                        row.get_ref(i).map(|cell| {
                            let text = row_text(cell);
                            if matches!(cell, ValueRef::Text(_)) {
                                csv_text(text)
                            } else {
                                text
                            }
                        })
                    })
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                csv.write_record(cells).map_err(|_| DataError::FileAccess)?;
                count += 1;
            }
            io(csv.flush())?;
        }
        Format::Xlsx => {
            let mut zip = ZipWriter::new(BufWriter::new(file));
            for (name, contents) in XLSX_PARTS {
                xlsx_entry(&mut zip, name)?;
                io(zip.write_all(contents.as_bytes()))?;
            }
            xlsx_entry(&mut zip, "xl/worksheets/sheet1.xml")?;
            io(zip.write_all(br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#))?;
            xlsx_row(
                &mut zip,
                1,
                p.columns.into_iter().map(|column| (column, false)),
            )?;
            while let Some(row) = rows.next()? {
                count += 1;
                if count >= 1_048_576 {
                    return Err(DataError::FileLimit);
                }
                let cells = (0..width)
                    .map(|i| {
                        row.get_ref(i).map(|cell| {
                            (
                                row_text(cell),
                                matches!(cell, ValueRef::Integer(_) | ValueRef::Real(_)),
                            )
                        })
                    })
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                xlsx_row(&mut zip, count + 1, cells.into_iter())?;
            }
            io(zip.write_all(b"</sheetData></worksheet>"))?;
            let mut writer = zip.finish().map_err(|_| DataError::FileAccess)?;
            io(writer.flush())?;
        }
    }
    Ok(count)
}

pub fn selected_path(path: &Path, root: &Path, extension: &str) -> DataResult<PathBuf> {
    use std::path::Component;
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(DataError::FileAccess);
    }
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or(DataError::FileAccess)?;
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if name.len() > 220
        || name.starts_with('.')
        || name.ends_with([' ', '.'])
        || name
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        || matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|part| {
                part.len() <= 3
                    && matches!(
                        part,
                        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
            })
        })
        || !path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case(extension))
    {
        return Err(DataError::UnsupportedFile);
    }
    let dir = io(fs::canonicalize(
        path.parent().ok_or(DataError::FileAccess)?,
    ))?;
    let root = io(fs::canonicalize(root))?;
    #[cfg(windows)]
    if dir.to_string_lossy().to_lowercase().trim_end_matches('\\')
        == root.to_string_lossy().to_lowercase()
        || dir
            .to_string_lossy()
            .to_lowercase()
            .starts_with(&(root.to_string_lossy().to_lowercase() + "\\"))
    {
        return Err(DataError::FileAccess);
    }
    if dir.starts_with(root) {
        return Err(DataError::FileAccess);
    }
    Ok(dir.join(name))
}

pub fn publish<T>(path: &Path, work: impl FnOnce(&mut File) -> DataResult<T>) -> DataResult<T> {
    let mut file = io(tempfile::NamedTempFile::new_in(
        path.parent().ok_or(DataError::FileAccess)?,
    ))?;
    let result = work(file.as_file_mut())?;
    io(file.as_file().sync_all())?;
    file.persist_noclobber(path).map_err(|error| {
        if error.error.kind() == std::io::ErrorKind::AlreadyExists {
            DataError::Conflict
        } else {
            DataError::FileAccess
        }
    })?;
    Ok(result)
}

use crate::{
    contacts::{self, DataError, DataResult, NOW},
    imports::{self, ImportFile, Table, WorkbookOptions},
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub email: String,
    pub reason: String,
    pub source: String,
    pub added_at_ms: i64,
    pub contact_id: Option<i64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    pub search: String,
    pub source: Option<String>,
    pub offset: u32,
    pub limit: u32,
}
#[derive(Serialize)]
pub struct Page {
    pub rows: Vec<Entry>,
    pub total: u32,
}

pub fn list(db: &Connection, query: Query) -> DataResult<Page> {
    if !(1..=100).contains(&query.limit)
        || query.offset > 1_000_000
        || query
            .source
            .as_ref()
            .is_some_and(|source| !matches!(source.as_str(), "manual" | "import"))
    {
        return Err(DataError::InvalidInput);
    }
    let term = contacts::clean(&query.search, 256)?.to_lowercase();
    let from="FROM suppressions s LEFT JOIN contacts c ON c.email_key=s.email_key
        WHERE (?1='' OR instr(s.email_key,?1)>0 OR instr(lower(s.email),?1)>0 OR instr(lower(s.reason),?1)>0)
        AND (?2 IS NULL OR s.source=?2)";
    let total = db
        .prepare_cached(&format!("SELECT count(*) {from}"))?
        .query_row(params![term, query.source], |row| row.get(0))?;
    let rows = db
        .prepare_cached(&format!(
            "SELECT s.email,s.reason,s.source,s.added_at_ms,c.id {from}
        ORDER BY s.added_at_ms DESC,s.email_key LIMIT ?3 OFFSET ?4"
        ))?
        .query_map(
            params![term, query.source, query.limit, query.offset],
            |row| {
                Ok(Entry {
                    email: row.get(0)?,
                    reason: row.get(1)?,
                    source: row.get(2)?,
                    added_at_ms: row.get(3)?,
                    contact_id: row.get(4)?,
                })
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Page { rows, total })
}

fn create(db: &Connection, email: &str, reason: &str, source: &str) -> DataResult<bool> {
    let key = contacts::email_key(email)?;
    let reason = contacts::clean(reason, 512)?;
    if reason.is_empty() {
        return Err(DataError::InvalidField);
    }
    let added = db
        .prepare_cached(&format!(
            "INSERT INTO suppressions(email_key,email,reason,source,added_at_ms)
        VALUES(?1,?2,?3,?4,{NOW}) ON CONFLICT DO NOTHING"
        ))?
        .execute(params![key, email.trim(), reason, source])?
        != 0;
    if added {
        record_contact(db, &key, "suppressed")?;
    }
    Ok(added)
}

fn record_contact(db: &Connection, key: &str, kind: &str) -> DataResult<()> {
    db.prepare_cached(&format!(
        "INSERT INTO contact_events(contact_id,kind,occurred_at_ms)
        SELECT id,?2,{NOW} FROM contacts WHERE email_key=?1"
    ))?
    .execute(params![key, kind])?;
    Ok(())
}

pub fn add(db: &mut Connection, email: &str, reason: &str) -> DataResult<bool> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let added = create(&tx, email, reason, "manual")?;
    tx.commit()?;
    Ok(added)
}

pub(crate) fn from_inbox(
    db: &Connection,
    email: &str,
    reason: &'static str,
    now: i64,
) -> DataResult<()> {
    let key = contacts::email_key(email)?;
    if db.execute(
        "INSERT INTO suppressions(email_key,email,reason,source,added_at_ms)
         VALUES(?1,?1,?2,'manual',?3) ON CONFLICT DO NOTHING",
        params![key, reason, now],
    )? != 0
    {
        record_contact(db, &key, "suppressed")?;
    }
    Ok(())
}

pub fn remove(db: &mut Connection, email: &str, confirmed: bool) -> DataResult<()> {
    if !confirmed {
        return Err(DataError::InvalidInput);
    }
    let key = contacts::email_key(email)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if tx.execute("DELETE FROM suppressions WHERE email_key=?1", [&key])? != 1 {
        return Err(DataError::NotFound);
    }
    record_contact(&tx, &key, "suppression_removed")?;
    tx.commit()?;
    Ok(())
}

pub(crate) fn inherit(
    db: &Connection,
    old_key: &str,
    new_key: &str,
    email: &str,
) -> DataResult<()> {
    if old_key == new_key {
        return Ok(());
    }
    let added=db.execute(&format!("INSERT INTO suppressions(email_key,email,reason,source,added_at_ms)
        SELECT ?1,?2,reason,source,{NOW} FROM suppressions WHERE email_key=?3 ON CONFLICT DO NOTHING"),params![new_key,email,old_key])?!=0;
    if added {
        record_contact(db, new_key, "suppressed")?;
    }
    Ok(())
}

#[derive(Default, Serialize)]
pub struct ImportSummary {
    pub added: u32,
    pub duplicates: u32,
    pub invalid: u32,
}

pub struct SuppressionImport(Table);

pub fn parse_csv(bytes: &[u8]) -> DataResult<SuppressionImport> {
    let file = ImportFile::identify("suppression.csv", bytes)?;
    let table = Table::load(&file, bytes, WorkbookOptions::default())?;
    Ok(SuppressionImport(table))
}
pub fn import(db: &mut Connection, parsed: SuppressionImport) -> DataResult<ImportSummary> {
    let table = parsed.0;
    let email_columns = table
        .headers
        .iter()
        .enumerate()
        .filter(|(_, name)| {
            matches!(
                name.trim().to_ascii_lowercase().as_str(),
                "email" | "email address"
            )
        })
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    let [email_column] = email_columns.as_slice() else {
        return Err(DataError::InvalidInput);
    };
    let reason_column = table
        .headers
        .iter()
        .position(|name| name.eq_ignore_ascii_case("reason"));
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut summary = ImportSummary::default();
    for row in table.rows {
        if row.issue.is_some() {
            summary.invalid += 1;
            continue;
        }
        let email = row
            .cells
            .get(*email_column)
            .map(String::as_str)
            .unwrap_or_default();
        let reason = reason_column
            .and_then(|index| row.cells.get(index))
            .map(String::as_str)
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("Imported suppression");
        match create(&tx, email, reason, "import") {
            Ok(true) => summary.added += 1,
            Ok(false) => summary.duplicates += 1,
            Err(DataError::InvalidEmail | DataError::InvalidField) => summary.invalid += 1,
            Err(error) => return Err(error),
        }
    }
    tx.commit()?;
    Ok(summary)
}

pub fn export(db: &Connection) -> DataResult<Vec<u8>> {
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer
        .write_record(["email", "reason", "source", "added_at_utc"])
        .map_err(|_| DataError::FileAccess)?;
    let mut query = db.prepare_cached(
        "SELECT email,reason,source,strftime('%Y-%m-%dT%H:%M:%fZ',added_at_ms/1000.0,'unixepoch')
        FROM suppressions ORDER BY added_at_ms,email_key",
    )?;
    let mut cursor = query.query([])?;
    while let Some(row) = cursor.next()? {
        let email = imports::csv_safe(&row.get::<_, String>(0)?);
        let reason = imports::csv_safe(&row.get::<_, String>(1)?);
        writer
            .write_record([email, reason, row.get(2)?, row.get(3)?])
            .map_err(|_| DataError::FileAccess)?;
        if writer.get_ref().len() > imports::MAX_BYTES {
            return Err(DataError::FileLimit);
        }
    }
    writer.into_inner().map_err(|_| DataError::FileAccess)
}

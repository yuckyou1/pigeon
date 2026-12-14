use rusqlite::{Connection, ErrorCode, OptionalExtension, Row, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DataError {
    InvalidInput,
    InvalidEmail,
    InvalidField,
    Conflict,
    NotFound,
    Unavailable,
    Busy,
    FileAccess,
    UnsupportedFile,
    MalformedFile,
    FileLimit,
    Cancelled,
    PreviewRequired,
    CredentialUnavailable,
    CredentialRequired,
    CleanupPending,
    Dns,
    Connect,
    Timeout,
    Tls,
    UpgradeRequired,
    Authentication,
    Mailbox,
    Protocol,
}

impl From<rusqlite::Error> for DataError {
    fn from(error: rusqlite::Error) -> Self {
        match error.sqlite_error_code() {
            Some(ErrorCode::ConstraintViolation) => Self::Conflict,
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::Busy,
            _ if matches!(error, rusqlite::Error::QueryReturnedNoRows) => Self::NotFound,
            _ => Self::Unavailable,
        }
    }
}

pub type DataResult<T> = Result<T, DataError>;
pub const NOW: &str = "CAST(unixepoch('subsec') * 1000 AS INTEGER)";

pub fn email_key(email: &str) -> DataResult<String> {
    let email = email.trim();
    let (local, domain) = email.split_once('@').ok_or(DataError::InvalidEmail)?;
    if email.len() > 254
        || local.is_empty()
        || local.len() > 64
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^_`{|}~".contains(&b))
    {
        return Err(DataError::InvalidEmail);
    }
    let ascii = idna::domain_to_ascii_strict(domain).map_err(|_| DataError::InvalidEmail)?;
    if local.len() + ascii.len() + 1 > 254
        || !ascii.contains('.')
        || ascii.split('.').any(|part| {
            part.is_empty()
                || part.len() > 63
                || part.starts_with('-')
                || part.ends_with('-')
                || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(DataError::InvalidEmail);
    }
    Ok(format!(
        "{}@{}",
        local.to_ascii_lowercase(),
        ascii.to_ascii_lowercase()
    ))
}

pub fn clean(value: &str, max: usize) -> DataResult<String> {
    if value.len() > max || value.contains('\0') {
        return Err(DataError::InvalidField);
    }
    Ok(value.trim().to_owned())
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Fields {
    pub first_name: String,
    pub last_name: String,
    pub organization: String,
    pub job_title: String,
    pub website: String,
    pub phone: String,
    pub location: String,
    pub notes: String,
}

impl Fields {
    pub fn validate(&mut self) -> DataResult<()> {
        for field in [
            &mut self.first_name,
            &mut self.last_name,
            &mut self.organization,
            &mut self.job_title,
            &mut self.website,
            &mut self.phone,
            &mut self.location,
        ] {
            *field = clean(field, 1024)?;
        }
        self.notes = clean(&self.notes, 8192)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomValue {
    pub field_id: i64,
    pub value: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactInput {
    pub id: Option<i64>,
    pub revision: Option<i64>,
    pub email: String,
    #[serde(flatten)]
    pub fields: Fields,
    #[serde(default)]
    pub values: Vec<CustomValue>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactRow {
    pub id: i64,
    pub revision: i64,
    pub email: String,
    pub first_name: String,
    pub last_name: String,
    pub organization: String,
    pub job_title: String,
    pub phone: String,
    pub location: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub suppressed: bool,
}

fn contact_row(r: &Row<'_>) -> rusqlite::Result<ContactRow> {
    Ok(ContactRow {
        id: r.get(0)?,
        revision: r.get(1)?,
        email: r.get(2)?,
        first_name: r.get(3)?,
        last_name: r.get(4)?,
        organization: r.get(5)?,
        job_title: r.get(6)?,
        phone: r.get(7)?,
        location: r.get(8)?,
        created_at_ms: r.get(9)?,
        updated_at_ms: r.get(10)?,
        suppressed: r.get(11)?,
    })
}

const ROWS: &str = "c.id,c.revision,c.email,c.first_name,c.last_name,c.organization,c.job_title,c.phone,c.location,
    c.created_at_ms,c.updated_at_ms,EXISTS(SELECT 1 FROM suppressions s WHERE s.email_key=c.email_key)";

#[derive(Debug, Clone, Copy, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    Name,
    Email,
    Organization,
    Updated,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactQuery {
    pub search: String,
    pub offset: u32,
    pub limit: u32,
    pub list_id: Option<i64>,
    pub tag_id: Option<i64>,
    pub suppressed: Option<bool>,
    #[serde(default)]
    pub sort: Sort,
    #[serde(default)]
    pub descending: bool,
}

#[derive(Serialize)]
pub struct ContactPage {
    pub rows: Vec<ContactRow>,
    pub total: u32,
}

pub fn contact_list(db: &Connection, query: ContactQuery) -> DataResult<ContactPage> {
    let search = clean(&query.search, 256)?;
    if query.offset > 1_000_000 || !(1..=100).contains(&query.limit) {
        return Err(DataError::InvalidInput);
    }
    let full_text = search
        .split_whitespace()
        .take(12)
        .map(|word| format!("\"{}\"*", word.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" AND ");
    let search_clause = if full_text.is_empty() {
        ""
    } else {
        " AND c.id IN (SELECT rowid FROM contact_search WHERE contact_search MATCH ?1)"
    };
    let filter = format!("FROM contacts c WHERE length(?1)>=0
        AND (?2 IS NULL OR EXISTS(SELECT 1 FROM list_members WHERE list_id=?2 AND contact_id=c.id))
        AND (?3 IS NULL OR EXISTS(SELECT 1 FROM tag_members WHERE tag_id=?3 AND contact_id=c.id))
        AND (?4 IS NULL OR ?4=EXISTS(SELECT 1 FROM suppressions s WHERE s.email_key=c.email_key)){search_clause}");
    let filter_params = params![full_text, query.list_id, query.tag_id, query.suppressed];
    let total = db.query_row(&format!("SELECT count(*) {filter}"), filter_params, |r| {
        r.get(0)
    })?;
    let direction = if query.descending { "DESC" } else { "ASC" };
    let order = match query.sort {
        Sort::Name => format!(
            "c.last_name COLLATE NOCASE {direction}, c.first_name COLLATE NOCASE {direction}"
        ),
        Sort::Email => format!("c.email_key {direction}"),
        Sort::Organization => format!("c.organization COLLATE NOCASE {direction}"),
        Sort::Updated => format!("c.updated_at_ms {direction}"),
    };
    let mut statement = db.prepare_cached(&format!(
        "SELECT {ROWS} {filter} ORDER BY {order}, c.id {direction} LIMIT ?5 OFFSET ?6"
    ))?;
    let rows = statement
        .query_map(
            params![
                full_text,
                query.list_id,
                query.tag_id,
                query.suppressed,
                query.limit,
                query.offset
            ],
            contact_row,
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ContactPage { rows, total })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactEvent {
    pub kind: String,
    pub occurred_at_ms: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactDetail {
    #[serde(flatten)]
    pub row: ContactRow,
    pub website: String,
    pub notes: String,
    pub list_ids: Vec<i64>,
    pub tag_ids: Vec<i64>,
    pub values: Vec<CustomValue>,
    pub events: Vec<ContactEvent>,
}

pub fn contact_detail(db: &Connection, id: i64) -> DataResult<ContactDetail> {
    let (row, website, notes) = db.query_row(
        &format!("SELECT {ROWS},c.website,c.notes FROM contacts c WHERE id=?1"),
        [id],
        |r| Ok((contact_row(r)?, r.get(12)?, r.get(13)?)),
    )?;
    let ids = |sql| -> DataResult<Vec<i64>> {
        Ok(db
            .prepare_cached(sql)?
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    };
    let values = db
        .prepare_cached(
            "SELECT field_id,value FROM custom_values WHERE contact_id=?1 ORDER BY field_id",
        )?
        .query_map([id], |r| {
            Ok(CustomValue {
                field_id: r.get(0)?,
                value: r.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let events = db.prepare_cached("SELECT kind,occurred_at_ms FROM contact_events WHERE contact_id=?1 ORDER BY id DESC LIMIT 50")?
        .query_map([id], |r|Ok(ContactEvent {kind:r.get(0)?,occurred_at_ms:r.get(1)?}))?.collect::<rusqlite::Result<_>>()?;
    Ok(ContactDetail {
        row,
        website,
        notes,
        list_ids: ids("SELECT list_id FROM list_members WHERE contact_id=?1 ORDER BY list_id")?,
        tag_ids: ids("SELECT tag_id FROM tag_members WHERE contact_id=?1 ORDER BY tag_id")?,
        values,
        events,
    })
}

pub fn insert_contact(db: &Connection, email: &str, key: &str, f: &Fields) -> DataResult<i64> {
    Ok(db.prepare_cached(&format!("INSERT INTO contacts(email,email_key,first_name,last_name,organization,job_title,website,phone,location,notes,created_at_ms,updated_at_ms)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,{NOW},{NOW}) RETURNING id"))?
        .query_row(params![email,key,f.first_name,f.last_name,f.organization,f.job_title,f.website,f.phone,f.location,f.notes], |r|r.get(0))?)
}

pub fn event(db: &Connection, id: i64, kind: &str) -> DataResult<()> {
    db.prepare_cached(&format!(
        "INSERT INTO contact_events(contact_id,kind,occurred_at_ms) VALUES(?1,?2,{NOW})"
    ))?
    .execute(params![id, kind])?;
    Ok(())
}

pub fn contact_save(db: &mut Connection, mut input: ContactInput) -> DataResult<ContactDetail> {
    input.fields.validate()?;
    let key = email_key(&input.email)?;
    if input.values.len() > 100 {
        return Err(DataError::InvalidInput);
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let f = &input.fields;
    let (id, kind) = match (input.id, input.revision) {
        (Some(id), Some(revision)) => {
            let previous_key: String = tx
                .query_row(
                    "SELECT email_key FROM contacts WHERE id=?1 AND revision=?2",
                    params![id, revision],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or(DataError::Conflict)?;
            let changed = tx.execute(&format!("UPDATE contacts SET email=?1,email_key=?2,first_name=?3,last_name=?4,organization=?5,
                job_title=?6,website=?7,phone=?8,location=?9,notes=?10,updated_at_ms={NOW},revision=revision+1 WHERE id=?11 AND revision=?12"),
                params![input.email.trim(),key,f.first_name,f.last_name,f.organization,f.job_title,f.website,f.phone,f.location,f.notes,id,revision])?;
            if changed != 1 {
                return Err(DataError::Conflict);
            }
            crate::suppression::inherit(&tx, &previous_key, &key, input.email.trim())?;
            (id, "edited")
        }
        (None, None) => (insert_contact(&tx, input.email.trim(), &key, f)?, "created"),
        _ => return Err(DataError::InvalidInput),
    };
    let mut seen = HashSet::new();
    for value in input.values {
        if !seen.insert(value.field_id) {
            return Err(DataError::InvalidInput);
        }
        let field_type: String = tx.query_row(
            "SELECT field_type FROM custom_fields WHERE id=?1",
            [value.field_id],
            |r| r.get(0),
        )?;
        set_value(
            &tx,
            id,
            value.field_id,
            &typed_value(&field_type, &value.value)?,
        )?;
    }
    event(&tx, id, kind)?;
    tx.commit()?;
    contact_detail(db, id)
}

pub fn contact_delete(db: &Connection, id: i64, revision: i64) -> DataResult<()> {
    if db.execute(
        "DELETE FROM contacts WHERE id=?1 AND revision=?2",
        params![id, revision],
    )? == 1
    {
        Ok(())
    } else {
        Err(DataError::Conflict)
    }
}

pub fn typed_value(kind: &str, value: &str) -> DataResult<String> {
    let value = clean(value, 2048)?;
    if value.is_empty() {
        return Ok(value);
    }
    match kind {
        "text" => Ok(value),
        "number" if value.parse::<f64>().is_ok_and(f64::is_finite) => Ok(value),
        "date" if valid_date(&value) => Ok(value),
        "boolean" => match value.to_ascii_lowercase().as_str() {
            "true" | "yes" | "1" => Ok("true".into()),
            "false" | "no" | "0" => Ok("false".into()),
            _ => Err(DataError::InvalidField),
        },
        "url"
            if url::Url::parse(&value).is_ok_and(|url| {
                matches!(url.scheme(), "http" | "https")
                    && url.has_host()
                    && url.username().is_empty()
                    && url.password().is_none()
            }) =>
        {
            Ok(value)
        }
        _ => Err(DataError::InvalidField),
    }
}

fn valid_date(value: &str) -> bool {
    if value.len() != 10 || !value.is_ascii() || &value[4..5] != "-" || &value[7..8] != "-" {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        value[..4].parse::<u32>(),
        value[5..7].parse::<u32>(),
        value[8..].parse::<u32>(),
    ) else {
        return false;
    };
    let days = match month {
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        _ => 0,
    };
    year > 0
        && (1..=days).contains(&day)
        && value
            .bytes()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
}

pub fn set_value(db: &Connection, id: i64, field: i64, value: &str) -> DataResult<()> {
    if value.is_empty() {
        db.prepare_cached("DELETE FROM custom_values WHERE contact_id=?1 AND field_id=?2")?
            .execute(params![id, field])?;
    } else {
        db.prepare_cached("INSERT INTO custom_values(contact_id,field_id,value) VALUES(?1,?2,?3) ON CONFLICT(contact_id,field_id) DO UPDATE SET value=excluded.value")?.execute(params![id,field,value])?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CatalogKind {
    List,
    Tag,
    Field,
}

impl CatalogKind {
    fn table(self) -> &'static str {
        match self {
            Self::List => "contact_lists",
            Self::Tag => "contact_tags",
            Self::Field => "custom_fields",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct CatalogEntry {
    pub id: i64,
    pub label: String,
    pub count: u32,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldDefinition {
    pub id: i64,
    pub label: String,
    pub field_key: String,
    pub field_type: String,
}
#[derive(Serialize)]
pub struct Catalog {
    pub lists: Vec<CatalogEntry>,
    pub tags: Vec<CatalogEntry>,
    pub fields: Vec<FieldDefinition>,
}

pub fn catalog(db: &Connection) -> DataResult<Catalog> {
    let entries = |sql| -> DataResult<Vec<CatalogEntry>> {
        Ok(db
            .prepare_cached(sql)?
            .query_map([], |r| {
                Ok(CatalogEntry {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    count: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    };
    let fields = db
        .prepare_cached(
            "SELECT id,label,field_key,field_type FROM custom_fields ORDER BY label_key,id",
        )?
        .query_map([], |r| {
            Ok(FieldDefinition {
                id: r.get(0)?,
                label: r.get(1)?,
                field_key: r.get(2)?,
                field_type: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Catalog {
        lists: entries(
            "SELECT id,label,(SELECT count(*) FROM list_members WHERE list_id=l.id) FROM contact_lists l ORDER BY label_key,id",
        )?,
        tags: entries(
            "SELECT id,label,(SELECT count(*) FROM tag_members WHERE tag_id=t.id) FROM contact_tags t ORDER BY label_key,id",
        )?,
        fields,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogInput {
    pub kind: CatalogKind,
    pub id: Option<i64>,
    pub label: String,
    pub field_type: Option<String>,
}

pub fn catalog_save(db: &Connection, input: CatalogInput) -> DataResult<i64> {
    let label = clean(&input.label, 128)?;
    if label.is_empty() {
        return Err(DataError::InvalidField);
    }
    let key = label.to_lowercase();
    let table = input.kind.table();
    if let Some(id) = input.id {
        if db.execute(
            &format!("UPDATE {table} SET label=?1,label_key=?2 WHERE id=?3"),
            params![label, key, id],
        )? != 1
        {
            return Err(DataError::NotFound);
        }
        return Ok(id);
    }
    let limit = if input.kind == CatalogKind::Field {
        100
    } else {
        1000
    };
    let count: i64 = db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?;
    if count >= limit {
        return Err(DataError::FileLimit);
    }
    if input.kind == CatalogKind::Field {
        let kind = input
            .field_type
            .as_deref()
            .filter(|kind| matches!(*kind, "text" | "number" | "date" | "boolean" | "url"))
            .ok_or(DataError::InvalidField)?;
        Ok(db.query_row(
            "INSERT INTO custom_fields(label,label_key,field_type) VALUES(?1,?2,?3) RETURNING id",
            params![label, key, kind],
            |r| r.get(0),
        )?)
    } else {
        Ok(db.query_row(
            &format!("INSERT INTO {table}(label,label_key) VALUES(?1,?2) RETURNING id"),
            params![label, key],
            |r| r.get(0),
        )?)
    }
}

pub fn catalog_delete(db: &Connection, kind: CatalogKind, id: i64) -> DataResult<()> {
    if db.execute(&format!("DELETE FROM {} WHERE id=?1", kind.table()), [id])? == 1 {
        Ok(())
    } else {
        Err(DataError::NotFound)
    }
}

pub fn assign_one(db: &Connection, id: i64, list: Option<i64>, tags: &[i64]) -> DataResult<bool> {
    let mut listed = false;
    if let Some(list) = list
        && db
            .prepare_cached(
                "INSERT INTO list_members(list_id,contact_id) VALUES(?1,?2) ON CONFLICT DO NOTHING",
            )?
            .execute(params![list, id])?
            != 0
    {
        event(db, id, "list_assigned")?;
        listed = true;
    }
    let mut added = false;
    for tag in tags {
        added |= db
            .prepare_cached(
                "INSERT INTO tag_members(tag_id,contact_id) VALUES(?1,?2) ON CONFLICT DO NOTHING",
            )?
            .execute(params![tag, id])?
            != 0;
    }
    if added {
        event(db, id, "tag_assigned")?;
    }
    Ok(listed || added)
}

pub fn contacts_assign(
    db: &mut Connection,
    ids: Vec<i64>,
    list: Option<i64>,
    tags: Vec<i64>,
) -> DataResult<()> {
    if ids.is_empty() || ids.len() > 100 || tags.len() > 50 || (list.is_none() && tags.is_empty()) {
        return Err(DataError::InvalidInput);
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for id in ids {
        assign_one(&tx, id, list, &tags)?;
    }
    tx.commit()?;
    Ok(())
}

pub fn is_suppressed(db: &Connection, key: &str) -> DataResult<bool> {
    Ok(db
        .prepare_cached("SELECT 1 FROM suppressions WHERE email_key=?1")?
        .query_row([key], |r| r.get::<_, i64>(0))
        .optional()?
        .is_some())
}

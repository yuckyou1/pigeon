mod parse;
pub use parse::{Format, ImportFile, MAX_BYTES, MAX_ROWS, Table, WorkbookOptions};

use crate::contacts::{self, CatalogInput, CatalogKind, DataError, DataResult, Fields, NOW};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

#[derive(Clone, Copy, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Existing {
    #[default]
    Skip,
    FillMissing,
    UpdateSelected,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Plan {
    pub mapping: Vec<String>,
    #[serde(default)]
    pub existing: Existing,
    #[serde(default)]
    pub update_fields: Vec<String>,
    pub list_id: Option<i64>,
    pub new_list: Option<String>,
    #[serde(default)]
    pub tag_ids: Vec<i64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RowStatus {
    Ready,
    MissingEmail,
    InvalidEmail,
    InvalidField,
    Formula,
    DuplicateFile,
    Existing,
    Suppressed,
    Failed,
}

impl RowStatus {
    fn code(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::MissingEmail => "missing_email",
            Self::InvalidEmail => "invalid_email",
            Self::InvalidField => "invalid_field",
            Self::Formula => "formula",
            Self::DuplicateFile => "duplicate_file",
            Self::Existing => "existing",
            Self::Suppressed => "suppressed",
            Self::Failed => "failed",
        }
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub total: usize,
    pub ready: usize,
    pub missing_email: usize,
    pub invalid_email: usize,
    pub invalid_field: usize,
    pub duplicate_file: usize,
    pub existing: usize,
    pub suppressed: usize,
    pub failed: usize,
    pub rows: Vec<PreviewRow>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewRow {
    pub row_number: usize,
    pub email: String,
    pub organization: String,
    pub status: RowStatus,
}

#[derive(Default, Debug, Serialize)]
pub struct Receipt {
    pub id: String,
    pub created: u32,
    pub updated: u32,
    pub duplicates: u32,
    pub invalid: u32,
    pub suppressed: u32,
    pub failed: u32,
}

const FIELDS: &[&str] = &[
    "first_name",
    "last_name",
    "organization",
    "job_title",
    "website",
    "phone",
    "location",
    "notes",
];

fn field<'a>(f: &'a Fields, name: &str) -> Option<&'a String> {
    Some(match name {
        "first_name" => &f.first_name,
        "last_name" => &f.last_name,
        "organization" => &f.organization,
        "job_title" => &f.job_title,
        "website" => &f.website,
        "phone" => &f.phone,
        "location" => &f.location,
        "notes" => &f.notes,
        _ => return None,
    })
}
fn set_field(f: &mut Fields, name: &str, value: String) {
    match name {
        "first_name" => f.first_name = value,
        "last_name" => f.last_name = value,
        "organization" => f.organization = value,
        "job_title" => f.job_title = value,
        "website" => f.website = value,
        "phone" => f.phone = value,
        "location" => f.location = value,
        "notes" => f.notes = value,
        _ => {}
    }
}

struct Candidate {
    email: String,
    key: String,
    fields: Fields,
    values: Vec<(i64, String)>,
}
struct Mapping {
    fields: Vec<Target>,
    updates: HashSet<String>,
}
enum Target {
    Ignore,
    Email,
    Regular(String),
    Custom(i64, String),
}

fn mapping(db: &Connection, table: &Table, plan: &Plan) -> DataResult<Mapping> {
    if plan.mapping.len() != table.headers.len()
        || plan.tag_ids.len() > 50
        || plan.update_fields.len() > 100
        || (plan.list_id.is_some() && plan.new_list.is_some())
    {
        return Err(DataError::InvalidInput);
    }
    let mut fields = Vec::new();
    let mut seen = HashSet::new();
    for key in &plan.mapping {
        if key.is_empty() {
            fields.push(Target::Ignore);
            continue;
        }
        if key.len() > 40 || !seen.insert(key.clone()) {
            return Err(DataError::InvalidInput);
        }
        fields.push(if key == "email" {
            Target::Email
        } else if FIELDS.contains(&key.as_str()) {
            Target::Regular(key.clone())
        } else if let Some(id) = key
            .strip_prefix("custom:")
            .and_then(|value| value.parse::<i64>().ok())
        {
            let kind = db.query_row(
                "SELECT field_type FROM custom_fields WHERE id=?1",
                [id],
                |r| r.get(0),
            )?;
            Target::Custom(id, kind)
        } else {
            return Err(DataError::InvalidField);
        });
    }
    if !seen.contains("email")
        || (plan.existing == Existing::UpdateSelected && plan.update_fields.is_empty())
    {
        return Err(DataError::InvalidInput);
    }
    let updates = plan
        .update_fields
        .iter()
        .map(|name| {
            if name == "email" || !seen.contains(name) {
                Err(DataError::InvalidInput)
            } else {
                Ok(name.clone())
            }
        })
        .collect::<DataResult<_>>()?;
    Ok(Mapping { fields, updates })
}

fn candidate(row: &parse::ImportRow, mapping: &Mapping) -> Result<Candidate, RowStatus> {
    if let Some(status) = row.issue {
        return Err(status);
    }
    let mut email = String::new();
    let mut fields = Fields::default();
    let mut values = Vec::new();
    for (index, target) in mapping.fields.iter().enumerate() {
        let value = row.cells.get(index).map(String::as_str).unwrap_or_default();
        match target {
            Target::Ignore => {}
            Target::Email => email = value.trim().to_owned(),
            Target::Regular(name) => set_field(&mut fields, name, value.to_owned()),
            Target::Custom(id, kind) => values.push((
                *id,
                contacts::typed_value(kind, value).map_err(|_| RowStatus::InvalidField)?,
            )),
        }
    }
    if email.is_empty() {
        return Err(RowStatus::MissingEmail);
    }
    let key = contacts::email_key(&email).map_err(|_| RowStatus::InvalidEmail)?;
    fields.validate().map_err(|_| RowStatus::InvalidField)?;
    Ok(Candidate {
        email,
        key,
        fields,
        values,
    })
}

fn classify(
    db: &Connection,
    candidate: &Candidate,
    seen: &mut HashSet<String>,
) -> DataResult<(RowStatus, Option<i64>)> {
    if !seen.insert(candidate.key.clone()) {
        return Ok((RowStatus::DuplicateFile, None));
    }
    if contacts::is_suppressed(db, &candidate.key)? {
        return Ok((RowStatus::Suppressed, None));
    }
    let existing = db
        .prepare_cached("SELECT id FROM contacts WHERE email_key=?1")?
        .query_row([&candidate.key], |r| r.get(0))
        .optional()?;
    Ok((
        if existing.is_some() {
            RowStatus::Existing
        } else {
            RowStatus::Ready
        },
        existing,
    ))
}

pub fn preview(db: &Connection, table: &Table, plan: &Plan) -> DataResult<Preview> {
    let mapping = mapping(db, table, plan)?;
    let mut result = Preview {
        total: table.rows.len(),
        ..Default::default()
    };
    let mut seen = HashSet::new();
    for row in &table.rows {
        let (status, email, organization) = match candidate(row, &mapping) {
            Ok(candidate) => (
                classify(db, &candidate, &mut seen)?.0,
                candidate.email,
                candidate.fields.organization,
            ),
            Err(status) => (status, String::new(), String::new()),
        };
        match status {
            RowStatus::Ready => result.ready += 1,
            RowStatus::MissingEmail => result.missing_email += 1,
            RowStatus::InvalidEmail => result.invalid_email += 1,
            RowStatus::InvalidField | RowStatus::Formula => result.invalid_field += 1,
            RowStatus::DuplicateFile => result.duplicate_file += 1,
            RowStatus::Existing => result.existing += 1,
            RowStatus::Suppressed => result.suppressed += 1,
            RowStatus::Failed => result.failed += 1,
        }
        if result.rows.len() < 12 {
            result.rows.push(PreviewRow {
                row_number: row.number,
                email,
                organization,
                status,
            });
        }
    }
    Ok(result)
}

fn update_existing(
    db: &Connection,
    id: i64,
    candidate: &Candidate,
    plan: &Plan,
    overwrites: &HashSet<String>,
) -> DataResult<bool> {
    let allowed = |name: &str| plan.existing == Existing::FillMissing || overwrites.contains(name);
    let may_replace =
        |current: &str| plan.existing == Existing::UpdateSelected || current.is_empty();
    let mut changed = false;
    for name in FIELDS {
        let value = field(&candidate.fields, name).expect("known contact field");
        if !value.is_empty() && allowed(name) {
            let current: String = db
                .prepare_cached(&format!("SELECT {name} FROM contacts WHERE id=?1"))?
                .query_row([id], |r| r.get(0))?;
            if may_replace(&current) && value != &current {
                db.prepare_cached(&format!("UPDATE contacts SET {name}=?1 WHERE id=?2"))?
                    .execute(params![value, id])?;
                changed = true;
            }
        }
    }
    for (field, value) in &candidate.values {
        if value.is_empty() || !allowed(&format!("custom:{field}")) {
            continue;
        }
        let current: String = db
            .prepare_cached("SELECT value FROM custom_values WHERE contact_id=?1 AND field_id=?2")?
            .query_row(params![id, field], |r| r.get(0))
            .optional()?
            .unwrap_or_default();
        if may_replace(&current) && current != *value {
            contacts::set_value(db, id, *field, value)?;
            changed = true;
        }
    }
    if changed {
        db.prepare_cached(&format!(
            "UPDATE contacts SET revision=revision+1,updated_at_ms={NOW} WHERE id=?1"
        ))?
        .execute([id])?;
        contacts::event(db, id, "imported")?;
    }
    Ok(changed)
}

#[derive(Default)]
pub struct Progress {
    pub cancelled: AtomicBool,
    pub processed: AtomicUsize,
    pub total: AtomicUsize,
}

pub fn receipt(db: &Connection, id: &str) -> DataResult<Option<Receipt>> {
    Ok(db.query_row("SELECT created,updated,duplicates,invalid,suppressed,failed FROM import_sessions WHERE id=?1",
        [id], |r|Ok(Receipt{id:id.into(),created:r.get(0)?,updated:r.get(1)?,duplicates:r.get(2)?,invalid:r.get(3)?,
            suppressed:r.get(4)?,failed:r.get(5)?})).optional()?)
}

pub fn commit(
    db: &mut Connection,
    id: &str,
    file: &ImportFile,
    table: &Table,
    plan: &Plan,
    progress: &Progress,
) -> DataResult<Receipt> {
    if let Some(existing) = receipt(db, id)? {
        return Ok(existing);
    }
    let mapping = mapping(db, table, plan)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if progress.cancelled.load(Ordering::Relaxed) {
        return Err(DataError::Cancelled);
    }
    let list = if let Some(label) = &plan.new_list {
        Some(contacts::catalog_save(
            &tx,
            CatalogInput {
                kind: CatalogKind::List,
                id: None,
                label: label.clone(),
                field_type: None,
            },
        )?)
    } else {
        plan.list_id
    };
    if let Some(list) = list {
        tx.query_row("SELECT id FROM contact_lists WHERE id=?1", [list], |r| {
            r.get::<_, i64>(0)
        })?;
    }
    let tags = plan
        .tag_ids
        .iter()
        .copied()
        .collect::<HashSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    for tag in &tags {
        tx.query_row("SELECT id FROM contact_tags WHERE id=?1", [tag], |r| {
            r.get::<_, i64>(0)
        })?;
    }
    let mut outcome = Receipt {
        id: id.into(),
        ..Default::default()
    };
    let mut issues = Vec::new();
    let mut seen = HashSet::new();
    progress.total.store(table.rows.len(), Ordering::Relaxed);
    for (index, row) in table.rows.iter().enumerate() {
        if progress.cancelled.load(Ordering::Relaxed) {
            return Err(DataError::Cancelled);
        }
        progress.processed.store(index + 1, Ordering::Relaxed);
        let candidate = match candidate(row, &mapping) {
            Ok(value) => value,
            Err(status) => {
                if status == RowStatus::Failed {
                    outcome.failed += 1;
                } else {
                    outcome.invalid += 1;
                }
                issues.push((row.number, status));
                continue;
            }
        };
        match classify(&tx, &candidate, &mut seen)? {
            (RowStatus::DuplicateFile, _) => {
                outcome.duplicates += 1;
                issues.push((row.number, RowStatus::DuplicateFile));
            }
            (RowStatus::Suppressed, _) => {
                outcome.suppressed += 1;
                issues.push((row.number, RowStatus::Suppressed));
            }
            (RowStatus::Existing, Some(id)) => {
                if plan.existing == Existing::Skip {
                    outcome.duplicates += 1;
                    issues.push((row.number, RowStatus::Existing));
                } else {
                    let changed = update_existing(&tx, id, &candidate, plan, &mapping.updates)?;
                    let assigned = contacts::assign_one(&tx, id, list, &tags)?;
                    if changed || assigned {
                        outcome.updated += 1;
                    } else {
                        outcome.duplicates += 1;
                        issues.push((row.number, RowStatus::Existing));
                    }
                }
            }
            (RowStatus::Ready, _) => {
                let contact = contacts::insert_contact(
                    &tx,
                    &candidate.email,
                    &candidate.key,
                    &candidate.fields,
                )?;
                for (field, value) in candidate.values {
                    contacts::set_value(&tx, contact, field, &value)?;
                }
                contacts::event(&tx, contact, "imported")?;
                contacts::assign_one(&tx, contact, list, &tags)?;
                outcome.created += 1;
            }
            _ => return Err(DataError::Unavailable),
        }
    }
    tx.execute(&format!("INSERT INTO import_sessions(id,file_name,format,created,updated,duplicates,invalid,suppressed,failed,committed_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,{NOW})"),
        params![id,file.name,file.format.name(),outcome.created,outcome.updated,outcome.duplicates,outcome.invalid,outcome.suppressed,outcome.failed])?;
    let mut insert = tx.prepare_cached(
        "INSERT INTO import_issues(session_id,row_number,reason) VALUES(?1,?2,?3)",
    )?;
    for (number, status) in issues {
        insert.execute(params![id, number as u32, status.code()])?;
    }
    drop(insert);
    if progress.cancelled.load(Ordering::Relaxed) {
        return Err(DataError::Cancelled);
    }
    tx.commit()?;
    Ok(outcome)
}

pub fn csv_safe(value: &str) -> String {
    if value.starts_with(['\t', '\r', '\n'])
        || value
            .trim_start_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}')
            .starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
    {
        format!("'{value}")
    } else {
        value.to_owned()
    }
}

pub fn error_report(db: &Connection, id: &str) -> DataResult<Vec<u8>> {
    if receipt(db, id)?.is_none() {
        return Err(DataError::NotFound);
    }
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer
        .write_record(["row", "reason"])
        .map_err(|_| DataError::FileAccess)?;
    let mut query = db.prepare_cached(
        "SELECT row_number,reason FROM import_issues WHERE session_id=?1 ORDER BY row_number",
    )?;
    let issues = query.query_map([id], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, String>(1)?)))?;
    for issue in issues {
        let (row, reason) = issue?;
        writer
            .write_record([row.to_string(), csv_safe(&reason)])
            .map_err(|_| DataError::FileAccess)?;
    }
    writer.into_inner().map_err(|_| DataError::FileAccess)
}

pub fn suggestions(headers: &[String]) -> Vec<String> {
    let mut counts = HashMap::new();
    let keys: Vec<&str> = headers
        .iter()
        .map(|header| {
            let normalized = header.to_lowercase().replace(['_', '-'], " ");
            let value = match normalized
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .as_str()
            {
                "email" | "email address" | "e mail" => "email",
                "first name" | "given name" | "name" | "full name" => "first_name",
                "surname" | "last name" | "family name" => "last_name",
                "organization" | "organisation" | "company" | "school name" | "business" => {
                    "organization"
                }
                "job title" | "title" | "position" => "job_title",
                "website" | "url" => "website",
                "phone" | "telephone" | "mobile" | "phone number" => "phone",
                "address" | "location" | "city" => "location",
                "notes" | "note" => "notes",
                _ => "",
            };
            *counts.entry(value).or_insert(0) += 1;
            value
        })
        .collect();
    keys.into_iter()
        .map(|name| {
            if counts.get(name) == Some(&1) {
                name.to_owned()
            } else {
                String::new()
            }
        })
        .collect()
}

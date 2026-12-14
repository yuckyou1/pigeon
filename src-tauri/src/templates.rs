use std::collections::BTreeSet;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    attachments::{self, Asset, Attachment},
    contacts::{self, DataError, DataResult},
    personalization::{self, Body, Context, Rendered, Source},
};

pub(crate) fn encode<T: Serialize + ?Sized>(value: &T) -> DataResult<String> {
    serde_json::to_string(value).map_err(|_| DataError::InvalidField)
}

pub(crate) fn decode<T: DeserializeOwned>(value: String) -> DataResult<T> {
    serde_json::from_str(&value).map_err(|_| DataError::Unavailable)
}

pub(crate) fn label(value: &str, max: usize, required: bool) -> DataResult<String> {
    let value = value.trim();
    if !personalization::header_valid(value, max) || (required && value.is_empty()) {
        return Err(DataError::InvalidField);
    }
    Ok(value.into())
}

pub(crate) fn tags(input: &[String]) -> DataResult<Vec<String>> {
    if input.len() > 20 {
        return Err(DataError::InvalidField);
    }
    let mut tags = BTreeSet::new();
    for tag in input {
        tags.insert(label(tag, 48, true)?);
    }
    Ok(tags.into_iter().collect())
}

pub(crate) fn known(db: &Connection) -> DataResult<BTreeSet<String>> {
    Ok(personalization::variables(db)?
        .into_iter()
        .map(|v| v.key)
        .collect())
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateDraft {
    pub name: String,
    pub category: String,
    pub tags: Vec<String>,
    pub source: Source,
    pub signature_id: Option<i64>,
    #[serde(default)]
    pub no_signature: bool,
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateSummary {
    pub id: i64,
    pub name: String,
    pub category: String,
    pub tags: Vec<String>,
    pub archived: bool,
    pub revision: i64,
    pub latest_version: Option<i64>,
    pub latest_version_id: Option<i64>,
    pub updated_at_ms: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionSummary {
    pub id: i64,
    pub version: i64,
    pub created_at_ms: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateDetail {
    pub id: i64,
    pub revision: i64,
    pub archived: bool,
    pub draft: TemplateDraft,
    pub versions: Vec<VersionSummary>,
    pub assets: Vec<Asset>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateVersion {
    pub id: i64,
    pub template_id: i64,
    pub version: i64,
    pub source: Source,
    pub signature_id: Option<i64>,
    pub no_signature: bool,
    pub attachments: Vec<Attachment>,
    pub assets: Vec<Asset>,
}

pub fn list(
    db: &Connection,
    search: &str,
    archive: bool,
    offset: u32,
) -> DataResult<Vec<TemplateSummary>> {
    let search = label(search, 128, false)?;
    let mut statement = db.prepare(
        "SELECT t.id,t.name,t.category,t.tags,t.archived,t.revision,v.version,v.id,t.updated_at_ms
         FROM templates t LEFT JOIN template_versions v ON v.id=(
            SELECT id FROM template_versions WHERE template_id=t.id ORDER BY version DESC LIMIT 1)
         WHERE t.archived=?1 AND
            (instr(lower(t.name),lower(?2))>0 OR instr(lower(t.category),lower(?2))>0
             OR instr(lower(t.tags),lower(?2))>0 OR ?2='')
         ORDER BY t.updated_at_ms DESC,t.id DESC LIMIT 100 OFFSET ?3",
    )?;
    let rows = statement.query_map(params![archive, search, offset], |r| {
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
            r.get(6)?,
            r.get(7)?,
            r.get(8)?,
        ))
    })?;
    rows.map(|row| {
        let (
            id,
            name,
            category,
            tags,
            archived,
            revision,
            latest_version,
            latest_version_id,
            updated_at_ms,
        ) = row?;
        Ok(TemplateSummary {
            id,
            name,
            category,
            tags: decode(tags)?,
            archived,
            revision,
            latest_version,
            latest_version_id,
            updated_at_ms,
        })
    })
    .collect()
}

pub fn detail(db: &Connection, id: i64) -> DataResult<TemplateDetail> {
    let (revision, archived, name, category, tags, source, signature_id, no_signature) = db.query_row(
        "SELECT revision,archived,name,category,tags,draft,signature_id,no_signature FROM templates WHERE id=?1",
        [id],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
            ))
        },
    )?;
    let versions = db.prepare("SELECT id,version,created_at_ms FROM template_versions WHERE template_id=?1 ORDER BY version DESC LIMIT 100")?
        .query_map([id], |r| Ok(VersionSummary {id:r.get(0)?,version:r.get(1)?,created_at_ms:r.get(2)?}))?
        .collect::<Result<_,_>>()?;
    let attachments = attachments::references(db, attachments::Owner::TemplateDraft(id))?;
    let assets = attachments::assets(db, &attachments)?;
    Ok(TemplateDetail {
        id,
        revision,
        archived,
        versions,
        assets,
        draft: TemplateDraft {
            name,
            category,
            tags: decode(tags)?,
            source: decode(source)?,
            signature_id,
            no_signature,
            attachments,
        },
    })
}

pub fn version(db: &Connection, id: i64) -> DataResult<TemplateVersion> {
    let (template_id, version, source, signature_id, no_signature) = db.query_row(
        "SELECT template_id,version,source,signature_id,no_signature FROM template_versions WHERE id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;
    let attachments = attachments::references(db, attachments::Owner::TemplateVersion(id))?;
    let assets = attachments::assets(db, &attachments)?;
    Ok(TemplateVersion {
        id,
        template_id,
        version,
        source: decode(source)?,
        signature_id,
        no_signature,
        attachments,
        assets,
    })
}

pub fn save(
    db: &mut Connection,
    id: Option<i64>,
    expected: Option<i64>,
    mut draft: TemplateDraft,
) -> DataResult<TemplateDetail> {
    draft.name = label(&draft.name, 128, true)?;
    draft.category = label(&draft.category, 80, false)?;
    draft.tags = tags(&draft.tags)?;
    if draft.no_signature {
        draft.signature_id = None;
    }
    personalization::compile(&draft.source, None, &known(db)?)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let id = if let Some(id) = id {
        let updated = tx.execute(
            &format!(
                "UPDATE templates SET name=?1,category=?2,tags=?3,draft=?4,signature_id=?5,no_signature=?6,
            revision=revision+1,updated_at_ms={} WHERE id=?7 AND revision=?8 AND archived=0",
                contacts::NOW
            ),
            params![
                draft.name,
                draft.category,
                encode(&draft.tags)?,
                encode(&draft.source)?,
                draft.signature_id,
                draft.no_signature,
                id,
                expected
            ],
        )?;
        if updated != 1 {
            return Err(DataError::Conflict);
        }
        id
    } else {
        tx.execute(
            &format!(
                "INSERT INTO templates(name,category,tags,draft,signature_id,no_signature,updated_at_ms)
            VALUES(?1,?2,?3,?4,?5,?6,{})",
                contacts::NOW
            ),
            params![
                draft.name,
                draft.category,
                encode(&draft.tags)?,
                encode(&draft.source)?,
                draft.signature_id,
                draft.no_signature,
            ],
        )?;
        tx.last_insert_rowid()
    };
    attachments::replace(
        &tx,
        attachments::Owner::TemplateDraft(id),
        &draft.attachments,
    )?;
    let result = detail(&tx, id)?;
    tx.commit()?;
    Ok(result)
}

pub fn create_version(
    db: &mut Connection,
    id: i64,
    expected: i64,
    restore: Option<i64>,
) -> DataResult<TemplateDetail> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut current = detail(&tx, id)?;
    if current.revision != expected || current.archived {
        return Err(DataError::Conflict);
    }
    if let Some(old_id) = restore {
        let old = version(&tx, old_id)?;
        if old.template_id != id {
            return Err(DataError::InvalidInput);
        }
        current.draft.source = old.source;
        current.draft.no_signature = old.no_signature;
        current.draft.signature_id = match old.signature_id {
            Some(signature_id) if signature(&tx, signature_id)?.is_some() => Some(signature_id),
            _ => None,
        };
        current.draft.attachments = old.attachments;
        attachments::replace(
            &tx,
            attachments::Owner::TemplateDraft(id),
            &current.draft.attachments,
        )?;
    }
    let program = personalization::compile(&current.draft.source, None, &known(&tx)?)?;
    if !program.issues.is_empty() || current.draft.source.subject.trim().is_empty() {
        return Err(DataError::InvalidField);
    }
    let revision = current
        .versions
        .first()
        .map_or(1, |version| version.version + 1);
    tx.execute(&format!("INSERT INTO template_versions(template_id,version,source,signature_id,no_signature,renderer_version,created_at_ms)
        VALUES(?1,?2,?3,?4,?5,?6,{})",contacts::NOW),
        params![id,revision,encode(&current.draft.source)?,current.draft.signature_id,current.draft.no_signature,personalization::VERSION])?;
    let version_id = tx.last_insert_rowid();
    attachments::insert(
        &tx,
        attachments::Owner::TemplateVersion(version_id),
        &current.draft.attachments,
    )?;
    tx.execute(
        "UPDATE template_versions SET sealed=1 WHERE id=?1",
        [version_id],
    )?;
    tx.execute(&format!("UPDATE templates SET draft=?1,signature_id=?2,no_signature=?3,revision=revision+1,updated_at_ms={} WHERE id=?4",contacts::NOW),
        params![encode(&current.draft.source)?,current.draft.signature_id,current.draft.no_signature,id])?;
    let result = detail(&tx, id)?;
    tx.commit()?;
    Ok(result)
}

pub fn duplicate(db: &mut Connection, id: i64) -> DataResult<TemplateDetail> {
    let mut draft = detail(db, id)?.draft;
    while draft.name.len() + 7 > 128 {
        draft.name.pop();
    }
    draft.name.push_str(" (copy)");
    save(db, None, None, draft)
}

pub fn archive(db: &Connection, id: i64, expected: i64, archived: bool) -> DataResult<()> {
    if db.execute(
        "UPDATE templates SET archived=?1,revision=revision+1 WHERE id=?2 AND revision=?3",
        params![archived, id, expected],
    )? != 1
    {
        return Err(DataError::Conflict);
    }
    Ok(())
}

pub fn delete(db: &Connection, id: i64, expected: i64) -> DataResult<()> {
    if db.execute(
        "DELETE FROM templates WHERE id=?1 AND revision=?2",
        params![id, expected],
    )? != 1
    {
        return Err(DataError::Conflict);
    }
    Ok(())
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Signature {
    pub id: Option<i64>,
    pub account_id: i64,
    pub revision: Option<i64>,
    pub name: String,
    pub body: Body,
    pub is_default: bool,
}

fn signature_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(i64, i64, i64, String, String, bool)> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
    ))
}

fn signature_view(
    (id, account_id, revision, name, body, is_default): (i64, i64, i64, String, String, bool),
) -> DataResult<Signature> {
    Ok(Signature {
        id: Some(id),
        account_id,
        revision: Some(revision),
        name,
        body: decode(body)?,
        is_default,
    })
}

fn raw_signature(db: &Connection, id: i64) -> DataResult<Option<Signature>> {
    db.query_row(
        "SELECT id,account_id,revision,name,body,is_default FROM signatures WHERE id=?1",
        [id],
        signature_row,
    )
    .optional()?
    .map(signature_view)
    .transpose()
}

pub(crate) fn raw_signatures(db: &Connection) -> DataResult<Vec<Signature>> {
    db.prepare("SELECT id,account_id,revision,name,body,is_default FROM signatures ORDER BY account_id,name,id LIMIT 200")?
        .query_map([],signature_row)?.map(|row| signature_view(row?)).collect()
}

fn resolved(db: &Connection, mut signature: Signature) -> DataResult<Signature> {
    let id = signature.id.ok_or(DataError::Unavailable)?;
    signature.body = crate::signature_studio::resolved_body(db, id, signature.body)?;
    Ok(signature)
}

pub fn signature(db: &Connection, id: i64) -> DataResult<Option<Signature>> {
    raw_signature(db, id)?
        .map(|signature| resolved(db, signature))
        .transpose()
}

pub fn signatures(db: &Connection) -> DataResult<Vec<Signature>> {
    raw_signatures(db)?
        .into_iter()
        .map(|signature| resolved(db, signature))
        .collect()
}

pub fn save_signature(db: &mut Connection, input: Signature) -> DataResult<Signature> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let result = save_signature_record(&tx, input)?;
    tx.commit()?;
    Ok(result)
}

pub(crate) fn save_signature_record(
    tx: &Connection,
    mut input: Signature,
) -> DataResult<Signature> {
    input.name = label(&input.name, 128, true)?;
    personalization::compile(&Source::default(), Some(&input.body), &known(tx)?)?;
    if input.is_default {
        tx.execute("UPDATE signatures SET is_default=0,revision=revision+1 WHERE account_id=?1 AND is_default=1 AND id IS NOT ?2",
            params![input.account_id,input.id])?;
    }
    let body = encode(&input.body)?;
    let id = match input.id {
        Some(id) => {
            if tx.execute(
                "UPDATE signatures SET name=?1,body=?2,is_default=?3,revision=revision+1
                WHERE id=?4 AND account_id=?5 AND revision=?6",
                params![
                    input.name,
                    body,
                    input.is_default,
                    id,
                    input.account_id,
                    input.revision
                ],
            )? != 1
            {
                return Err(DataError::Conflict);
            }
            id
        }
        None => {
            tx.execute(
                "INSERT INTO signatures(account_id,name,body,is_default) VALUES(?1,?2,?3,?4)",
                params![input.account_id, input.name, body, input.is_default],
            )?;
            tx.last_insert_rowid()
        }
    };
    raw_signature(tx, id)?.ok_or(DataError::NotFound)
}

pub fn delete_signature(db: &Connection, id: i64, revision: i64) -> DataResult<()> {
    if db.execute(
        "DELETE FROM signatures WHERE id=?1 AND revision=?2",
        params![id, revision],
    )? != 1
    {
        return Err(DataError::Conflict);
    }
    Ok(())
}

pub fn contact_context(db: &Connection, id: i64, keys: &BTreeSet<String>) -> DataResult<Context> {
    let mut result = db.prepare_cached(
        "SELECT email,first_name,last_name,organization,job_title,website,location,phone FROM contacts WHERE id=?1")?
        .query_row([id], |row| {
            let mut result = Context::new();
            for (index,key) in ["email","first_name","last_name","organization","job_title","website","location","phone"].into_iter().enumerate() {
                if keys.contains(key) { result.insert(key.into(),row.get(index)?); }
            }
            if keys.contains("full_name") {
                let (first, last): (String, String) = (row.get(1)?, row.get(2)?);
                result.insert("full_name".into(), full_name(&first, &last));
            }
            Ok(result)
        })?;
    if keys.iter().any(|key| key.starts_with("cf_")) {
        let mut statement = db.prepare_cached("SELECT f.field_key,v.value FROM custom_values v JOIN custom_fields f ON f.id=v.field_id WHERE v.contact_id=?1")?;
        for row in statement.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))? {
            let (key, value) = row?;
            if keys.contains(&key) {
                result.insert(key, value);
            }
        }
    }
    Ok(result)
}

pub(crate) fn full_name(first: &str, last: &str) -> String {
    [first.trim(), last.trim()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn sender_context(
    db: &Connection,
    id: i64,
    reply_override: Option<&str>,
) -> DataResult<Context> {
    let (name, email, reply): (String, String, String) = db.query_row(
        "SELECT sender_name,sender_email,reply_to FROM email_accounts WHERE id=?1",
        [id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let reply = reply_override
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
        .unwrap_or(reply);
    Ok([
        ("sender_name", name),
        ("sender_email", email),
        (
            "sender_company",
            crate::signature_studio::default_company(db, id)?,
        ),
        ("reply_to", reply),
    ]
    .into_iter()
    .map(|(key, value)| (key.into(), value))
    .collect())
}

pub fn preview(
    db: &Connection,
    source: &Source,
    signature: Option<&Body>,
    contact_id: Option<i64>,
    account_id: Option<i64>,
) -> DataResult<Rendered> {
    let program = personalization::compile(source, signature, &known(db)?)?;
    let mut context = contact_id
        .map(|id| contact_context(db, id, &program.keys))
        .transpose()?
        .unwrap_or_default();
    if let Some(id) = account_id {
        context.extend(sender_context(db, id, None)?);
    }
    Ok(program.render(&context))
}

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::Instant,
};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    CampaignRecord, Counts, Draft, Rate, Recipient, ReplyMode, Schedule, SignatureMode, Timings,
    account_rate, audience, detail,
};
use crate::{
    attachments::{self, Asset, Attachment, Owner},
    contacts::{self, DataError, DataResult},
    personalization::{self, Body, Compiled, Context, Issue, Rendered},
    templates::{self, decode, encode, known},
};

const SNAPSHOT_LIMIT: u64 = 128 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Validation {
    pub digest: String,
    pub validated_at_ms: i64,
    pub ready: bool,
    pub counts: Counts,
    pub errors: Vec<Issue>,
    pub warnings: Vec<Issue>,
    pub recipient_error_counts: BTreeMap<String, u64>,
    pub maximum_message_bytes: u64,
    pub message_limit_bytes: u64,
    #[serde(skip)]
    pub timings: Timings,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sender {
    pub account_id: i64,
    pub account_revision: i64,
    pub email: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub company: String,
    pub reply_to: String,
    pub health: String,
    pub last_verified_at_ms: Option<i64>,
}

impl Sender {
    pub(crate) fn context(&self) -> Context {
        [
            ("sender_email", self.email.clone()),
            ("sender_name", self.name.clone()),
            ("sender_company", self.company.clone()),
            ("reply_to", self.reply_to.clone()),
        ]
        .into_iter()
        .map(|(key, value)| (key.into(), value))
        .collect()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureSnapshot {
    pub id: i64,
    pub revision: i64,
    pub name: String,
    pub body: Body,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Frozen {
    pub draft: Draft,
    pub sender: Option<Sender>,
    pub signature: Option<SignatureSnapshot>,
    pub assets: Vec<Asset>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inline_attachments: Vec<Attachment>,
    pub effective_rate: Rate,
    pub scheduled_start_ms: Option<i64>,
    pub known_variables: BTreeSet<String>,
}

impl Frozen {
    pub fn attachment_references(&self) -> Vec<Attachment> {
        self.draft
            .attachments
            .iter()
            .chain(&self.inline_attachments)
            .cloned()
            .collect()
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prepared {
    pub id: i64,
    pub version: i64,
    pub campaign_id: i64,
    pub draft_revision: i64,
    pub renderer_version: i64,
    pub prepared_at_ms: i64,
    pub frozen: Frozen,
    pub validation: Validation,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagePreview {
    pub sender: Option<Sender>,
    pub signature: Option<String>,
    pub recipient: Recipient,
    pub rendered: Rendered,
    pub assets: Vec<Asset>,
    pub total: usize,
}

struct Plan {
    frozen: Frozen,
    program: Compiled,
    errors: Vec<Issue>,
    warnings: Vec<Issue>,
    limit: u64,
    base_message_bytes: u64,
}

fn sender(
    db: &Connection,
    draft: &Draft,
    errors: &mut Vec<Issue>,
    warnings: &mut Vec<Issue>,
) -> DataResult<Option<Sender>> {
    let Some(id) = draft.content.account_id else {
        errors.push(Issue::new("sender_required"));
        return Ok(None);
    };
    let record = db.query_row(
        "SELECT a.revision,a.sender_email,a.sender_name,a.reply_to,e.health,e.last_verified_at_ms,
         coalesce(e.host<>' ' AND e.host<>'' AND e.username<>'' AND e.port>0 AND e.credential_slot IS NOT NULL,0)
         FROM email_accounts a LEFT JOIN email_endpoints e ON e.account_id=a.id AND e.protocol='smtp' WHERE a.id=?1",
        [id],|r| Ok((Sender {account_id:id,account_revision:r.get(0)?,email:r.get(1)?,name:r.get(2)?,company:String::new(),
            reply_to:r.get(3)?,health:r.get::<_,Option<String>>(4)?.unwrap_or_else(|| "unknown".into()),
            last_verified_at_ms:r.get(5)?},r.get::<_,bool>(6)?)),
    ).optional()?;
    let Some((mut sender, complete)) = record else {
        errors.push(Issue::new("sender_missing"));
        return Ok(None);
    };
    if !complete {
        errors.push(Issue::new("sender_incomplete"));
    }
    if !personalization::header_valid(&sender.email, 254)
        || contacts::email_key(&sender.email).is_err()
        || !personalization::header_valid(&sender.name, 128)
    {
        errors.push(Issue::new("invalid_sender"));
    }
    match draft.content.reply_mode {
        ReplyMode::Inherit => {}
        ReplyMode::None => sender.reply_to.clear(),
        ReplyMode::Override => sender.reply_to.clone_from(&draft.content.reply_to),
    }
    if (draft.content.reply_mode == ReplyMode::Override || !sender.reply_to.is_empty())
        && (!personalization::header_valid(&sender.reply_to, 254)
            || contacts::email_key(&sender.reply_to).is_err())
    {
        errors.push(Issue::new("invalid_reply_to"));
    }
    if sender.health != "verified" || sender.last_verified_at_ms.is_none() {
        warnings.push(Issue::new("sender_unverified"));
    } else {
        warnings.push(Issue::new("sender_verification_historical"));
    }
    Ok(Some(sender))
}

fn signature(
    db: &Connection,
    draft: &Draft,
    sender: Option<&Sender>,
    errors: &mut Vec<Issue>,
) -> DataResult<Option<SignatureSnapshot>> {
    if draft.content.signature_mode == SignatureMode::None {
        return Ok(None);
    }
    let picked = match draft.content.signature_mode {
        SignatureMode::Override => draft.content.signature_id,
        SignatureMode::Inherit => {
            let (id, disabled) = draft
                .template_version_id
                .map(|id| {
                    db.query_row(
                        "SELECT signature_id,no_signature FROM template_versions WHERE id=?1",
                        [id],
                        |row| Ok((row.get(0)?, row.get::<_, bool>(1)?)),
                    )
                })
                .transpose()?
                .unwrap_or((None, false));
            if disabled {
                return Ok(None);
            }
            id
        }
        SignatureMode::None => None,
    };
    let picked = match (picked, sender, draft.content.signature_mode) {
        (Some(id), _, _) => Some(id),
        (None, Some(sender), SignatureMode::Inherit) => db
            .query_row(
                "SELECT id FROM signatures WHERE account_id=?1 AND is_default=1",
                [sender.account_id],
                |row| row.get(0),
            )
            .optional()?,
        _ => None,
    };
    let result = picked
        .map(|id| templates::signature(db, id))
        .transpose()?
        .flatten();
    if let Some(result) = result {
        if sender.is_some_and(|sender| sender.account_id == result.account_id) {
            return Ok(Some(SignatureSnapshot {
                id: result.id.ok_or(DataError::Unavailable)?,
                revision: result.revision.ok_or(DataError::Unavailable)?,
                name: result.name,
                body: result.body,
            }));
        }
        errors.push(Issue::new("signature_account_mismatch"));
    } else if picked.is_some() || draft.content.signature_mode == SignatureMode::Override {
        errors.push(Issue::new("signature_missing"));
    }
    Ok(None)
}

fn clock(value: &str) -> Option<u16> {
    let (h, m) = value.split_once(':')?;
    if h.len() != 2 || m.len() != 2 || !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hour = h.parse::<u16>().ok()?;
    let minute = m.parse::<u16>().ok()?;
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

fn schedule(
    input: &Schedule,
    rate: &Rate,
    errors: &mut Vec<Issue>,
    warnings: &mut Vec<Issue>,
) -> (Rate, Option<i64>) {
    if !input.rate.valid() {
        errors.push(Issue::new("invalid_sending_rate"));
    }
    if input.days.is_empty() || input.days.iter().any(|d| !(1..=7).contains(d)) {
        errors.push(Issue::new("invalid_sending_days"));
    }
    if !matches!((clock(&input.opens),clock(&input.closes)), (Some(opens),Some(closes)) if opens<closes)
    {
        errors.push(Issue::new("invalid_business_hours"));
    }
    if rate.daily < input.rate.daily
        || rate.hourly < input.rate.hourly
        || rate.interval_seconds > input.rate.interval_seconds
    {
        warnings.push(Issue::new("stricter_account_limits"));
    }
    let effective = input.rate.strictest(rate);
    let Ok(tz) = jiff::tz::TimeZoneDatabase::bundled().get(&input.timezone) else {
        errors.push(Issue::new("invalid_timezone"));
        return (effective, None);
    };
    if input.start_local.is_empty() {
        return (effective, None);
    }
    let start = (input.start_local.len() == 16
        && input.start_local.as_bytes().get(10) == Some(&b'T'))
    .then(|| input.start_local.parse::<jiff::civil::DateTime>().ok())
    .flatten()
    .and_then(|datetime| tz.to_ambiguous_timestamp(datetime).unambiguous().ok())
    .map(|timestamp| timestamp.as_millisecond());
    if start.is_none() {
        errors.push(Issue::new("invalid_scheduled_start"));
    }
    (effective, start)
}

fn plan(
    db: &Connection,
    root: &Path,
    record: CampaignRecord,
    verify_files: bool,
) -> DataResult<Plan> {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let mut sender = sender(db, &record.draft, &mut errors, &mut warnings)?;
    let signature = signature(db, &record.draft, sender.as_ref(), &mut errors)?;
    if let Some(sender) = &mut sender {
        sender.company = match &signature {
            Some(signature) => {
                crate::signature_studio::company(db, signature.id)?.unwrap_or_default()
            }
            None => crate::signature_studio::default_company(db, sender.account_id)?,
        };
    }
    let rate = sender
        .as_ref()
        .map(|s| account_rate(db, s.account_id))
        .transpose()?
        .unwrap_or_default();
    let (effective_rate, scheduled_start_ms) = schedule(
        &record.draft.content.schedule,
        &rate,
        &mut errors,
        &mut warnings,
    );
    let limits = attachments::limits(db)?;
    let known = known(db)?;
    let program = personalization::compile(
        &record.draft.content.source,
        signature.as_ref().map(|s| &s.body),
        &known,
    )?;
    let mut assets = record.assets;
    let mut inline_attachments = Vec::new();
    for digest in program.inline_images() {
        if assets.iter().any(|asset| &asset.digest == digest) {
            continue;
        }
        match attachments::asset(db, digest) {
            Ok(asset) => {
                inline_attachments.push(Attachment {
                    digest: digest.clone(),
                    display_name: asset.original_name.clone(),
                });
                assets.push(asset);
            }
            Err(DataError::NotFound) => {} // Report missing references alongside the other preflight issues below.
            Err(error) => return Err(error),
        }
    }
    if assets.len() > attachments::MAX_COUNT {
        errors.push(Issue::new("attachment_limit"));
    }
    for (asset, reference) in assets
        .iter()
        .zip(record.draft.attachments.iter().chain(&inline_attachments))
    {
        if asset.bytes > limits.file_bytes {
            errors.push(Issue::field(
                "attachment_exceeds_limit",
                &reference.display_name,
            ));
        }
        if verify_files
            && !program.inline_images().contains(&asset.digest)
            && attachments::verify(root, asset).is_err()
        {
            errors.push(Issue::field(
                "attachment_unavailable",
                &reference.display_name,
            ));
        }
    }
    errors.extend(attachments::inline_asset_issues(
        verify_files.then_some(root),
        program.inline_images(),
        &assets,
    ));
    errors.extend(program.issues.iter().cloned());
    let base_message_bytes = attachments::estimate("", "", "", &assets);
    Ok(Plan {
        frozen: Frozen {
            draft: record.draft,
            sender,
            signature,
            assets,
            inline_attachments,
            effective_rate,
            scheduled_start_ms,
            known_variables: known,
        },
        program,
        errors,
        warnings,
        limit: limits.message_bytes,
        base_message_bytes,
    })
}

fn render(
    program: &Compiled,
    sender: &Context,
    entry: &mut audience::Entry,
    base_mime: u64,
    limit: u64,
) -> Rendered {
    let mut context = entry.context.clone();
    context.extend(sender.iter().map(|(k, v)| (k.clone(), v.clone())));
    let rendered = program.render(&context);
    let size = base_mime
        + attachments::mime_bytes(rendered.subject.len() as u64)
        + attachments::mime_bytes(rendered.html.len() as u64)
        + attachments::mime_bytes(rendered.plain.len() as u64);
    entry.recipient.estimated_bytes = Some(size);
    entry.recipient.message_issues.clone_from(&rendered.issues);
    if size > limit {
        entry
            .recipient
            .message_issues
            .push(Issue::new("message_too_large"));
    }
    rendered
}

fn hash_record(hash: &mut Sha256, record: &str) {
    hash.update((record.len() as u64).to_le_bytes());
    hash.update(record.as_bytes());
}

fn drive(
    db: &Connection,
    plan: &Plan,
    mut persist: impl FnMut(&Recipient, &str, &str) -> DataResult<()>,
) -> DataResult<Validation> {
    let mut selected = audience::select(db, &plan.frozen.draft.audience)?;
    let mut errors = plan.errors.clone();
    let mut warnings = plan.warnings.clone();
    errors.append(&mut selected.issues);
    if selected.counts.duplicates > 0 {
        warnings.push(Issue::new("duplicate_selections"));
    }
    let sender_vars = plan
        .frozen
        .sender
        .as_ref()
        .map(Sender::context)
        .unwrap_or_default();
    let mut issue_counts = BTreeMap::new();
    let mut maximum = 0;
    let mut snapshot_bytes = 0u64;
    let mut hash = Sha256::new();
    hash_record(
        &mut hash,
        &encode(&(personalization::VERSION, &plan.frozen, plan.limit))?,
    );
    for (position, (contact_id, selections)) in selected.ids.into_iter().enumerate() {
        let eligible_since = Instant::now();
        let excluded = plan
            .frozen
            .draft
            .audience
            .exclusions
            .binary_search(&contact_id)
            .is_ok();
        let mut entry = audience::read(
            db,
            position,
            contact_id,
            selections,
            excluded,
            &plan.frozen.known_variables,
        )?;
        audience::count(&mut selected.counts, &entry.recipient);
        selected.timings.eligibility_ms += eligible_since.elapsed().as_secs_f64() * 1000.0;
        let render_since = Instant::now();
        render(
            &plan.program,
            &sender_vars,
            &mut entry,
            plan.base_message_bytes,
            plan.limit,
        );
        selected.timings.personalization_ms += render_since.elapsed().as_secs_f64() * 1000.0;
        if entry.recipient.eligible {
            maximum = maximum.max(entry.recipient.estimated_bytes.unwrap_or_default());
            for issue in &entry.recipient.message_issues {
                *issue_counts.entry(issue.code.clone()).or_insert(0) += 1;
            }
        }
        let context = encode(&entry.context)?;
        let summary = encode(&entry.recipient)?;
        snapshot_bytes = snapshot_bytes
            .saturating_add((context.len() + summary.len() + entry.email_key.len()) as u64);
        hash_record(&mut hash, &summary);
        hash_record(&mut hash, &entry.email_key);
        hash_record(&mut hash, &context);
        persist(&entry.recipient, &entry.email_key, &context)?;
    }
    if selected.counts.eligible == 0 {
        errors.push(Issue::new("no_eligible_recipients"));
    }
    if selected.counts.suppressed > 0 {
        warnings.push(Issue::new("suppressed_recipients"));
    }
    if selected.counts.invalid > 0 {
        warnings.push(Issue::new("invalid_recipients"));
    }
    if selected.counts.excluded > 0 {
        warnings.push(Issue::new("explicit_exclusions"));
    }
    if snapshot_bytes > SNAPSHOT_LIMIT {
        errors.push(Issue::new("snapshot_limit"));
    }
    if !issue_counts.is_empty() {
        errors.push(Issue::new("recipient_content_errors"));
    }
    hash_record(
        &mut hash,
        &encode(&(&errors, &warnings, &selected.counts, &issue_counts))?,
    );
    Ok(Validation {
        digest: crate::storage::digest_hex(&hash.finalize()),
        validated_at_ms: db.query_row(&format!("SELECT {}", contacts::NOW), [], |r| r.get(0))?,
        ready: errors.is_empty(),
        counts: selected.counts,
        errors,
        warnings,
        recipient_error_counts: issue_counts,
        maximum_message_bytes: maximum,
        message_limit_bytes: plan.limit,
        timings: selected.timings,
    })
}

pub fn validate(
    db: &mut Connection,
    root: &Path,
    id: i64,
    expected: i64,
) -> DataResult<Validation> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let record = detail(&tx, id)?;
    if !record.editable || record.archived || record.revision != expected {
        return Err(DataError::Conflict);
    }
    let plan = plan(&tx, root, record, true)?;
    tx.execute(
        "DELETE FROM campaign_validation_results WHERE campaign_id=?1",
        [id],
    )?;
    tx.execute("INSERT INTO campaign_validation_results(campaign_id,draft_revision,digest,ready,result,validated_at_ms)
        VALUES(?1,?2,?3,0,'{}',0)",params![id,expected,"0".repeat(64)])?;
    let result = {
        let mut insert = tx.prepare_cached("INSERT INTO campaign_validation_recipients(campaign_id,position,result,eligible,has_issues)
            VALUES(?1,?2,?3,?4,?5)")?;
        drive(&tx, &plan, |r, _, _| {
            insert.execute(params![
                id,
                r.position as u32,
                encode(r)?,
                r.eligible,
                !r.message_issues.is_empty() || !r.reasons.is_empty()
            ])?;
            Ok(())
        })?
    };
    tx.execute("UPDATE campaign_validation_results SET digest=?1,ready=?2,result=?3,validated_at_ms=?4 WHERE campaign_id=?5",
        params![result.digest,result.ready,encode(&result)?,result.validated_at_ms,id])?;
    tx.commit()?;
    Ok(result)
}

pub fn validation_page(
    db: &Connection,
    id: i64,
    expected: i64,
    offset: usize,
    issues_only: bool,
) -> DataResult<Vec<Recipient>> {
    let offset = u32::try_from(offset).map_err(|_| DataError::InvalidInput)?;
    db.prepare_cached("SELECT r.result FROM campaign_validation_recipients r JOIN campaign_validation_results v ON v.campaign_id=r.campaign_id
        WHERE r.campaign_id=?1 AND v.draft_revision=?2 AND (?4=0 OR r.has_issues=1)
        ORDER BY r.position LIMIT 50 OFFSET ?3")?
        .query_map(params![id,expected,offset,issues_only],|r| r.get::<_,String>(0))?
        .map(|row| decode(row?)).collect()
}

pub fn finalize(
    db: &mut Connection,
    root: &Path,
    id: i64,
    expected: i64,
    digest: &str,
) -> DataResult<Prepared> {
    if digest.len() != 64 {
        return Err(DataError::InvalidInput);
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(revision) = tx
        .query_row(
            "SELECT id FROM campaign_revisions
        WHERE campaign_id=?1 AND draft_revision=?2 AND digest=?3 AND sealed=1",
            params![id, expected, digest],
            |r| r.get(0),
        )
        .optional()?
    {
        return prepared(&tx, id, revision);
    }
    let record = detail(&tx, id)?;
    if record.revision != expected || record.archived || !record.editable {
        return Err(DataError::Conflict);
    }
    let previous = record
        .validation
        .as_ref()
        .filter(|v| v.ready && v.digest == digest)
        .ok_or(DataError::PreviewRequired)?
        .clone();
    let plan = plan(&tx, root, record, true)?;
    let now = contacts::NOW;
    tx.execute(
        &format!(
            "INSERT INTO campaign_revisions(campaign_id,version,draft_revision,template_version_id,
        renderer_version,digest,frozen,validation,validated_at_ms,prepared_at_ms)
        VALUES(?1,(SELECT coalesce(max(version),0)+1 FROM campaign_revisions WHERE campaign_id=?1),
        ?2,?3,?4,?5,?6,?7,?8,{now})"
        ),
        params![
            id,
            expected,
            plan.frozen.draft.template_version_id,
            personalization::VERSION,
            digest,
            encode(&plan.frozen)?,
            encode(&previous)?,
            previous.validated_at_ms
        ],
    )?;
    let revision = tx.last_insert_rowid();
    attachments::insert(
        &tx,
        Owner::CampaignRevision(revision),
        &plan.frozen.attachment_references(),
    )?;
    let result = {
        let mut insert = tx.prepare_cached("INSERT INTO campaign_recipients(revision_id,position,email_key,eligible,summary,render_context)
            VALUES(?1,?2,?3,?4,?5,?6)")?;
        drive(&tx, &plan, |r, email_key, context| {
            insert.execute(params![
                revision,
                r.position as u32,
                email_key,
                r.eligible,
                encode(r)?,
                context
            ])?;
            Ok(())
        })?
    };
    if !result.ready || result.digest != digest {
        return Err(DataError::PreviewRequired);
    }
    tx.execute(
        "UPDATE campaign_revisions SET validation=?1,validated_at_ms=?2,sealed=1 WHERE id=?3",
        params![encode(&result)?, result.validated_at_ms, revision],
    )?;
    tx.execute(
        &format!("UPDATE campaigns SET editable=0,step=6,updated_at_ms={now} WHERE id=?1"),
        [id],
    )?;
    tx.execute(
        "DELETE FROM campaign_validation_results WHERE campaign_id=?1",
        [id],
    )?;
    let result = prepared(&tx, id, revision)?;
    crate::delivery::record_preparation(&tx, result.prepared_at_ms, id)?;
    tx.commit()?;
    Ok(result)
}

pub fn prepared(db: &Connection, id: i64, revision: i64) -> DataResult<Prepared> {
    let (version, draft_revision, renderer_version, digest, frozen, validation, prepared_at_ms) =
        db.query_row(
            "SELECT version,draft_revision,renderer_version,digest,frozen,validation,prepared_at_ms
        FROM campaign_revisions WHERE id=?1 AND campaign_id=?2 AND sealed=1",
            params![revision, id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get::<_, String>(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )?;
    let frozen: Frozen = decode(frozen)?;
    let validation: Validation = decode(validation)?;
    if !personalization::supported_version(renderer_version)
        || digest != validation.digest
        || attachments::references(db, Owner::CampaignRevision(revision))?
            != frozen.attachment_references()
    {
        return Err(DataError::Unavailable);
    }
    Ok(Prepared {
        id: revision,
        version,
        campaign_id: id,
        draft_revision,
        renderer_version,
        prepared_at_ms,
        frozen,
        validation,
    })
}

pub fn preview(
    db: &Connection,
    root: &Path,
    id: i64,
    position: usize,
    revision: Option<i64>,
) -> DataResult<MessagePreview> {
    if position >= audience::MAX_RECIPIENTS {
        return Err(DataError::InvalidInput);
    }
    if let Some(revision) = revision {
        let record = prepared(db, id, revision)?;
        let (summary,context) = db.query_row("SELECT summary,render_context FROM campaign_recipients WHERE revision_id=?1 AND position=?2",
            params![revision,position as u32],|r| Ok((r.get(0)?,r.get(1)?)))?;
        let mut context: Context = decode(context)?;
        let Frozen {
            draft,
            sender,
            signature,
            assets,
            known_variables,
            ..
        } = record.frozen;
        let compiler = personalization::compile_at_version(
            &draft.content.source,
            signature.as_ref().map(|s| &s.body),
            &known_variables,
            record.renderer_version,
        )?;
        if let Some(sender) = &sender {
            context.extend(sender.context());
        }
        return Ok(MessagePreview {
            sender,
            signature: signature.map(|s| s.name),
            recipient: decode(summary)?,
            rendered: compiler.render(&context),
            assets,
            total: record.validation.counts.unique,
        });
    }
    let record = detail(db, id)?;
    let saved_count = record.validation.as_ref().map(|v| v.counts.unique);
    let saved = match saved_count {
        Some(count) if position < count => {
            validation_page(db, id, record.revision, position, false)?
                .into_iter()
                .next()
        }
        _ => None,
    };
    let plan = plan(db, root, record, false)?;
    let audience = &plan.frozen.draft.audience;
    let (id, selections, total) = if let (Some(recipient), Some(count)) = (saved, saved_count) {
        (recipient.contact_id, recipient.selections, count)
    } else {
        let select = audience::select(db, audience)?;
        let total = select.ids.len();
        let (id, selections) = select
            .ids
            .into_iter()
            .nth(position)
            .ok_or(DataError::NotFound)?;
        (id, selections, total)
    };
    let mut entry = audience::read(
        db,
        position,
        id,
        selections,
        audience.exclusions.binary_search(&id).is_ok(),
        &plan.program.keys,
    )?;
    let sender_vars = plan
        .frozen
        .sender
        .as_ref()
        .map(Sender::context)
        .unwrap_or_default();
    let rendered = render(
        &plan.program,
        &sender_vars,
        &mut entry,
        plan.base_message_bytes,
        plan.limit,
    );
    Ok(MessagePreview {
        sender: plan.frozen.sender,
        signature: plan.frozen.signature.map(|s| s.name),
        recipient: entry.recipient,
        rendered,
        assets: plan.frozen.assets,
        total,
    })
}

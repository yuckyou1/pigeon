use std::path::Path;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    attachments::{self, Asset, Attachment},
    campaigns::{self, Prepared, SignatureMode},
    contacts::{DataError, DataResult, clean},
    personalization::{self, Body, Compiled, Context, Rendered, Source},
    storage::digest_hex,
    templates::{self, decode, encode},
};

mod lifecycle;
pub use lifecycle::*;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DelayUnit {
    Calendar,
    Business,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Step {
    pub template_version_id: i64,
    pub days: u16,
    pub unit: DelayUnit,
    pub use_attachments: bool,
    #[serde(default, skip_serializing_if = "inherits_signature")]
    pub signature_mode: SignatureMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature_id: Option<i64>,
}

fn inherits_signature(mode: &SignatureMode) -> bool {
    *mode == SignatureMode::Inherit
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Draft {
    pub name: String,
    pub description: String,
    pub opt_out_instruction: String,
    pub steps: Vec<Step>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Definition {
    pub id: i64,
    pub revision: i64,
    pub archived: bool,
    pub draft: Draft,
    pub versions: Vec<Version>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    pub id: i64,
    pub version: i64,
    pub created_ms: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: i64,
    pub name: String,
    pub archived: bool,
    pub revision: i64,
    pub latest_version: Option<i64>,
    pub version: Option<i64>,
    pub enrolled: u32,
    pub active: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Snapshot {
    step: Step,
    source: Source,
    attachment_refs: Vec<Attachment>,
    assets: Vec<Asset>,
    opt_out: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    signature: Option<StepSignature>,
    #[serde(
        default = "legacy_renderer",
        skip_serializing_if = "is_legacy_renderer"
    )]
    renderer_version: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
enum StepSignature {
    None,
    Frozen {
        account_id: i64,
        company: Option<String>,
        body: Body,
    },
}

fn legacy_renderer() -> i64 {
    1
}
fn is_legacy_renderer(version: &i64) -> bool {
    *version == legacy_renderer()
}

pub fn list(db: &Connection, archive: bool, before: Option<i64>) -> DataResult<Vec<Summary>> {
    Ok(db.prepare_cached(
        "SELECT d.id,d.name,d.archived,d.revision,v.id,v.version,
            (SELECT count(*) FROM sequence_enrollments e JOIN sequence_runs r ON r.execution_id=e.execution_id
             JOIN sequence_versions sv ON sv.id=r.version_id WHERE sv.sequence_id=d.id),
            (SELECT count(*) FROM sequence_enrollments e JOIN sequence_runs r ON r.execution_id=e.execution_id
             JOIN sequence_versions sv ON sv.id=r.version_id WHERE sv.sequence_id=d.id
             AND e.state IN ('pending_initial','active','waiting','follow_up_due','paused','review_required'))
         FROM sequence_definitions d LEFT JOIN sequence_versions v ON v.id=(
            SELECT id FROM sequence_versions WHERE sequence_id=d.id ORDER BY version DESC LIMIT 1)
         WHERE d.archived=?1 AND d.id<?2 ORDER BY d.id DESC LIMIT 51",
    )?.query_map(params![archive, before.unwrap_or(i64::MAX)], |r| Ok(Summary {
        id: r.get(0)?, name: r.get(1)?, archived: r.get(2)?, revision: r.get(3)?,
        latest_version: r.get(4)?, version: r.get(5)?, enrolled: r.get(6)?, active: r.get(7)?,
    }))?.collect::<Result<Vec<_>, _>>()?)
}

pub fn detail(db: &Connection, id: i64) -> DataResult<Definition> {
    let (revision, archived, draft) = db
        .query_row(
            "SELECT revision,archived,draft FROM sequence_definitions WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?)),
        )
        .optional()?
        .ok_or(DataError::NotFound)?;
    let versions = db.prepare_cached(
        "SELECT id,version,created_ms FROM sequence_versions WHERE sequence_id=?1 ORDER BY version DESC LIMIT 50",
    )?.query_map([id], |row| Ok(Version { id: row.get(0)?, version: row.get(1)?, created_ms: row.get(2)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Definition {
        id,
        revision,
        archived,
        draft: decode(draft)?,
        versions,
    })
}

fn normalize(mut draft: Draft) -> DataResult<Draft> {
    draft.name = clean(&draft.name, 100)?;
    draft.description = clean(&draft.description, 512)?;
    draft.opt_out_instruction = clean(&draft.opt_out_instruction, 260)?;
    if draft.name.is_empty()
        || draft.steps.len() > 3
        || draft.steps.iter().any(|step| {
            !(1..=30).contains(&step.days)
                || step.template_version_id <= 0
                || (step.signature_mode == SignatureMode::Override && step.signature_id.is_none())
        })
    {
        return Err(DataError::InvalidInput);
    }
    Ok(draft)
}

pub fn save(
    db: &mut Connection,
    id: Option<i64>,
    expected: Option<i64>,
    draft: Draft,
    now: i64,
) -> DataResult<Definition> {
    let draft = normalize(draft)?;
    let json = encode(&draft)?;
    let id = match (id, expected) {
        (None, None) => db.query_row(
            "INSERT INTO sequence_definitions(name,draft,updated_ms) VALUES(?1,?2,?3) RETURNING id",
            params![draft.name, json, now],
            |r| r.get(0),
        )?,
        (Some(id), Some(expected)) => {
            if db.execute(
                "UPDATE sequence_definitions SET revision=revision+1,name=?3,draft=?4,updated_ms=?5
                 WHERE id=?1 AND revision=?2 AND archived=0",
                params![id, expected, draft.name, json, now],
            )? != 1
            {
                return Err(DataError::Conflict);
            }
            id
        }
        _ => return Err(DataError::InvalidInput),
    };
    detail(db, id)
}

pub fn archive(
    db: &Connection,
    id: i64,
    expected: i64,
    archived: bool,
    now: i64,
) -> DataResult<()> {
    if db.execute(
        "UPDATE sequence_definitions SET archived=?3,revision=revision+1,updated_ms=?4 WHERE id=?1 AND revision=?2",
        params![id, expected, archived, now],
    )? != 1 { return Err(DataError::Conflict); }
    Ok(())
}

fn snapshots(db: &Connection, draft: &Draft) -> DataResult<Vec<Snapshot>> {
    draft
        .steps
        .iter()
        .map(|step| {
            let version = templates::version(db, step.template_version_id)?;
            let signature = match step.signature_mode {
                SignatureMode::None => Some(StepSignature::None),
                SignatureMode::Inherit if version.no_signature => Some(StepSignature::None),
                mode => {
                    let id = if mode == SignatureMode::Override {
                        step.signature_id
                    } else {
                        version.signature_id
                    };
                    id.map(|id| {
                        let signature = templates::signature(db, id)?.ok_or(DataError::NotFound)?;
                        Ok::<_, DataError>(StepSignature::Frozen {
                            account_id: signature.account_id,
                            company: crate::signature_studio::company(db, id)?,
                            body: signature.body,
                        })
                    })
                    .transpose()?
                }
            };
            let mut attachment_refs = if step.use_attachments {
                version.attachments
            } else {
                Vec::new()
            };
            let mut assets = if step.use_attachments {
                version.assets
            } else {
                Vec::new()
            };
            let body = signature.as_ref().and_then(|signature| match signature {
                StepSignature::Frozen { body, .. } => Some(body),
                StepSignature::None => None,
            });
            let program = personalization::compile(&version.source, body, &templates::known(db)?)?;
            for digest in program.inline_images() {
                if assets.iter().any(|asset| &asset.digest == digest) {
                    continue;
                }
                let asset = attachments::asset(db, digest)?;
                attachment_refs.push(Attachment {
                    digest: digest.clone(),
                    display_name: asset.original_name.clone(),
                });
                assets.push(asset);
            }
            if assets.len() > attachments::MAX_COUNT
                || !program.issues.is_empty()
                || !attachments::inline_asset_issues(None, program.inline_images(), &assets)
                    .is_empty()
            {
                return Err(DataError::InvalidField);
            }
            Ok(Snapshot {
                step: step.clone(),
                source: version.source,
                attachment_refs,
                assets,
                opt_out: draft.opt_out_instruction.clone(),
                signature,
                renderer_version: personalization::VERSION,
            })
        })
        .collect()
}

pub fn publish(
    db: &mut Connection,
    root: &Path,
    id: i64,
    expected: i64,
    now: i64,
) -> DataResult<i64> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let entry = detail(&tx, id)?;
    if entry.revision != expected || entry.archived {
        return Err(DataError::Conflict);
    }
    if let Some(existing) = tx
        .query_row(
            "SELECT id FROM sequence_versions WHERE sequence_id=?1 AND draft_revision=?2",
            params![id, expected],
            |r| r.get(0),
        )
        .optional()?
    {
        return Ok(existing);
    }
    let steps = snapshots(&tx, &entry.draft)?;
    for step in &steps {
        for asset in &step.assets {
            attachments::verify(root, asset)?;
        }
    }
    let version = tx.query_row(
        "INSERT INTO sequence_versions(sequence_id,version,draft_revision,definition,created_ms)
         VALUES(?1,(SELECT coalesce(max(version),0)+1 FROM sequence_versions WHERE sequence_id=?1),?2,?3,?4) RETURNING id",
        params![id, expected, encode(&entry.draft)?, now], |r| r.get::<_, i64>(0),
    )?;
    for (ordinal, step) in steps.iter().enumerate() {
        tx.execute(
            "INSERT INTO sequence_step_snapshots(version_id,ordinal,template_version_id,snapshot) VALUES(?1,?2,?3,?4)",
            params![version, ordinal as u16 + 1, step.step.template_version_id, encode(step)?],
        )?;
        for asset in &step.assets {
            tx.execute(
                "INSERT INTO sequence_step_assets(version_id,ordinal,digest) VALUES(?1,?2,?3)",
                params![version, ordinal as u16 + 1, asset.digest],
            )?;
        }
    }
    tx.commit()?;
    Ok(version)
}

fn read_snapshots(db: &Connection, version: i64) -> DataResult<Vec<Snapshot>> {
    db.prepare_cached(
        "SELECT snapshot FROM sequence_step_snapshots WHERE version_id=?1 ORDER BY ordinal",
    )?
    .query_map([version], |r| r.get::<_, String>(0))?
    .map(|row| decode(row?))
    .collect()
}

fn step(db: &Connection, version: i64, ordinal: u16) -> DataResult<Option<Snapshot>> {
    db.query_row(
        "SELECT snapshot FROM sequence_step_snapshots WHERE version_id=?1 AND ordinal=?2",
        params![version, ordinal],
        |row| row.get::<_, String>(0),
    )
    .optional()?
    .map(decode)
    .transpose()
}

fn compiler(prepared: &Prepared, step: &Snapshot) -> DataResult<Compiled> {
    let body = match &step.signature {
        Some(StepSignature::None) => None,
        Some(StepSignature::Frozen {
            account_id, body, ..
        }) => {
            if prepared
                .frozen
                .sender
                .as_ref()
                .map(|sender| sender.account_id)
                != Some(*account_id)
            {
                return Err(DataError::InvalidField);
            }
            Some(body)
        }
        None => prepared.frozen.signature.as_ref().map(|s| &s.body),
    };
    personalization::compile_at_version(
        &step.source,
        body,
        &prepared.frozen.known_variables,
        step.renderer_version.max(prepared.renderer_version),
    )
}

fn initial_compiler(prepared: &Prepared) -> DataResult<Compiled> {
    personalization::compile_at_version(
        &prepared.frozen.draft.content.source,
        prepared.frozen.signature.as_ref().map(|s| &s.body),
        &prepared.frozen.known_variables,
        prepared.renderer_version,
    )
}

fn step_assets(
    prepared: &Prepared,
    step: &Snapshot,
    program: &Compiled,
) -> DataResult<(Vec<Attachment>, Vec<Asset>)> {
    let mut refs = step.attachment_refs.clone();
    let mut assets = step.assets.clone();
    for digest in program.inline_images() {
        if assets.iter().any(|asset| &asset.digest == digest) {
            continue;
        }
        let asset = prepared
            .frozen
            .assets
            .iter()
            .find(|asset| &asset.digest == digest)
            .ok_or(DataError::InvalidField)?;
        refs.push(Attachment {
            digest: digest.clone(),
            display_name: asset.original_name.clone(),
        });
        assets.push(asset.clone());
    }
    if assets.len() > attachments::MAX_COUNT
        || !attachments::inline_asset_issues(None, program.inline_images(), &assets).is_empty()
    {
        return Err(DataError::InvalidField);
    }
    Ok((refs, assets))
}

fn context(prepared: &Prepared, input: String) -> DataResult<Context> {
    let mut values: Context = decode(input)?;
    let sender = prepared
        .frozen
        .sender
        .as_ref()
        .ok_or(DataError::InvalidField)?;
    values.extend(sender.context());
    Ok(values)
}

fn render(program: &Compiled, initial: &Compiled, step: &Snapshot, values: &Context) -> Rendered {
    let mut content = if let Some(StepSignature::Frozen {
        company: Some(company),
        ..
    }) = &step.signature
    {
        let mut step_values = values.clone();
        step_values.insert("sender_company".into(), company.clone());
        program.render(&step_values)
    } else {
        program.render(values)
    };
    let subject = initial.render(values).subject;
    content.subject = if subject
        .get(..3)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("re:"))
    {
        subject
    } else {
        format!("Re: {subject}")
    };
    if !step.opt_out.is_empty() {
        content.plain.push_str("\n\n");
        content.plain.push_str(&step.opt_out);
        if !content.html.is_empty() || is_legacy_renderer(&program.renderer_version()) {
            content.html.push_str("<p>");
            for ch in step.opt_out.chars() {
                match ch {
                    '&' => content.html.push_str("&amp;"),
                    '<' => content.html.push_str("&lt;"),
                    '>' => content.html.push_str("&gt;"),
                    _ => content.html.push(ch),
                }
            }
            content.html.push_str("</p>");
        }
    }
    content
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JourneyStep {
    pub ordinal: usize,
    pub days: u16,
    pub unit: DelayUnit,
    pub content: Rendered,
    pub attachments: Vec<Attachment>,
}

pub fn journey(
    db: &Connection,
    campaign: i64,
    revision: i64,
    position: u32,
    draft: Draft,
) -> DataResult<Vec<JourneyStep>> {
    let prepared = campaigns::prepared(db, campaign, revision)?;
    let draft = normalize(draft)?;
    let values = context(
        &prepared,
        db.query_row(
            "SELECT render_context FROM campaign_recipients WHERE revision_id=?1 AND position=?2",
            params![revision, position],
            |r| r.get(0),
        )?,
    )?;
    let initial = initial_compiler(&prepared)?;
    let mut output = vec![JourneyStep {
        ordinal: 0,
        days: 0,
        unit: DelayUnit::Calendar,
        content: initial.render(&values),
        attachments: prepared.frozen.attachment_references(),
    }];
    for (index, step) in snapshots(db, &draft)?.into_iter().enumerate() {
        let program = compiler(&prepared, &step)?;
        let content = render(&program, &initial, &step, &values);
        let (attachments, _) = step_assets(&prepared, &step, &program)?;
        output.push(JourneyStep {
            ordinal: index + 1,
            days: step.step.days,
            unit: step.step.unit,
            content,
            attachments,
        });
    }
    Ok(output)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub name: String,
    pub version: i64,
    pub version_id: i64,
    pub steps: Vec<Step>,
    pub digest: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Approval {
    pub version_id: i64,
    pub digest: String,
    pub confirmed: bool,
}

pub fn review(
    db: &Connection,
    root: &Path,
    campaign: i64,
    revision: i64,
    version_id: i64,
) -> DataResult<Review> {
    let prepared = campaigns::prepared(db, campaign, revision)?;
    let (version, definition): (i64, String) = db.query_row(
        "SELECT v.version,v.definition FROM sequence_versions v JOIN sequence_definitions d ON d.id=v.sequence_id
         WHERE v.id=?1 AND d.archived=0", [version_id], |r| Ok((r.get(0)?, r.get(1)?)),
    ).optional()?.ok_or(DataError::NotFound)?;
    let draft: Draft = decode(definition)?;
    let snapshots = read_snapshots(db, version_id)?;
    if snapshots.is_empty() {
        return Err(DataError::InvalidField);
    }
    let initial = initial_compiler(&prepared)?;
    let programs = snapshots
        .iter()
        .map(|step| compiler(&prepared, step))
        .collect::<DataResult<Vec<_>>>()?;
    let step_assets = snapshots
        .iter()
        .zip(&programs)
        .map(|(step, program)| {
            let (_, assets) = step_assets(&prepared, step, program)?;
            for asset in assets
                .iter()
                .filter(|asset| !program.inline_images().contains(&asset.digest))
            {
                attachments::verify(root, asset)?;
            }
            if !attachments::inline_asset_issues(Some(root), program.inline_images(), &assets)
                .is_empty()
            {
                return Err(DataError::InvalidField);
            }
            Ok(assets)
        })
        .collect::<DataResult<Vec<_>>>()?;
    let message_limit = attachments::limits(db)?.message_bytes;
    let mut statement = db.prepare_cached(
        "SELECT r.render_context FROM campaign_recipients r WHERE r.revision_id=?1 AND r.eligible=1
         AND NOT EXISTS(SELECT 1 FROM suppressions s WHERE s.email_key=r.email_key) ORDER BY r.position",
    )?;
    for row in statement.query_map([revision], |r| r.get::<_, String>(0))? {
        let values = context(&prepared, row?)?;
        for ((program, step), assets) in programs.iter().zip(&snapshots).zip(&step_assets) {
            let rendered = render(program, &initial, step, &values);
            if !rendered.issues.is_empty()
                || rendered.subject.len() > 500
                || attachments::estimate(&rendered.subject, &rendered.html, &rendered.plain, assets)
                    > message_limit
            {
                return Err(DataError::PreviewRequired);
            }
        }
    }
    let digest = digest_hex(&Sha256::digest(encode(&(
        campaign,
        revision,
        &prepared.validation.digest,
        version_id,
        &snapshots,
    ))?));
    Ok(Review {
        name: draft.name,
        version,
        version_id,
        steps: draft.steps,
        digest,
    })
}

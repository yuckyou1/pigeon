mod audience;
mod preflight;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::{
    attachments::{self, Asset, Attachment, Owner},
    contacts::{self, DataError, DataResult},
    personalization::{self, Source},
    templates::{decode, encode, known, label, tags},
};

pub use audience::{Audience, AudiencePage, Counts, Recipient, Timings, page as audience_page};
pub use preflight::{
    MessagePreview, Prepared, Validation, finalize, prepared, preview, validate, validation_page,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rate {
    pub daily: u16,
    pub hourly: u16,
    pub interval_seconds: u32,
}

impl Default for Rate {
    fn default() -> Self {
        Self {
            daily: 30,
            hourly: 10,
            interval_seconds: 60,
        }
    }
}

impl Rate {
    fn valid(&self) -> bool {
        (1..=1000).contains(&self.daily)
            && (1..=self.daily).contains(&self.hourly)
            && (15..=86400).contains(&self.interval_seconds)
    }

    fn strictest(&self, other: &Self) -> Self {
        Self {
            daily: self.daily.min(other.daily),
            hourly: self.hourly.min(other.hourly),
            interval_seconds: self.interval_seconds.max(other.interval_seconds),
        }
    }
}

pub fn account_rate(db: &Connection, account_id: i64) -> DataResult<Rate> {
    Ok(db.query_row(
        "SELECT daily,hourly,interval_seconds FROM account_preparation_limits WHERE account_id=?1",
        [account_id], |r| Ok(Rate {daily:r.get(0)?,hourly:r.get(1)?,interval_seconds:r.get(2)?}),
    ).optional()?.unwrap_or_default())
}

pub fn set_account_rate(db: &Connection, id: i64, input: Rate) -> DataResult<Rate> {
    if !input.valid() {
        return Err(DataError::InvalidField);
    }
    db.execute(
        "INSERT INTO account_preparation_limits(account_id,daily,hourly,interval_seconds)
        VALUES(?1,?2,?3,?4) ON CONFLICT(account_id) DO UPDATE SET daily=excluded.daily,
        hourly=excluded.hourly,interval_seconds=excluded.interval_seconds",
        params![id, input.daily, input.hourly, input.interval_seconds],
    )?;
    Ok(input)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub rate: Rate,
    pub days: Vec<u8>,
    pub opens: String,
    pub closes: String,
    pub timezone: String,
    pub start_local: String,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            rate: Rate::default(),
            days: vec![1, 2, 3, 4, 5],
            opens: "09:00".into(),
            closes: "17:00".into(),
            timezone: "UTC".into(),
            start_local: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SignatureMode {
    #[default]
    Inherit,
    None,
    Override,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplyMode {
    #[default]
    Inherit,
    None,
    Override,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Content {
    pub description: String,
    pub tags: Vec<String>,
    pub account_id: Option<i64>,
    pub reply_mode: ReplyMode,
    pub reply_to: String,
    pub source: Source,
    pub signature_mode: SignatureMode,
    pub signature_id: Option<i64>,
    pub schedule: Schedule,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub name: String,
    pub step: u8,
    pub template_version_id: Option<i64>,
    pub content: Content,
    pub audience: Audience,
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignRecord {
    pub id: i64,
    pub revision: i64,
    pub editable: bool,
    pub archived: bool,
    pub draft: Draft,
    pub assets: Vec<Asset>,
    pub revisions: Vec<RevisionSummary>,
    pub validation: Option<Validation>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RevisionSummary {
    pub id: i64,
    pub version: i64,
    pub prepared_at_ms: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignSummary {
    pub id: i64,
    pub name: String,
    pub step: u8,
    pub revision: i64,
    pub state: String,
    pub updated_at_ms: i64,
    pub prepared_count: u32,
}

pub fn list(
    db: &Connection,
    search: &str,
    archive: bool,
    offset: u32,
) -> DataResult<Vec<CampaignSummary>> {
    let search = label(search, 128, false)?;
    Ok(db.prepare(
        "SELECT c.id,c.name,c.step,c.revision,c.updated_at_ms,
        CASE WHEN c.archived=1 THEN 'Archived' WHEN c.editable=0 THEN 'Prepared'
            WHEN v.ready=1 THEN 'Ready for preparation' WHEN v.ready=0 THEN 'Needs attention' ELSE 'Draft' END,
        (SELECT count(*) FROM campaign_revisions r WHERE r.campaign_id=c.id)
        FROM campaigns c LEFT JOIN campaign_validation_results v ON v.campaign_id=c.id AND v.draft_revision=c.revision
        WHERE c.archived=?1 AND (?2='' OR instr(lower(c.name),lower(?2))>0
            OR instr(lower(json_extract(c.body,'$.tags')),lower(?2))>0)
        ORDER BY c.updated_at_ms DESC,c.id DESC LIMIT 100 OFFSET ?3",
    )?.query_map(params![archive,search,offset],|r| Ok(CampaignSummary {
        id:r.get(0)?,name:r.get(1)?,step:r.get(2)?,revision:r.get(3)?,updated_at_ms:r.get(4)?,
        state:r.get(5)?,prepared_count:r.get(6)?,
    }))?.collect::<Result<_,_>>()?)
}

pub fn detail(db: &Connection, id: i64) -> DataResult<CampaignRecord> {
    let (revision,editable,archived,name,step,body,template_version_id,selection) = db.query_row(
        "SELECT c.revision,c.editable,c.archived,c.name,c.step,c.body,c.template_version_id,a.selection
         FROM campaigns c JOIN campaign_audiences a ON a.campaign_id=c.id WHERE c.id=?1",
        [id],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?)),
    )?;
    let revisions = db.prepare_cached("SELECT id,version,prepared_at_ms FROM campaign_revisions WHERE campaign_id=?1 AND sealed=1 ORDER BY version DESC LIMIT 100")?
        .query_map([id],|r| Ok(RevisionSummary {id:r.get(0)?,version:r.get(1)?,prepared_at_ms:r.get(2)?}))?
        .collect::<Result<_,_>>()?;
    let validation = db.query_row("SELECT result FROM campaign_validation_results WHERE campaign_id=?1 AND draft_revision=?2",
        params![id,revision],|r| r.get(0)).optional()?.map(decode).transpose()?;
    let attachments = attachments::references(db, Owner::CampaignDraft(id))?;
    let assets = attachments::assets(db, &attachments)?;
    Ok(CampaignRecord {
        id,
        revision,
        editable,
        archived,
        assets,
        revisions,
        validation,
        draft: Draft {
            name,
            step,
            template_version_id,
            content: decode(body)?,
            audience: decode(selection)?,
            attachments,
        },
    })
}

pub fn save(
    db: &mut Connection,
    id: Option<i64>,
    expected: Option<i64>,
    mut input: Draft,
) -> DataResult<CampaignRecord> {
    input.name = label(&input.name, 128, true)?;
    if !(1..=6).contains(&input.step) {
        return Err(DataError::InvalidField);
    }
    input.content.tags = tags(&input.content.tags)?;
    input.content.description = contacts::clean(&input.content.description, 4096)?;
    input.content.reply_to = label(&input.content.reply_to, 254, false)?;
    let schedule = &mut input.content.schedule;
    schedule.opens = label(&schedule.opens, 8, false)?;
    schedule.closes = label(&schedule.closes, 8, false)?;
    schedule.timezone = label(&schedule.timezone, 128, false)?;
    schedule.start_local = label(&schedule.start_local, 32, false)?;
    if schedule.days.len() > 7 {
        return Err(DataError::InvalidField);
    }
    schedule.days.sort_unstable();
    schedule.days.dedup();
    input.audience.normalize()?;
    personalization::compile(&input.content.source, None, &known(db)?)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let now = contacts::NOW;
    let body = encode(&input.content)?;
    let id = if let Some(id) = id {
        if tx.execute(&format!("UPDATE campaigns SET name=?1,body=?2,template_version_id=?3,step=?4,revision=revision+1,updated_at_ms={now}
            WHERE id=?5 AND revision=?6 AND editable=1 AND archived=0"),
            params![input.name,body,input.template_version_id,input.step,id,expected])? != 1 {
            return Err(DataError::Conflict);
        }
        tx.execute(
            "DELETE FROM campaign_validation_results WHERE campaign_id=?1",
            [id],
        )?;
        id
    } else {
        tx.execute(
            &format!(
                "INSERT INTO campaigns(name,body,template_version_id,step,updated_at_ms)
            VALUES(?1,?2,?3,?4,{now})"
            ),
            params![input.name, body, input.template_version_id, input.step],
        )?;
        tx.last_insert_rowid()
    };
    tx.execute(
        "INSERT INTO campaign_audiences(campaign_id,selection) VALUES(?1,?2)
        ON CONFLICT(campaign_id) DO UPDATE SET selection=excluded.selection",
        params![id, encode(&input.audience)?],
    )?;
    attachments::replace(&tx, Owner::CampaignDraft(id), &input.attachments)?;
    let result = detail(&tx, id)?;
    tx.commit()?;
    Ok(result)
}

pub fn duplicate(db: &mut Connection, id: i64) -> DataResult<CampaignRecord> {
    let mut draft = detail(db, id)?.draft;
    while draft.name.len() + 7 > 128 {
        draft.name.pop();
    }
    draft.name.push_str(" (copy)");
    draft.step = 1;
    save(db, None, None, draft)
}

pub fn archive(db: &Connection, id: i64, expected: i64, archived: bool) -> DataResult<()> {
    if db.execute(
        "UPDATE campaigns SET archived=?1 WHERE id=?2 AND revision=?3",
        params![archived, id, expected],
    )? != 1
    {
        return Err(DataError::Conflict);
    }
    Ok(())
}

pub fn delete(db: &Connection, id: i64, expected: i64) -> DataResult<()> {
    if db.execute(
        "DELETE FROM campaigns WHERE id=?1 AND revision=?2 AND editable=1 AND
        NOT EXISTS(SELECT 1 FROM campaign_revisions WHERE campaign_id=?1)",
        params![id, expected],
    )? != 1
    {
        return Err(DataError::Conflict);
    }
    Ok(())
}

pub fn new_draft(db: &Connection, id: i64, expected: i64) -> DataResult<CampaignRecord> {
    if db.execute(
        &format!(
            "UPDATE campaigns SET editable=1,revision=revision+1,step=1,updated_at_ms={}
        WHERE id=?1 AND revision=?2 AND archived=0 AND editable=0",
            contacts::NOW
        ),
        params![id, expected],
    )? != 1
    {
        return Err(DataError::Conflict);
    }
    detail(db, id)
}

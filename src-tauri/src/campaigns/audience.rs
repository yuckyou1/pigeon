use std::{
    collections::{BTreeMap, BTreeSet},
    time::Instant,
};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::{
    contacts::{self, DataError, DataResult},
    personalization::{Context, Issue},
    templates,
};

pub const MAX_RECIPIENTS: usize = 50_000;
const MAX_SELECTIONS: u64 = 1_500_000;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Audience {
    pub lists: Vec<i64>,
    pub tags: Vec<i64>,
    pub contacts: Vec<i64>,
    pub exclusions: Vec<i64>,
    pub search: String,
    pub organization: String,
    pub location: String,
}

impl Audience {
    pub fn normalize(&mut self) -> DataResult<()> {
        for (ids, cap) in [
            (&mut self.lists, 100),
            (&mut self.tags, 100),
            (&mut self.contacts, 5000),
            (&mut self.exclusions, 5000),
        ] {
            if ids.len() > cap || ids.iter().any(|id| *id <= 0) {
                return Err(DataError::InvalidField);
            }
            ids.sort_unstable();
            ids.dedup();
        }
        for filter in [&mut self.search, &mut self.organization, &mut self.location] {
            *filter = templates::label(filter, 128, false)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub selected: u64,
    pub unique: usize,
    pub duplicates: u64,
    pub suppressed: usize,
    pub invalid: usize,
    pub excluded: usize,
    pub eligible: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timings {
    pub selection_ms: f64,
    pub deduplication_ms: f64,
    pub eligibility_ms: f64,
    pub personalization_ms: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recipient {
    pub position: usize,
    pub contact_id: i64,
    pub email: String,
    pub first_name: String,
    pub last_name: String,
    pub organization: String,
    pub selections: u64,
    pub eligible: bool,
    pub reasons: Vec<Issue>,
    pub message_issues: Vec<Issue>,
    pub estimated_bytes: Option<u64>,
}

pub(crate) struct Entry {
    pub recipient: Recipient,
    pub email_key: String,
    pub context: Context,
}

pub(crate) struct Selection {
    pub ids: BTreeMap<i64, u64>,
    pub counts: Counts,
    pub issues: Vec<Issue>,
    pub timings: Timings,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudiencePage {
    pub counts: Counts,
    pub issues: Vec<Issue>,
    pub recipients: Vec<Recipient>,
    pub timings: Timings,
}

pub(crate) fn select(db: &Connection, input: &Audience) -> DataResult<Selection> {
    let start = Instant::now();
    let lists = templates::encode(&input.lists)?;
    let tags = templates::encode(&input.tags)?;
    let contacts = templates::encode(&input.contacts)?;
    let mut issues = Vec::new();
    for (table, id) in [
        ("contact_lists", &lists),
        ("contact_tags", &tags),
        ("contacts", &contacts),
    ] {
        let sql = format!(
            "SELECT EXISTS(SELECT 1 FROM json_each(?1) WHERE NOT EXISTS(SELECT 1 FROM {table} WHERE id=value))"
        );
        if db.query_row(&sql, [id], |r| r.get::<_, bool>(0))? {
            issues.push(Issue::field("audience_source_missing", table));
        }
    }
    let mut statement = db.prepare_cached(
        "SELECT m.contact_id FROM json_each(?1) f JOIN list_members m ON m.list_id=f.value
         UNION ALL SELECT m.contact_id FROM json_each(?2) f JOIN tag_members m ON m.tag_id=f.value
         UNION ALL SELECT c.id FROM json_each(?3) f JOIN contacts c ON c.id=f.value
         UNION ALL SELECT id FROM contacts
         WHERE (?4<>'' OR ?5<>'' OR ?6<>'')
          AND (?4='' OR instr(lower(email||' '||first_name||' '||last_name||' '||organization||' '||job_title),lower(?4))>0)
          AND (?5='' OR instr(lower(organization),lower(?5))>0)
          AND (?6='' OR instr(lower(location),lower(?6))>0)
         LIMIT 1500001",
    )?;
    let rows = statement.query_map(
        params![
            lists,
            tags,
            contacts,
            input.search,
            input.organization,
            input.location
        ],
        |r| r.get::<_, i64>(0),
    )?;
    let matches: Vec<_> = rows.collect::<Result<_, _>>()?;
    let selected = matches.len() as u64;
    if selected > MAX_SELECTIONS {
        return Err(DataError::FileLimit);
    }
    let selection_ms = start.elapsed().as_secs_f64() * 1000.0;
    let start = Instant::now();
    let mut ids = BTreeMap::new();
    for id in matches {
        *ids.entry(id).or_insert(0) += 1;
    }
    let unique = ids.len();
    if unique > MAX_RECIPIENTS {
        return Err(DataError::FileLimit);
    }
    Ok(Selection {
        ids,
        issues,
        counts: Counts {
            selected,
            unique,
            duplicates: selected - unique as u64,
            ..Counts::default()
        },
        timings: Timings {
            selection_ms,
            deduplication_ms: start.elapsed().as_secs_f64() * 1000.0,
            ..Timings::default()
        },
    })
}

pub(crate) fn read(
    db: &Connection,
    position: usize,
    id: i64,
    selections: u64,
    excluded: bool,
    keys: &BTreeSet<String>,
) -> DataResult<Entry> {
    let (mut recipient,email_key,mut context,suppressed) = db.prepare_cached(
        "SELECT c.email,c.email_key,c.first_name,c.last_name,c.organization,c.job_title,c.website,c.location,c.phone,
            s.email_key IS NOT NULL
         FROM contacts c LEFT JOIN suppressions s ON s.email_key=c.email_key WHERE c.id=?1",
    )?.query_row([id], |r| {
        let names = [("email",0),("first_name",2),("last_name",3),("organization",4),
            ("job_title",5),("website",6),("location",7),("phone",8)];
        let mut context = Context::new();
        for (name,index) in names {
            if keys.contains(name) { context.insert(name.into(),r.get(index)?); }
        }
        Ok((Recipient {
            position,contact_id:id,email:r.get(0)?,first_name:r.get(2)?,last_name:r.get(3)?,organization:r.get(4)?,
            selections,eligible:true,reasons:Vec::new(),message_issues:Vec::new(),estimated_bytes:None,
        },r.get::<_,String>(1)?,context,r.get::<_,bool>(9)?))
    })?;
    if keys.contains("full_name") {
        context.insert(
            "full_name".into(),
            crate::templates::full_name(&recipient.first_name, &recipient.last_name),
        );
    }
    let invalid = !crate::personalization::header_valid(&recipient.email, 254)
        || contacts::email_key(&recipient.email).as_ref() != Ok(&email_key);
    if suppressed {
        recipient.reasons.push(Issue::new("suppressed"));
    }
    if invalid {
        recipient.reasons.push(Issue::new("invalid_email"));
    }
    if excluded {
        recipient.reasons.push(Issue::new("explicit_exclusion"));
    }
    recipient.eligible = recipient.reasons.is_empty();
    if keys.iter().any(|key| key.starts_with("cf_")) {
        let mut statement = db.prepare_cached(
            "SELECT f.field_key,v.value FROM custom_values v JOIN custom_fields f ON f.id=v.field_id WHERE v.contact_id=?1",
        )?;
        for row in statement.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))? {
            let (key, value) = row?;
            if keys.contains(&key) {
                context.insert(key, value);
            }
        }
    }
    Ok(Entry {
        recipient,
        email_key,
        context,
    })
}

pub(crate) fn count(counts: &mut Counts, recipient: &Recipient) {
    counts.eligible += usize::from(recipient.eligible);
    for reason in &recipient.reasons {
        match reason.code.as_str() {
            "suppressed" => counts.suppressed += 1,
            "invalid_email" => counts.invalid += 1,
            "explicit_exclusion" => counts.excluded += 1,
            _ => {}
        }
    }
}

pub fn page(db: &Connection, mut input: Audience, offset: usize) -> DataResult<AudiencePage> {
    input.normalize()?;
    let mut selection = select(db, &input)?;
    let start = Instant::now();
    let mut recipients = Vec::new();
    let keys = BTreeSet::new();
    for (position, (id, selections)) in selection.ids.into_iter().enumerate() {
        let entry = read(
            db,
            position,
            id,
            selections,
            input.exclusions.binary_search(&id).is_ok(),
            &keys,
        )?;
        count(&mut selection.counts, &entry.recipient);
        if (offset..offset.saturating_add(50)).contains(&position) {
            recipients.push(entry.recipient);
        }
    }
    selection.timings.eligibility_ms = start.elapsed().as_secs_f64() * 1000.0;
    Ok(AudiencePage {
        counts: selection.counts,
        issues: selection.issues,
        recipients,
        timings: selection.timings,
    })
}

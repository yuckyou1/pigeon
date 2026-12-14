//! Structured signature and branding records backed by the workspace asset store.
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    attachments,
    contacts::{DataError, DataResult, email_key},
    personalization::{self, Body, Source},
    templates::{self, Signature, decode, encode, label},
};

const DEFAULT_ACCENT: &str = "#334d9e";
const DEFAULT_SECONDARY: &str = "#505a6b";

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Name,
    Title,
    Department,
    Company,
    Email,
    Phone,
    SecondaryPhone,
    Website,
    Address,
    Linkedin,
    Facebook,
    Instagram,
    Tagline,
    Legal,
}

type Fields = BTreeMap<Field, String>;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Image {
    pub digest: String,
    pub alt: String,
    pub width: u16,
    pub height: u16,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SocialLink {
    pub label: String,
    pub url: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BrandDetails {
    pub fields: Fields,
    pub logo: Option<Image>,
    pub accent: String,
    pub secondary: String,
    pub links: Vec<SocialLink>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BrandProfile {
    pub id: Option<i64>,
    pub revision: Option<i64>,
    pub name: String,
    pub details: BrandDetails,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    Executive,
    Corporate,
    Modern,
    Classic,
    Compact,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    Preset,
    Left,
    Right,
    Stacked,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Font {
    Preset,
    Arial,
    Georgia,
    Verdana,
    Tahoma,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Design {
    pub brand_id: Option<i64>,
    pub preset: Preset,
    pub layout: Layout,
    pub font: Font,
    pub fields: Fields,
    pub hidden: BTreeSet<Field>,
    pub logo: Option<Image>,
    pub avatar: Option<Image>,
    pub accent: String,
    pub links: Vec<SocialLink>,
    pub show_logo: bool,
    pub show_social: bool,
    pub separator: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StudioSignature {
    pub signature: Signature,
    pub design: Option<Design>,
}

fn color(value: &str, fallback: &str) -> DataResult<String> {
    if value.is_empty() {
        return Ok(fallback.into());
    }
    if value.len() != 7
        || !value.starts_with('#')
        || !value[1..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(DataError::InvalidField);
    }
    Ok(value.to_ascii_lowercase())
}

fn web(value: &str) -> DataResult<()> {
    let url = url::Url::parse(value).map_err(|_| DataError::InvalidField)?;
    if matches!(url.scheme(), "https" | "http")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && !value.contains(['{', '}', '\\'])
    {
        Ok(())
    } else {
        Err(DataError::InvalidField)
    }
}

fn normalize_fields(fields: &mut Fields) -> DataResult<()> {
    for (&field, value) in fields.iter_mut() {
        *value = label(value, if field == Field::Legal { 1024 } else { 512 }, false)?;
        if value.is_empty() {
            continue;
        }
        if value.contains("{{") {
            return Err(DataError::InvalidField);
        }
        match field {
            Field::Website | Field::Linkedin | Field::Facebook | Field::Instagram => web(value)?,
            Field::Email => {
                email_key(value)?;
            }
            _ => {}
        }
    }
    fields.retain(|_, value| !value.is_empty());
    Ok(())
}

fn normalize_links(links: &mut [SocialLink]) -> DataResult<()> {
    if links.len() > 6 {
        return Err(DataError::InvalidField);
    }
    for link in links {
        link.label = label(&link.label, 48, true)?;
        link.url = label(&link.url, 512, true)?;
        if link.label.contains("{{") {
            return Err(DataError::InvalidField);
        }
        web(&link.url)?;
    }
    Ok(())
}

fn validate_image(db: &Connection, image: &Image) -> DataResult<()> {
    label(&image.alt, 256, true)?;
    if !(16..=400).contains(&image.width) || !(16..=400).contains(&image.height) {
        return Err(DataError::InvalidField);
    }
    let asset = attachments::asset(db, &image.digest)?;
    if !matches!(asset.media_type.as_str(), "image/png" | "image/jpeg") {
        return Err(DataError::InvalidField);
    }
    if asset.bytes > attachments::MAX_INLINE_BYTES {
        return Err(DataError::FileLimit);
    }
    Ok(())
}

fn brand_view(
    (id, revision, name, details): (i64, i64, String, String),
) -> DataResult<BrandProfile> {
    Ok(BrandProfile {
        id: Some(id),
        revision: Some(revision),
        name,
        details: decode(details)?,
    })
}

fn brand_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<(i64, i64, String, String)> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
}

fn brand(db: &Connection, id: i64) -> DataResult<BrandProfile> {
    db.query_row(
        "SELECT id,revision,name,design FROM brand_profiles WHERE id=?1",
        [id],
        brand_row,
    )
    .optional()?
    .ok_or(DataError::NotFound)
    .and_then(brand_view)
}

pub fn brands(db: &Connection) -> DataResult<Vec<BrandProfile>> {
    db.prepare("SELECT id,revision,name,design FROM brand_profiles ORDER BY name,id LIMIT 200")?
        .query_map([], brand_row)?
        .map(|row| brand_view(row?))
        .collect()
}

pub fn save_brand(
    db: &mut Connection,
    root: &Path,
    mut input: BrandProfile,
) -> DataResult<BrandProfile> {
    input.name = label(&input.name, 128, true)?;
    normalize_fields(&mut input.details.fields)?;
    normalize_links(&mut input.details.links)?;
    input.details.accent = color(&input.details.accent, DEFAULT_ACCENT)?;
    input.details.secondary = color(&input.details.secondary, DEFAULT_SECONDARY)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(image) = &input.details.logo {
        validate_image(&tx, image)?;
        attachments::verify_inline(root, &attachments::asset(&tx, &image.digest)?)?;
    }
    let details = encode(&input.details)?;
    let id = match (input.id, input.revision) {
        (Some(id), Some(revision)) => {
            if tx.execute("UPDATE brand_profiles SET name=?1,design=?2,revision=revision+1 WHERE id=?3 AND revision=?4",
                params![input.name, details, id, revision])? != 1 {
                return Err(DataError::Conflict);
            }
            id
        }
        (None, None) => {
            tx.execute(
                "INSERT INTO brand_profiles(name,design) VALUES(?1,?2)",
                params![input.name, details],
            )?;
            tx.last_insert_rowid()
        }
        _ => return Err(DataError::InvalidInput),
    };
    tx.execute("DELETE FROM brand_profile_assets WHERE brand_id=?1", [id])?;
    if let Some(image) = &input.details.logo {
        tx.execute(
            "INSERT INTO brand_profile_assets(brand_id,digest) VALUES(?1,?2)",
            params![id, image.digest],
        )?;
    }
    let result = brand(&tx, id)?;
    tx.commit()?;
    Ok(result)
}

pub fn delete_brand(db: &Connection, id: i64, revision: i64) -> DataResult<()> {
    if db.execute(
        "DELETE FROM brand_profiles WHERE id=?1 AND revision=?2",
        params![id, revision],
    )? != 1
    {
        return Err(DataError::Conflict);
    }
    Ok(())
}

fn design(db: &Connection, id: i64) -> DataResult<Option<Design>> {
    db.query_row(
        "SELECT design FROM signature_designs WHERE signature_id=?1",
        [id],
        |row| row.get(0),
    )
    .optional()?
    .map(decode)
    .transpose()
}

fn selected_brand(db: &Connection, design: &Design) -> DataResult<Option<BrandDetails>> {
    design
        .brand_id
        .map(|id| brand(db, id).map(|record| record.details))
        .transpose()
}

fn value<'a>(design: &'a Design, brand: Option<&'a BrandDetails>, field: Field) -> Option<&'a str> {
    if design.hidden.contains(&field) {
        return None;
    }
    design
        .fields
        .get(&field)
        .or_else(|| brand.and_then(|profile| profile.fields.get(&field)))
        .map(String::as_str)
}

fn text(value: &str, font: &str, size: u8, color: &str, bold: bool, href: Option<&str>) -> Value {
    let mut marks = vec![
        json!({"type":"textStyle", "attrs":{"fontFamily":font,"fontSize":format!("{size}px"),"color":color}}),
    ];
    if bold {
        marks.push(json!({"type":"bold"}));
    }
    if let Some(href) = href {
        marks.push(json!({"type":"link","attrs":{"href":href}}));
    }
    json!({"type":"text","text":value,"marks":marks})
}

fn paragraph(content: Vec<Value>) -> Value {
    json!({"type":"paragraph","content":content})
}

fn inline_image(image: &Image) -> Value {
    paragraph(vec![json!({"type":"inlineImage","attrs":image})])
}

fn telephone(value: &str) -> Option<String> {
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    (value
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '(' | ')' | ' '))
        && (3..=15).contains(&digits.len()))
    .then(|| {
        format!(
            "tel:{}{digits}",
            if value.starts_with('+') { "+" } else { "" }
        )
    })
}

fn join(items: Vec<Value>, font: &str, separator: &str, color: &str) -> Vec<Value> {
    let mut joined = Vec::new();
    for item in items {
        if !joined.is_empty() {
            joined.push(text(separator, font, 12, color, false, None));
        }
        joined.push(item);
    }
    joined
}

fn effective_body(custom: &Body, design: &Design, brand: Option<&BrandDetails>) -> Body {
    let accent = if design.accent.is_empty() {
        brand.map_or(DEFAULT_ACCENT, |b| b.accent.as_str())
    } else {
        &design.accent
    };
    let secondary = brand.map_or(DEFAULT_SECONDARY, |b| b.secondary.as_str());
    let font = match design.font {
        Font::Preset if matches!(design.preset, Preset::Executive | Preset::Classic) => "Georgia",
        Font::Georgia => "Georgia",
        Font::Verdana => "Verdana",
        Font::Tahoma => "Tahoma",
        _ => "Arial",
    };
    let (layout, name_size, divider, separate_contacts) = match design.preset {
        Preset::Executive => (Layout::Stacked, 17, " · ", false),
        Preset::Corporate => (Layout::Left, 18, " | ", true),
        Preset::Modern => (Layout::Right, 19, "  /  ", false),
        Preset::Classic => (Layout::Stacked, 16, " · ", true),
        Preset::Compact => (Layout::Left, 13, " · ", false),
    };
    let layout = if design.layout == Layout::Preset {
        layout
    } else {
        design.layout
    };
    let name =
        value(design, brand, Field::Name).map(|v| text(v, font, name_size, accent, true, None));
    let role: Vec<_> = [Field::Title, Field::Department, Field::Company]
        .into_iter()
        .filter_map(|field| {
            value(design, brand, field)
                .map(|v| text(v, font, 12, secondary, field == Field::Company, None))
        })
        .collect();
    let mut content = Vec::new();
    if design.preset == Preset::Compact {
        let first = join(
            name.into_iter().chain(role).collect(),
            font,
            divider,
            secondary,
        );
        if !first.is_empty() {
            content.push(paragraph(first));
        }
    } else {
        if let Some(name) = name {
            content.push(paragraph(vec![name]));
        }
        if !role.is_empty() {
            content.push(paragraph(join(role, font, divider, secondary)));
        }
    }
    if let Some(tagline) = value(design, brand, Field::Tagline) {
        content.push(paragraph(vec![text(
            tagline, font, 12, accent, false, None,
        )]));
    }
    let contacts: Vec<_> = [
        Field::Email,
        Field::Phone,
        Field::SecondaryPhone,
        Field::Website,
        Field::Address,
    ]
    .into_iter()
    .filter_map(|field| {
        value(design, brand, field).map(|v| {
            let href = match field {
                Field::Email if !v.contains('%') => Some(format!("mailto:{v}")),
                Field::Phone | Field::SecondaryPhone => telephone(v),
                Field::Website => Some(v.into()),
                _ => None,
            };
            text(v, font, 12, secondary, false, href.as_deref())
        })
    })
    .collect();
    if design.separator && !content.is_empty() && !contacts.is_empty() {
        content.push(json!({"type":"horizontalRule"}));
    }
    if separate_contacts {
        content.extend(contacts.into_iter().map(|item| paragraph(vec![item])));
    } else if !contacts.is_empty() {
        content.push(paragraph(join(contacts, font, divider, secondary)));
    }

    if design.show_social {
        let socials = [
            (Field::Linkedin, "LinkedIn"),
            (Field::Facebook, "Facebook"),
            (Field::Instagram, "Instagram"),
        ];
        let mut seen = BTreeSet::new();
        let links = socials
            .into_iter()
            .filter_map(|(field, title)| value(design, brand, field).map(|url| (title, url)))
            .chain(
                design
                    .links
                    .iter()
                    .map(|link| (link.label.as_str(), link.url.as_str())),
            )
            .chain(brand.into_iter().flat_map(|b| {
                b.links
                    .iter()
                    .map(|link| (link.label.as_str(), link.url.as_str()))
            }));
        let items: Vec<_> = links
            .filter(|(_, url)| seen.insert(*url))
            .map(|(title, url)| text(title, font, 11, accent, false, Some(url)))
            .collect();
        if !items.is_empty() {
            content.push(paragraph(join(items, font, divider, secondary)));
        }
    }

    let logo = design
        .show_logo
        .then(|| {
            design
                .logo
                .as_ref()
                .or_else(|| brand.and_then(|profile| profile.logo.as_ref()))
        })
        .flatten();
    let images: Vec<_> = logo
        .into_iter()
        .chain(design.avatar.as_ref())
        .map(inline_image)
        .collect();
    if !images.is_empty() {
        if layout == Layout::Stacked || content.is_empty() {
            content.splice(..0, images);
        } else {
            let cells = if layout == Layout::Right {
                [content, images]
            } else {
                [images, content]
            };
            content = vec![
                json!({"type":"emailTable","attrs":{"accent":accent},"content":[{"type":"tableRow","content":cells.map(|content| json!({"type":"tableCell","attrs":{"padding":6},"content":content}))}]}),
            ];
        }
    }

    if let Some(nodes) = custom.rich["content"].as_array() {
        content.extend(
            nodes
                .iter()
                .filter(|node| {
                    node["type"] != "paragraph"
                        || node["content"]
                            .as_array()
                            .is_some_and(|children| !children.is_empty())
                })
                .cloned(),
        );
    }
    if let Some(legal) = value(design, brand, Field::Legal) {
        content.push(paragraph(vec![text(
            legal, font, 10, secondary, false, None,
        )]));
    }
    Body {
        rich: json!({"type":"doc","content":content}),
        plain: custom.plain.clone(),
    }
}

pub fn resolved_body(db: &Connection, id: i64, body: Body) -> DataResult<Body> {
    let Some(design) = design(db, id)? else {
        return Ok(body);
    };
    Ok(effective_body(
        &body,
        &design,
        selected_brand(db, &design)?.as_ref(),
    ))
}

pub fn company(db: &Connection, id: i64) -> DataResult<Option<String>> {
    let Some(design) = design(db, id)? else {
        return Ok(None);
    };
    let brand = selected_brand(db, &design)?;
    Ok(design
        .fields
        .get(&Field::Company)
        .or_else(|| {
            brand
                .as_ref()
                .and_then(|profile| profile.fields.get(&Field::Company))
        })
        .cloned())
}

pub fn default_company(db: &Connection, account: i64) -> DataResult<String> {
    let id = db
        .query_row(
            "SELECT id FROM signatures WHERE account_id=?1 AND is_default=1",
            [account],
            |r| r.get(0),
        )
        .optional()?;
    Ok(id
        .map(|id| company(db, id))
        .transpose()?
        .flatten()
        .unwrap_or_default())
}

pub fn studio_signatures(db: &Connection) -> DataResult<Vec<StudioSignature>> {
    templates::raw_signatures(db)?
        .into_iter()
        .map(|signature| {
            let id = signature.id.ok_or(DataError::Unavailable)?;
            Ok(StudioSignature {
                signature,
                design: design(db, id)?,
            })
        })
        .collect()
}

fn normalize_design(db: &Connection, design: &mut Design) -> DataResult<()> {
    normalize_fields(&mut design.fields)?;
    normalize_links(&mut design.links)?;
    design.accent = color(&design.accent, "")?;
    for image in design.logo.iter().chain(design.avatar.iter()) {
        validate_image(db, image)?;
    }
    Ok(())
}

pub fn preview(
    db: &Connection,
    mut input: StudioSignature,
    contact_id: Option<i64>,
) -> DataResult<personalization::Rendered> {
    let mut company = None;
    let body = if let Some(design) = &mut input.design {
        normalize_design(db, design)?;
        let brand = selected_brand(db, design)?;
        company = design
            .fields
            .get(&Field::Company)
            .or_else(|| {
                brand
                    .as_ref()
                    .and_then(|record| record.fields.get(&Field::Company))
            })
            .cloned();
        effective_body(&input.signature.body, design, brand.as_ref())
    } else {
        input.signature.body
    };
    let program =
        personalization::compile(&Source::default(), Some(&body), &templates::known(db)?)?;
    let mut context = templates::sender_context(db, input.signature.account_id, None)?;
    if let Some(company) = company {
        context.insert("sender_company".into(), company);
    }
    if let Some(id) = contact_id {
        context.extend(templates::contact_context(db, id, &program.keys)?);
    }
    let mut result = program.render(&context);
    result.html.clone_from(&result.signature_html);
    result.plain.clone_from(&result.signature_plain);
    result
        .issues
        .retain(|issue| !matches!(issue.code.as_str(), "invalid_subject" | "empty_plain_body"));
    Ok(result)
}

pub fn save(
    db: &mut Connection,
    root: &Path,
    mut input: StudioSignature,
) -> DataResult<StudioSignature> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let body = if let Some(design) = &mut input.design {
        normalize_design(&tx, design)?;
        effective_body(
            &input.signature.body,
            design,
            selected_brand(&tx, design)?.as_ref(),
        )
    } else {
        input.signature.body.clone()
    };
    let program =
        personalization::compile(&Source::default(), Some(&body), &templates::known(&tx)?)?;
    if !program.issues.is_empty() {
        return Err(DataError::InvalidField);
    }
    for digest in program.inline_images() {
        attachments::verify_inline(root, &attachments::asset(&tx, digest)?)?;
    }
    let signature = templates::save_signature_record(&tx, input.signature)?;
    let id = signature.id.ok_or(DataError::Unavailable)?;
    tx.execute("DELETE FROM signature_designs WHERE signature_id=?1", [id])?;
    tx.execute(
        "DELETE FROM signature_design_assets WHERE signature_id=?1",
        [id],
    )?;
    if let Some(design) = &input.design {
        tx.execute(
            "INSERT INTO signature_designs(signature_id,brand_id,design) VALUES(?1,?2,?3)",
            params![id, design.brand_id, encode(design)?],
        )?;
        for image in design.logo.iter().chain(design.avatar.iter()) {
            tx.execute("INSERT INTO signature_design_assets(signature_id,digest) VALUES(?1,?2) ON CONFLICT DO NOTHING",
                params![id, image.digest])?;
        }
    }
    for digest in program.inline_images() {
        tx.execute("INSERT INTO signature_design_assets(signature_id,digest) VALUES(?1,?2) ON CONFLICT DO NOTHING", params![id, digest])?;
    }
    tx.commit()?;
    Ok(StudioSignature {
        signature,
        design: input.design,
    })
}

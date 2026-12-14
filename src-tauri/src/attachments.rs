use std::{
    collections::{BTreeSet, HashSet},
    fs::{self, File, Metadata, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    contacts::{self, DataError, DataResult},
    personalization::Issue,
};

pub const MAX_COUNT: usize = 10;
pub const MAX_INLINE_BYTES: u64 = 1_048_576;
const MAX_PATH_NAME: usize = 168;
const ORPHAN_AGE_MS: i64 = 86_400_000;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub digest: String,
    pub display_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub digest: String,
    pub bytes: u64,
    pub media_type: String,
    pub original_name: String,
    pub created_at_ms: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub file_bytes: u64,
    pub message_bytes: u64,
}

pub fn limits(db: &Connection) -> DataResult<Limits> {
    Ok(db.query_row(
        "SELECT file_bytes,message_bytes FROM attachment_limits WHERE singleton=1",
        [],
        |r| {
            Ok(Limits {
                file_bytes: u64::from(r.get::<_, u32>(0)?),
                message_bytes: u64::from(r.get::<_, u32>(1)?),
            })
        },
    )?)
}

pub fn set_limits(db: &Connection, input: Limits) -> DataResult<Limits> {
    if !(1_048_576..=26_214_400).contains(&input.file_bytes)
        || !(1_048_576..=41_943_040).contains(&input.message_bytes)
    {
        return Err(DataError::InvalidField);
    }
    db.execute(
        "UPDATE attachment_limits SET file_bytes=?1,message_bytes=?2 WHERE singleton=1",
        params![input.file_bytes as u32, input.message_bytes as u32],
    )?;
    limits(db)
}

#[derive(Clone, Copy)]
pub(crate) enum Owner {
    TemplateDraft(i64),
    TemplateVersion(i64),
    CampaignDraft(i64),
    CampaignRevision(i64),
}

impl Owner {
    fn parts(self) -> (&'static str, &'static str, i64) {
        match self {
            Self::TemplateDraft(id) => ("template_draft_attachments", "template_id", id),
            Self::TemplateVersion(id) => ("template_attachments", "version_id", id),
            Self::CampaignDraft(id) => ("campaign_draft_attachments", "campaign_id", id),
            Self::CampaignRevision(id) => ("campaign_revision_attachments", "revision_id", id),
        }
    }
}

pub(crate) fn references(db: &Connection, owner: Owner) -> DataResult<Vec<Attachment>> {
    let (table, key, id) = owner.parts();
    Ok(db
        .prepare_cached(&format!(
            "SELECT digest,display_name FROM {table} WHERE {key}=?1 ORDER BY position"
        ))?
        .query_map([id], |r| {
            Ok(Attachment {
                digest: r.get(0)?,
                display_name: r.get(1)?,
            })
        })?
        .collect::<Result<_, _>>()?)
}

pub(crate) fn replace(db: &Connection, owner: Owner, input: &[Attachment]) -> DataResult<()> {
    let (table, key, id) = owner.parts();
    db.execute(&format!("DELETE FROM {table} WHERE {key}=?1"), [id])?;
    insert(db, owner, input)
}

pub(crate) fn insert(db: &Connection, owner: Owner, input: &[Attachment]) -> DataResult<()> {
    validate_references(input)?;
    let (table, key, id) = owner.parts();
    let mut statement = db.prepare_cached(&format!(
        "INSERT INTO {table}({key},position,digest,display_name) VALUES(?1,?2,?3,?4)"
    ))?;
    for (position, entry) in input.iter().enumerate() {
        statement.execute(params![
            id,
            position as u32,
            entry.digest,
            entry.display_name
        ])?;
    }
    Ok(())
}

pub fn asset(db: &Connection, id: &str) -> DataResult<Asset> {
    if !digest_valid(id) {
        return Err(DataError::InvalidInput);
    }
    Ok(db.query_row("SELECT digest,bytes,media_type,original_name,created_at_ms FROM attachment_blobs WHERE digest=?1",
        [id], |r| Ok(Asset { digest:r.get(0)?,bytes:u64::from(r.get::<_,u32>(1)?),media_type:r.get(2)?,original_name:r.get(3)?,created_at_ms:r.get(4)? }))?)
}

pub fn assets(db: &Connection, refs: &[Attachment]) -> DataResult<Vec<Asset>> {
    validate_references(refs)?;
    refs.iter()
        .map(|reference| asset(db, &reference.digest))
        .collect()
}

fn validate_references(refs: &[Attachment]) -> DataResult<()> {
    if refs.len() > MAX_COUNT {
        return Err(DataError::FileLimit);
    }
    let mut ids = HashSet::new();
    for reference in refs {
        if !digest_valid(&reference.digest)
            || !name_valid(&reference.display_name)
            || !ids.insert(&reference.digest)
        {
            return Err(DataError::InvalidField);
        }
    }
    Ok(())
}

pub(crate) fn digest_valid(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn name_valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_PATH_NAME
        && !name.starts_with([' ', '.'])
        && !name.ends_with([' ', '.'])
        && !name.chars().any(|c| {
            c.is_control()
                || matches!(c, '/' | '\\' | ':' | '"' | '<' | '>' | '|' | '?' | '*'
                | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

fn unlinked(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 == 0
    }
    #[cfg(not(windows))]
    !metadata.file_type().is_symlink()
}

fn trusted_path(path: &Path) -> DataResult<()> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(DataError::FileAccess);
    }
    #[cfg(windows)]
    if !matches!(path.components().next(),
        Some(std::path::Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    {
        return Err(DataError::FileAccess);
    }
    for ancestor in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        #[cfg(windows)]
        if matches!(
            (ancestor.components().next(), ancestor.components().count()),
            (Some(std::path::Component::Prefix(_)), 1)
        ) {
            continue;
        }
        if !unlinked(&fs::symlink_metadata(ancestor).map_err(|_| DataError::FileAccess)?) {
            return Err(DataError::FileAccess);
        }
    }
    Ok(())
}

pub(crate) fn read_safe(path: &Path) -> DataResult<File> {
    trusted_path(path)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000);
    }
    let file = options.open(path).map_err(|_| DataError::FileAccess)?;
    let meta = file.metadata().map_err(|_| DataError::FileAccess)?;
    if !unlinked(&meta) || !meta.is_file() {
        return Err(DataError::FileAccess);
    }
    Ok(file)
}

pub(crate) fn directory(root: &Path) -> DataResult<PathBuf> {
    trusted_path(root)?;
    let dir = root.join("attachments");
    match fs::create_dir(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err(DataError::FileAccess),
    }
    trusted_path(&dir)?;
    if !dir.is_dir() {
        return Err(DataError::FileAccess);
    }
    Ok(dir)
}

fn media(name: &str, file: &mut File) -> DataResult<&'static str> {
    let mut first = [0; 16];
    let read = file.read(&mut first).map_err(|_| DataError::FileAccess)?;
    let first = &first[..read];
    let ext = name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "pdf" if first.starts_with(b"%PDF-") => Ok("application/pdf"),
        "png" if first.starts_with(b"\x89PNG\r\n\x1a\n") => Ok("image/png"),
        "jpeg" | "jpg" if first.starts_with(b"\xff\xd8\xff") => Ok("image/jpeg"),
        "txt" => {
            let mut text = first.to_vec();
            file.read_to_end(&mut text)
                .map_err(|_| DataError::FileAccess)?;
            let decoded = std::str::from_utf8(&text).map_err(|_| DataError::UnsupportedFile)?;
            if decoded
                .chars()
                .any(|ch| ch.is_control() && !matches!(ch, '\t' | '\n' | '\r'))
            {
                return Err(DataError::UnsupportedFile);
            }
            Ok("text/plain")
        }
        "docx" | "xlsx" if first.starts_with(b"PK\x03\x04") => {
            let archive = zip::ZipArchive::new(file).map_err(|_| DataError::UnsupportedFile)?;
            let mut document = false;
            let mut types = false;
            let expected = if ext == "docx" {
                "word/document.xml"
            } else {
                "xl/workbook.xml"
            };
            if archive.len() > 2048 {
                return Err(DataError::FileLimit);
            }
            for entry in archive.file_names() {
                let entry = entry.map_err(|_| DataError::UnsupportedFile)?;
                let name = entry.to_ascii_lowercase();
                if name.contains("vbaproject")
                    || name.contains("/embeddings/")
                    || name.contains("/activex/")
                {
                    return Err(DataError::UnsupportedFile);
                }
                document |= entry == expected;
                types |= entry == "[Content_Types].xml";
            }
            if !document || !types {
                return Err(DataError::UnsupportedFile);
            }
            Ok(if ext == "docx" {
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
            } else {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
            })
        }
        _ => Err(DataError::UnsupportedFile),
    }
}

fn stream(mut file: File, limit: u64, mut output: impl Write) -> DataResult<(String, u64)> {
    let mut hash = Sha256::new();
    let mut total = 0;
    let mut buffer = [0; 32768];
    loop {
        let bytes = file.read(&mut buffer).map_err(|_| DataError::FileAccess)?;
        if bytes == 0 {
            break;
        }
        total += bytes as u64;
        if total > limit {
            return Err(DataError::FileLimit);
        }
        hash.update(&buffer[..bytes]);
        output
            .write_all(&buffer[..bytes])
            .map_err(|_| DataError::FileAccess)?;
    }
    if total == 0 {
        return Err(DataError::UnsupportedFile);
    }
    Ok((crate::storage::digest_hex(&hash.finalize()), total))
}

pub fn import_file(db: &Connection, root: &Path, selected: &Path) -> DataResult<Asset> {
    let name = selected
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| name_valid(n))
        .ok_or(DataError::InvalidField)?;
    let file = read_safe(selected)?;
    let limit = limits(db)?.file_bytes;
    if file.metadata().map_err(|_| DataError::FileAccess)?.len() > limit {
        return Err(DataError::FileLimit);
    }
    let dir = directory(root)?;
    let staging = dir.join(format!("{}.stage", uuid::Uuid::new_v4()));
    let mut writer = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staging)
        .map_err(|_| DataError::FileAccess)?;
    let receipt = (|| {
        let (digest, bytes) = stream(file, limit, &mut writer)?;
        writer.sync_all().map_err(|_| DataError::FileAccess)?;
        drop(writer);
        let media_type = media(name, &mut read_safe(&staging)?)?;
        let destination = dir.join(&digest);
        match fs::hard_link(&staging, &destination) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                let (actual, size) = stream(read_safe(&destination)?, bytes, io::sink())?;
                if actual != digest || size != bytes {
                    return Err(DataError::FileAccess);
                }
            }
            Err(_) => return Err(DataError::FileAccess),
        }
        db.execute(&format!("INSERT INTO attachment_blobs(digest,bytes,media_type,original_name,created_at_ms,touched_at_ms)
            VALUES(?1,?2,?3,?4,{now},{now}) ON CONFLICT(digest) DO UPDATE SET touched_at_ms={now}",now=contacts::NOW),
            params![digest,bytes as u32,media_type,name])?;
        asset(db, &digest)
    })();
    let _ = fs::remove_file(&staging);
    receipt
}

pub fn verify(root: &Path, asset: &Asset) -> DataResult<()> {
    if !digest_valid(&asset.digest) {
        return Err(DataError::InvalidInput);
    }
    let dir = directory(root)?;
    let (digest, bytes) = stream(
        read_safe(&dir.join(&asset.digest))?,
        asset.bytes,
        io::sink(),
    )?;
    if digest != asset.digest || bytes != asset.bytes {
        return Err(DataError::FileAccess);
    }
    Ok(())
}

pub(crate) fn read_verified(root: &Path, asset: &Asset, limit: u64) -> DataResult<Vec<u8>> {
    if !digest_valid(&asset.digest) || asset.bytes > limit.min(26_214_400) {
        return Err(DataError::FileLimit);
    }
    let dir = directory(root)?;
    let mut contents = Vec::with_capacity(asset.bytes as usize);
    let (digest, size) = stream(
        read_safe(&dir.join(&asset.digest))?,
        asset.bytes,
        &mut contents,
    )?;
    if digest != asset.digest || size != asset.bytes {
        return Err(DataError::FileAccess);
    }
    Ok(contents)
}

fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut rest = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    if rest.get(..8)? != b"\0\0\0\x0dIHDR" {
        return None;
    }
    let width = u32::from_be_bytes(rest.get(8..12)?.try_into().ok()?);
    let height = u32::from_be_bytes(rest.get(12..16)?.try_into().ok()?);
    let mut has_data = false;
    while rest.len() >= 12 {
        let length = u32::from_be_bytes(rest[..4].try_into().ok()?) as usize;
        let chunk = &rest[4..8];
        rest = rest.get(length.checked_add(12)?..)?;
        match chunk {
            b"IDAT" if length > 0 => has_data = true,
            b"acTL" | b"fcTL" | b"fdAT" => return None,
            b"IEND" => {
                return (has_data && length == 0 && rest.is_empty()).then_some((width, height));
            }
            _ => {}
        }
    }
    None
}

fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut rest = bytes.strip_prefix(b"\xff\xd8")?.strip_suffix(b"\xff\xd9")?;
    let mut dimensions = None;
    loop {
        rest = rest.strip_prefix(b"\xff")?;
        while let Some(next) = rest.strip_prefix(b"\xff") {
            rest = next;
        }
        let (marker, after_marker) = rest.split_first()?;
        let length = usize::from(u16::from_be_bytes(after_marker.get(..2)?.try_into().ok()?));
        let segment = after_marker.get(2..length)?;
        rest = after_marker.get(length..)?;
        match *marker {
            0xc0..=0xc2 => {
                let height = u16::from_be_bytes(segment.get(1..3)?.try_into().ok()?);
                let width = u16::from_be_bytes(segment.get(3..5)?.try_into().ok()?);
                if dimensions.is_some() {
                    return None;
                }
                dimensions = Some((u32::from(width), u32::from(height)));
            }
            // After the first scan header JPEG data is byte-stuffed, not a marker list.
            0xda => return dimensions.filter(|_| !rest.is_empty()),
            0x00 | 0xd0..=0xd9 => return None,
            _ => {}
        }
    }
}

fn validate_inline_type(asset: &Asset) -> DataResult<()> {
    if !matches!(asset.media_type.as_str(), "image/png" | "image/jpeg") {
        return Err(DataError::InvalidField);
    }
    if asset.bytes > MAX_INLINE_BYTES {
        return Err(DataError::FileLimit);
    }
    Ok(())
}

pub(crate) fn read_inline(root: &Path, asset: &Asset, limit: u64) -> DataResult<Vec<u8>> {
    validate_inline_type(asset)?;
    let contents = read_verified(root, asset, limit.min(MAX_INLINE_BYTES))?;
    let dimensions = match asset.media_type.as_str() {
        "image/png" => png_dimensions(&contents),
        "image/jpeg" => jpeg_dimensions(&contents),
        _ => None,
    };
    let (width, height) = dimensions.ok_or(DataError::InvalidField)?;
    if width == 0 || height == 0 {
        return Err(DataError::InvalidField);
    }
    if width > 4096 || height > 4096 || width * height > 12_000_000 {
        return Err(DataError::FileLimit);
    }
    Ok(contents)
}

pub fn inline_preview(db: &Connection, root: &Path, digest: &str) -> DataResult<String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let asset = asset(db, digest)?;
    let bytes = read_inline(root, &asset, limits(db)?.file_bytes)?;
    Ok(format!(
        "data:{};base64,{}",
        asset.media_type,
        STANDARD.encode(bytes)
    ))
}

pub fn verify_inline(root: &Path, asset: &Asset) -> DataResult<()> {
    read_inline(root, asset, MAX_INLINE_BYTES).map(|_| ())
}

pub(crate) fn inline_asset_issues(
    root: Option<&Path>,
    digests: &BTreeSet<String>,
    assets: &[Asset],
) -> Vec<Issue> {
    digests
        .iter()
        .filter_map(|digest| {
            let Some(asset) = assets.iter().find(|asset| &asset.digest == digest) else {
                return Some(Issue::field("inline_image_missing", digest));
            };
            let status = match root {
                Some(root) => read_inline(root, asset, MAX_INLINE_BYTES).map(|_| ()),
                None => validate_inline_type(asset),
            };
            let code = match status {
                Ok(()) => return None,
                Err(DataError::FileLimit) => "inline_image_too_large",
                Err(_) => "inline_image_invalid",
            };
            Some(Issue::field(code, &asset.original_name))
        })
        .collect()
}

pub fn cleanup(db: &mut Connection, root: &Path) -> DataResult<usize> {
    let dir = directory(root)?;
    let removed = db.execute(&format!(
        "DELETE FROM attachment_blobs WHERE touched_at_ms < {} - ?1
        AND NOT EXISTS(SELECT 1 FROM template_draft_attachments WHERE digest=attachment_blobs.digest)
        AND NOT EXISTS(SELECT 1 FROM template_attachments WHERE digest=attachment_blobs.digest)
        AND NOT EXISTS(SELECT 1 FROM campaign_draft_attachments WHERE digest=attachment_blobs.digest)
        AND NOT EXISTS(SELECT 1 FROM campaign_revision_attachments WHERE digest=attachment_blobs.digest)
        AND NOT EXISTS(SELECT 1 FROM brand_profile_assets WHERE digest=attachment_blobs.digest)
        AND NOT EXISTS(SELECT 1 FROM signature_design_assets WHERE digest=attachment_blobs.digest)
        AND NOT EXISTS(SELECT 1 FROM sequence_step_assets WHERE digest=attachment_blobs.digest)",contacts::NOW),
        [ORPHAN_AGE_MS])?;
    // Drop unreachable DB records first. A crash can leave a file, never a broken reference.
    let mut exists =
        db.prepare_cached("SELECT EXISTS(SELECT 1 FROM attachment_blobs WHERE digest=?1)")?;
    for entry in fs::read_dir(&dir).map_err(|_| DataError::FileAccess)? {
        let entry = entry.map_err(|_| DataError::FileAccess)?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let staging = name
            .strip_suffix(".stage")
            .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok());
        if !staging && !digest_valid(name) {
            continue;
        }
        let info = fs::symlink_metadata(entry.path()).map_err(|_| DataError::FileAccess)?;
        if !unlinked(&info)
            || !info.is_file()
            || info
                .modified()
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_none_or(|age| age.as_millis() < ORPHAN_AGE_MS as u128)
        {
            continue;
        }
        if staging || !exists.query_row([name], |r| r.get::<_, bool>(0))? {
            fs::remove_file(entry.path()).map_err(|_| DataError::FileAccess)?;
        }
    }
    Ok(removed)
}

pub fn mime_bytes(size: u64) -> u64 {
    let base64 = size.div_ceil(3) * 4;
    base64 + base64.div_ceil(76) * 2
}

pub fn estimate(subject: &str, html: &str, plain: &str, assets: &[Asset]) -> u64 {
    4096 + mime_bytes(subject.len() as u64)
        + mime_bytes(html.len() as u64)
        + mime_bytes(plain.len() as u64)
        + assets
            .iter()
            .map(|a| 1024 + mime_bytes(a.bytes))
            .sum::<u64>()
}

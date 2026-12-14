use super::{now, reports};
use crate::{
    attachments,
    contacts::{DataError, DataResult},
};
use rusqlite::{
    Connection, OpenFlags,
    backup::{Backup, StepResult},
    params,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const VERSION: u32 = 1;
const MAX_ARCHIVE: u64 = 2 * 1024 * 1024 * 1024;
const MAX_MANIFEST: u64 = 16 * 1024 * 1024;
const MAX_ENTRIES: usize = 20_002;
const MAX_DIRECTORY: u64 = 4 * 1024 * 1024;
const DATABASE: &str = "workspace.sqlite3";
const MANIFEST: &str = "manifest.json";

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Manifest {
    format: u32,
    app_version: String,
    schema_version: i64,
    created_ms: i64,
    files: BTreeMap<String, Content>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Content {
    bytes: u64,
    sha256: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Created {
    pub entries: usize,
    pub bytes: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Restored {
    pub recovery_file: String,
    pub attachments: usize,
}

fn io<T>(result: io::Result<T>) -> DataResult<T> {
    result.map_err(|_| DataError::FileAccess)
}

fn copy_db(from: &Connection, to: &mut Connection) -> DataResult<()> {
    let backup = Backup::new(from, to)?;
    // The workspace lease excludes other writers for this operation.
    match backup.step(-1)? {
        StepResult::Done => Ok(()),
        StepResult::Busy | StepResult::Locked => Err(DataError::Busy),
        _ => Err(DataError::Unavailable),
    }
}

fn schema_version(db: &Connection) -> DataResult<i64> {
    Ok(
        db.query_row("SELECT max(version) FROM schema_migrations", [], |r| {
            r.get(0)
        })?,
    )
}

fn transfer(input: &mut impl Read, output: &mut impl Write, limit: u64) -> DataResult<Content> {
    let mut hash = Sha256::new();
    let mut read = 0u64;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let amount = io(input.read(&mut buf))?;
        if amount == 0 {
            break;
        }
        read += amount as u64;
        if read > limit {
            return Err(DataError::FileLimit);
        }
        let chunk = &buf[..amount];
        hash.update(chunk);
        io(output.write_all(chunk))?;
    }
    Ok(Content {
        bytes: read,
        sha256: crate::storage::digest_hex(&hash.finalize()),
    })
}

fn is_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn archive_digest(name: &str) -> Option<&str> {
    name.strip_prefix("assets/")
        .filter(|digest| is_digest(digest))
}

fn blobs(db: &Connection) -> DataResult<BTreeMap<String, u64>> {
    let mut statement =
        db.prepare("SELECT digest,bytes FROM attachment_blobs ORDER BY digest LIMIT ?1")?;
    let rows = statement
        .query_map([MAX_ENTRIES as i64], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64))
        })?
        .collect::<rusqlite::Result<BTreeMap<_, _>>>()?;
    if rows.len() > MAX_ENTRIES - 2
        || rows
            .iter()
            .any(|(digest, size)| !is_digest(digest) || !(1..=26_214_400).contains(size))
    {
        return Err(DataError::FileLimit);
    }
    Ok(rows)
}

fn archive_options() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)
}

fn validation<T>(result: Result<T, zip::result::ZipError>) -> DataResult<T> {
    result.map_err(|_| DataError::MalformedFile)
}

fn strip_credentials(db: &Connection) -> DataResult<()> {
    db.execute_batch("PRAGMA secure_delete=ON;
        UPDATE email_endpoints SET credential_slot=NULL,health='configured',last_verified_at_ms=NULL,
            last_test_at_ms=NULL,failure=NULL,capabilities='';
        DELETE FROM credential_cleanup;")?;
    Ok(())
}

pub fn create(db: &Connection, root: &Path, file: &mut File) -> DataResult<Created> {
    let staging = io(tempfile::tempdir_in(root))?;
    let db_path = staging.path().join(DATABASE);
    let mut snapshot = Connection::open(&db_path)?;
    copy_db(db, &mut snapshot)?;
    strip_credentials(&snapshot)?;
    // Rebuild the exported image so removed credential slots cannot survive on free pages.
    snapshot.execute_batch("PRAGMA journal_mode=DELETE; VACUUM;")?;
    let schema_version = schema_version(&snapshot)?;
    let assets = blobs(&snapshot)?;
    drop(snapshot);
    let directory = attachments::directory(root)?;
    let mut manifest = Manifest {
        format: VERSION,
        app_version: env!("CARGO_PKG_VERSION").into(),
        schema_version,
        created_ms: now(db)?,
        files: BTreeMap::new(),
    };
    let mut archive = ZipWriter::new(BufWriter::new(file));
    validation(archive.start_file(DATABASE, archive_options()))?;
    let content = transfer(&mut io(File::open(db_path))?, &mut archive, MAX_ARCHIVE)?;
    let mut bytes = content.bytes;
    manifest.files.insert(DATABASE.into(), content);
    for (digest, expected) in assets {
        if expected > MAX_ARCHIVE - bytes {
            return Err(DataError::FileLimit);
        }
        let mut source = attachments::read_safe(&directory.join(&digest))?;
        if io(source.metadata())?.len() != expected {
            return Err(DataError::MalformedFile);
        }
        let name = format!("assets/{digest}");
        validation(archive.start_file(&name, archive_options()))?;
        let content = transfer(&mut source, &mut archive, expected)?;
        if content.sha256 != digest || content.bytes != expected {
            return Err(DataError::MalformedFile);
        }
        bytes += content.bytes;
        manifest.files.insert(name, content);
    }
    validation(archive.start_file(MANIFEST, archive_options()))?;
    serde_json::to_writer(&mut archive, &manifest).map_err(|_| DataError::FileAccess)?;
    io(validation(archive.finish())?.flush())?;
    Ok(Created {
        entries: manifest.files.len(),
        bytes,
    })
}

fn schema_identity(db: &Connection) -> DataResult<Vec<String>> {
    let mut statement=db.prepare(
        "SELECT json_array(type,name,tbl_name,sql) FROM sqlite_schema ORDER BY type,name LIMIT 2049")?;
    let schema = statement
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if schema.len() > 2048 {
        return Err(DataError::MalformedFile);
    }
    let mut history=db.prepare("SELECT json_array(version,name,checksum) FROM schema_migrations ORDER BY version LIMIT 101")?;
    let history = history
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if history.len() > 100 {
        return Err(DataError::MalformedFile);
    }
    Ok(schema
        .into_iter()
        .chain(history)
        .map(|sql| sql.replace("\\r\\n", "\\n"))
        .collect())
}

fn verify_database(expected: &Connection, candidate: &Connection) -> DataResult<()> {
    candidate.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA cell_size_check=ON;")?;
    if schema_identity(candidate)? != schema_identity(expected)? {
        return Err(DataError::UnsupportedFile);
    }
    let integrity: String = candidate.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    let foreign_keys = candidate.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check LIMIT 1)",
        [],
        |r| r.get::<_, bool>(0),
    )?;
    if integrity != "ok" || foreign_keys {
        return Err(DataError::MalformedFile);
    }
    Ok(())
}

fn check_directory_limit(file: &mut File) -> DataResult<()> {
    // The V1 writer emits one volume with a ZIP32 directory and no archive comment.
    let mut end = [0; 22];
    let length = io(file.metadata())?.len();
    if length > MAX_ARCHIVE + MAX_MANIFEST {
        return Err(DataError::FileLimit);
    }
    let end_start = length
        .checked_sub(end.len() as u64)
        .ok_or(DataError::MalformedFile)?;
    io(file.seek(SeekFrom::Start(end_start)))?;
    io(file.read_exact(&mut end))?;
    if &end[..4] != b"PK\x05\x06"
        || end[4..8] != [0; 4]
        || end[20..] != [0; 2]
        || end[8..10] != end[10..12]
    {
        return Err(DataError::MalformedFile);
    }
    let count = u16::from_le_bytes([end[10], end[11]]) as usize;
    let size = u32::from_le_bytes(end[12..16].try_into().unwrap()) as u64;
    let start = u32::from_le_bytes(end[16..20].try_into().unwrap()) as u64;
    if count > MAX_ENTRIES || size > MAX_DIRECTORY {
        return Err(DataError::FileLimit);
    }
    if start + size != end_start || size < 46 * count as u64 {
        return Err(DataError::MalformedFile);
    }
    Ok(())
}

fn extract(mut file: File, path: &Path, current: &Connection) -> DataResult<BTreeMap<String, u64>> {
    check_directory_limit(&mut file)?;
    let mut archive = validation(ZipArchive::new(file))?;
    if archive.len() > MAX_ENTRIES {
        return Err(DataError::FileLimit);
    }
    validation(archive.validate_header_consistency())?;
    let mut names = BTreeSet::new();
    let mut total = 0u64;
    for i in 0..archive.len() {
        let entry = validation(archive.by_index(i))?;
        let decoded = validation(entry.name())?;
        let name = decoded.as_ref();
        if entry.enclosed_name().is_none()
            || !entry.is_file()
            || entry.is_symlink()
            || entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 != 0 && mode & 0o170000 != 0o100000)
            || (name != DATABASE && name != MANIFEST && archive_digest(name).is_none())
            || !names.insert(name.to_owned())
        {
            return Err(DataError::MalformedFile);
        }
        let limit = match name {
            MANIFEST => MAX_MANIFEST,
            DATABASE => MAX_ARCHIVE,
            _ => 26_214_400,
        };
        if entry.size() == 0 || entry.size() > limit {
            return Err(DataError::FileLimit);
        }
        if name != MANIFEST {
            total = total
                .checked_add(entry.size())
                .filter(|size| *size <= MAX_ARCHIVE)
                .ok_or(DataError::FileLimit)?;
        }
    }
    let manifest: Manifest = {
        let manifest = validation(archive.by_name(MANIFEST))?;
        serde_json::from_reader(manifest.take(MAX_MANIFEST + 1))
            .map_err(|_| DataError::MalformedFile)?
    };
    if manifest.format != VERSION || manifest.schema_version != schema_version(current)? {
        return Err(DataError::UnsupportedFile);
    }
    if !names.remove(MANIFEST)
        || !manifest.files.contains_key(DATABASE)
        || !names.iter().eq(manifest.files.keys())
    {
        return Err(DataError::MalformedFile);
    }
    let mut assets = BTreeMap::new();
    for (name, expected) in manifest.files {
        let digest = archive_digest(&name);
        let mut entry = validation(archive.by_name(&name))?;
        if expected.bytes != entry.size()
            || !is_digest(&expected.sha256)
            || digest.is_some_and(|digest| digest != expected.sha256)
        {
            return Err(DataError::MalformedFile);
        }
        let destination = path.join(digest.unwrap_or(DATABASE));
        let mut output = io(File::create_new(destination))?;
        let actual = transfer(&mut entry, &mut output, expected.bytes)?;
        if actual.sha256 != expected.sha256 || actual.bytes != expected.bytes {
            return Err(DataError::MalformedFile);
        }
        io(output.sync_all())?;
        if let Some(digest) = digest {
            assets.insert(digest.into(), expected.bytes);
        }
    }
    Ok(assets)
}

fn quiescent(db: &Connection) -> DataResult<()> {
    let safe=db.query_row("SELECT suspended=1 AND NOT EXISTS(SELECT 1 FROM delivery_jobs WHERE state='sending')
        AND NOT EXISTS(SELECT 1 FROM inbox_settings WHERE state='syncing') FROM dispatch_control WHERE singleton=1",[],|r|r.get::<_,bool>(0))?;
    if !safe {
        return Err(DataError::Busy);
    }
    Ok(())
}

fn prepare_restored(candidate: &mut Connection, current: &Connection) -> DataResult<()> {
    let at = now(current)?;
    strip_credentials(candidate)?;
    crate::delivery::recover(candidate, at)?;
    crate::sequences::recover(candidate, at)?;
    let revision_floor: i64 = current.query_row(
        "SELECT coalesce(max(revision),0) FROM email_accounts",
        [],
        |r| r.get(0),
    )?;
    let tx = candidate.transaction()?;
    tx.execute(
        "UPDATE email_accounts SET revision=max(revision,?1)+1",
        [revision_floor],
    )?;
    tx.execute_batch("UPDATE delivery_executions SET state='paused' WHERE state='active';
        UPDATE delivery_accounts SET paused=1,health='configured';
        UPDATE inbox_settings SET state='idle',poll_minutes=0,last_success_ms=NULL,run_started_ms=NULL,
            next_poll_ms=0,account_revision=NULL,generation=generation+1,failure=NULL;
        UPDATE inbox_mailboxes SET reset_pending=0,uid_validity=NULL,last_uid=0,high_water=NULL,
            coverage_from_ms=NULL,backfill_until=0,finished_generation=NULL;")?;
    {
        let mut read = current
            .prepare("SELECT email_key,email,reason,source,added_at_ms FROM suppressions")?;
        let mut rows = read.query([])?;
        let mut insert =
            tx.prepare("INSERT INTO suppressions VALUES(?1,?2,?3,?4,?5) ON CONFLICT DO NOTHING")?;
        while let Some(row) = rows.next()? {
            use rusqlite::types::ToSqlOutput::Borrowed;
            insert.execute(params![
                Borrowed(row.get_ref(0)?),
                Borrowed(row.get_ref(1)?),
                Borrowed(row.get_ref(2)?),
                Borrowed(row.get_ref(3)?),
                Borrowed(row.get_ref(4)?)
            ])?;
        }
    }
    {
        let mut read=current.prepare("SELECT message_id FROM delivery_jobs WHERE state IN ('accepted','bounced','uncertain')")?;
        let mut rows = read.query([])?;
        let mut cancel = tx.prepare(
            "UPDATE delivery_jobs SET state='cancelled',reason='restore_prior_submission'
            WHERE message_id=?1 AND state IN ('queued','scheduled','retry_wait')",
        )?;
        while let Some(row) = rows.next()? {
            cancel.execute([row.get::<_, String>(0)?])?;
        }
    }
    tx.commit()?;
    Ok(())
}

fn check_asset(path: &Path, name: &str, size: u64) -> DataResult<()> {
    let mut file = attachments::read_safe(path)?;
    let found = transfer(&mut file, &mut io::sink(), size)?;
    if found.bytes == size && found.sha256 == name {
        Ok(())
    } else {
        Err(DataError::MalformedFile)
    }
}

pub fn restore(
    db: &mut Connection,
    root: &Path,
    path: &Path,
    confirmed: bool,
) -> DataResult<Restored> {
    if !confirmed {
        return Err(DataError::InvalidInput);
    }
    quiescent(db)?;
    let work = io(tempfile::tempdir_in(root))?;
    let assets = extract(attachments::read_safe(path)?, work.path(), db)?;
    let db_path = work.path().join(DATABASE);
    let mut candidate = Connection::open_with_flags(
        &db_path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    verify_database(db, &candidate)?;
    if blobs(&candidate)? != assets {
        return Err(DataError::MalformedFile);
    }
    candidate.pragma_update(None, "foreign_keys", true)?;
    prepare_restored(&mut candidate, db)?;
    verify_database(db, &candidate)?;

    let recovery_path: PathBuf =
        root.join(format!("recovery-{}.pigeonbackup", uuid::Uuid::new_v4()));
    reports::publish(&recovery_path, |file| create(db, root, file))?;
    let directory = attachments::directory(root)?;
    for (digest, size) in &assets {
        let destination = directory.join(digest);
        match fs::symlink_metadata(&destination) {
            Ok(_) => check_asset(&destination, digest, *size)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                reports::publish(&destination, |file| {
                    let asset = transfer(
                        &mut attachments::read_safe(&work.path().join(digest))?,
                        file,
                        *size,
                    )?;
                    if asset.bytes != *size || asset.sha256 != *digest {
                        return Err(DataError::MalformedFile);
                    }
                    Ok(())
                })?;
            }
            Err(_) => return Err(DataError::FileAccess),
        }
    }
    // SQLite commits the destination backup atomically. Unreferenced blobs published before a
    // failed restore can be collected by the existing managed-file cleanup.
    db.flush_prepared_statement_cache();
    copy_db(&candidate, db)?;
    db.flush_prepared_statement_cache();
    Ok(Restored {
        recovery_file: recovery_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into(),
        attachments: assets.len(),
    })
}

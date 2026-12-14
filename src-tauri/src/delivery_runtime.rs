#[cfg(feature = "qa-fixtures")]
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use pigeon_core::{
    accounts::NativeCredentials,
    attachments,
    contacts::{DataError, DataResult},
    delivery::{
        self, Outcome,
        transport::{self, Submission},
    },
    storage::StorageError,
};
use tauri::{AppHandle, Manager};

use crate::workspace::Workspace;

pub struct Controlled {
    pub root: PathBuf,
    pub ca: Vec<u8>,
}

impl Controlled {
    #[cfg(not(feature = "qa-fixtures"))]
    pub fn from_args() -> Result<Option<Self>, StorageError> {
        Ok(None)
    }

    #[cfg(feature = "qa-fixtures")]
    pub fn from_args() -> Result<Option<Self>, StorageError> {
        let mut arguments = std::env::args_os().skip(1);
        let Some(flag) = arguments.next() else {
            return Ok(None);
        };
        if flag != "--controlled-workspace" {
            return Ok(None);
        }
        let input = arguments.next().ok_or(StorageError::StorageUnavailable)?;
        if arguments.next().is_some() {
            return Err(StorageError::StorageUnavailable);
        }
        let root = fs::canonicalize(input).map_err(|_| StorageError::StorageUnavailable)?;
        let temp =
            fs::canonicalize(std::env::temp_dir()).map_err(|_| StorageError::StorageUnavailable)?;
        if !root.is_dir()
            || root.parent() != Some(temp.as_path())
            || root
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_prefix("pigeon-delivery-"))
                .is_none_or(|suffix| uuid::Uuid::parse_str(suffix).is_err())
        {
            return Err(StorageError::StorageUnavailable);
        }
        let path =
            local_file(&root, "smtp-fixture-ca.pem").ok_or(StorageError::StorageUnavailable)?;
        let ca = bounded(&path, 64 * 1024).map_err(|_| StorageError::StorageUnavailable)?;
        // A controlled profile cannot fall back to ordinary SMTP if its CA is invalid.
        native_tls::Certificate::from_pem(&ca).map_err(|_| StorageError::StorageUnavailable)?;
        Ok(Some(Self { root, ca }))
    }
}

#[cfg(feature = "qa-fixtures")]
fn local_file(root: &Path, name: &str) -> Option<PathBuf> {
    let path = root.join(name);
    let actual = fs::canonicalize(&path).ok()?;
    if actual.parent() != Some(root) || actual.file_name() != path.file_name() || !actual.is_file()
    {
        return None;
    }
    Some(actual)
}

#[cfg(feature = "qa-fixtures")]
fn bounded(path: &Path, cap: usize) -> DataResult<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| DataError::FileAccess)?
        .take((cap + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| DataError::FileAccess)?;
    if bytes.len() > cap {
        return Err(DataError::FileLimit);
    }
    Ok(bytes)
}

#[derive(Clone)]
pub struct Dispatch {
    pub controlled: Option<Arc<Controlled>>,
    stop: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
}

impl Dispatch {
    pub fn new(controlled: Option<Controlled>) -> Self {
        Self {
            controlled: controlled.map(Arc::new),
            stop: Arc::new(AtomicBool::new(false)),
            failed: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn now(&self) -> DataResult<i64> {
        #[cfg(feature = "qa-fixtures")]
        if let Some(profile) = &self.controlled {
            let clock = profile.root.join("fixture-clock-ms.txt");
            if fs::symlink_metadata(&clock).is_ok() {
                let path = local_file(&profile.root, "fixture-clock-ms.txt")
                    .ok_or(DataError::FileAccess)?;
                let value = bounded(&path, 32)?;
                let ms: i64 = std::str::from_utf8(&value)
                    .map_err(|_| DataError::InvalidInput)?
                    .trim()
                    .parse()
                    .map_err(|_| DataError::InvalidInput)?;
                if !(946_684_800_000..=4_102_444_800_000).contains(&ms) {
                    return Err(DataError::InvalidInput);
                }
                return Ok(ms);
            }
        }
        i64::try_from(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| DataError::Unavailable)?
                .as_millis(),
        )
        .map_err(|_| DataError::Unavailable)
    }

    #[cfg(feature = "qa-fixtures")]
    pub fn fixture(&self, name: &str) -> Option<PathBuf> {
        if !matches!(
            name,
            "fixture-contacts.xlsx" | "fixture-proposal.pdf" | "fixture-inline.png"
        ) {
            return None;
        }
        local_file(&self.controlled.as_ref()?.root, name)
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }

    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    pub fn start(&self, app: AppHandle) -> std::io::Result<()> {
        let service = self.clone();
        thread::Builder::new()
            .name("pigeon-dispatch".into())
            .spawn(move || {
                let owner = uuid::Uuid::new_v4().to_string();
                while !service.stop.load(Ordering::Acquire) {
                    match service.run_one(&app, &owner) {
                        Ok(true) => {}
                        Ok(false) => thread::sleep(Duration::from_millis(250)),
                        Err(_) => {
                            service.failed.store(true, Ordering::Release);
                            if let Ok(now) = service.now() {
                                let _ = app
                                    .state::<Workspace>()
                                    .with_data(|db| delivery::set_suspended(db, true, true, now));
                            }
                            break;
                        }
                    }
                }
            })?;
        Ok(())
    }

    fn run_one(&self, app: &AppHandle, owner: &str) -> DataResult<bool> {
        let workspace = app.state::<Workspace>();
        let now = self.now()?;
        let claim = match workspace.with_data(|db| delivery::claim(db, owner, now)) {
            Ok(Some(claim)) => claim,
            Ok(None) | Err(DataError::Busy) => return Ok(false),
            Err(error) => return Err(error),
        };
        let finish =
            |outcome| workspace.with_data(|db| delivery::finish(db, &claim, &outcome, self.now()?));
        let now = self.now()?;
        if self.stop.load(Ordering::Acquire) {
            workspace.with_data(|db| delivery::defer(db, &claim, now, "application_closing"))?;
            return Ok(false);
        }
        if workspace.with_data(|db| pigeon_core::sequences::is_followup(db, claim.job_id))? {
            let _ = crate::inbox_commands::refresh(app, claim.account_id);
            if !workspace.with_data(|db| delivery::inbox_ready(db, &claim, self.now()?))? {
                return Ok(true);
            }
        }
        let (material, root) = match workspace.with_files(|db, root| {
            Ok((
                transport::material(db, &NativeCredentials, &claim, root)?,
                root.to_owned(),
            ))
        }) {
            Ok(data) => data,
            Err(
                DataError::Conflict
                | DataError::NotFound
                | DataError::CredentialRequired
                | DataError::CredentialUnavailable,
            ) => {
                finish(Outcome::Failed {
                    reason: "account_configuration_or_credential",
                    code: None,
                    pause_account: true,
                })?;
                return Ok(true);
            }
            Err(DataError::InvalidField | DataError::InvalidEmail) => {
                finish(Outcome::Failed {
                    reason: "frozen_message_invalid",
                    code: None,
                    pause_account: false,
                })?;
                return Ok(true);
            }
            Err(error) => return Err(error),
        };
        let message = match transport::compose_with_thread(
            &claim,
            &material.content,
            &root,
            &material.limits,
            material.thread.as_ref(),
        ) {
            Ok(message) => message,
            Err(error) => {
                let reason = match error {
                    DataError::FileAccess => "attachment_integrity_failed",
                    DataError::FileLimit => "message_or_attachment_limit",
                    _ => "frozen_message_invalid",
                };
                finish(Outcome::Failed {
                    reason,
                    code: None,
                    pause_account: false,
                })?;
                return Ok(true);
            }
        };
        let test_root = self.controlled.as_ref().map(|p| p.ca.as_slice());
        let result = transport::submit(
            &material.endpoint,
            &material.password,
            &message,
            test_root,
            || {
                // Verify the managed files again just before the serialized authorization.
                if material
                    .content
                    .assets
                    .iter()
                    .any(|asset| attachments::verify(&root, asset).is_err())
                {
                    finish(Outcome::Failed {
                        reason: "attachment_integrity_failed",
                        code: None,
                        pause_account: false,
                    })?;
                    return Ok(false);
                }
                workspace.with_data(|db| {
                    let now = self.now()?;
                    if self.stop.load(Ordering::Acquire) {
                        delivery::defer(db, &claim, now, "application_closing")?;
                        return Ok(false);
                    }
                    let revision = db.query_row(
                        "SELECT revision FROM email_accounts WHERE id=?1",
                        [claim.account_id],
                        |r| r.get::<_, i64>(0),
                    );
                    if let Ok(revision) = revision
                        && revision != material.account_revision
                    {
                        delivery::defer(db, &claim, now, "account_changed_before_submission")?;
                        return Ok(false);
                    }
                    delivery::begin_submission(
                        db,
                        &claim,
                        now,
                        message.bytes().len() as u64,
                        message.largest_file_bytes,
                    )
                })
            },
        );
        match result {
            Ok(Submission::Deferred) => {}
            Ok(Submission::Finished(outcome)) => finish(outcome)?,
            Err(DataError::Tls) => finish(Outcome::Failed {
                reason: "smtp_tls_validation",
                code: None,
                pause_account: true,
            })?,
            Err(error) => return Err(error),
        }
        Ok(true)
    }
}

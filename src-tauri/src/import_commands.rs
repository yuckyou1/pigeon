use crate::phase2::data;
use pigeon_core::{
    contacts::{DataError, DataResult},
    imports::{
        self, ImportFile, MAX_BYTES, Plan, Preview, Progress, Receipt, Table, WorkbookOptions,
    },
};
use serde::Serialize;
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::PathBuf,
    sync::{Arc, Mutex, atomic::Ordering},
};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

#[derive(Default)]
pub struct ImportState(Mutex<Option<Session>>);
struct Session {
    id: String,
    file: ImportFile,
    bytes: Arc<Vec<u8>>,
    table: Option<Arc<Table>>,
    approved: Option<Plan>,
    progress: Option<Arc<Progress>>,
}

impl ImportState {
    fn use_session<T>(
        &self,
        id: &str,
        operation: impl FnOnce(&mut Session) -> DataResult<T>,
    ) -> DataResult<T> {
        let mut session = self.0.lock().map_err(|_| DataError::Unavailable)?;
        let session = session
            .as_mut()
            .filter(|session| session.id == id)
            .ok_or(DataError::NotFound)?;
        operation(session)
    }
}

#[derive(Serialize)]
pub struct Chosen {
    pub id: String,
    #[serde(flatten)]
    pub file: ImportFile,
}
#[derive(Serialize)]
pub struct Columns {
    pub headers: Vec<String>,
    pub suggestions: Vec<String>,
    pub samples: Vec<Vec<String>>,
    pub rows: usize,
    pub warnings: Vec<&'static str>,
}
#[derive(Serialize)]
pub struct ImportProgress {
    pub processed: usize,
    pub total: usize,
}

pub fn pick_spreadsheet(app: &AppHandle, contact_file: bool) -> DataResult<PathBuf> {
    #[cfg(feature = "qa-fixtures")]
    if contact_file
        && let Some(path) = app
            .try_state::<crate::delivery_runtime::Dispatch>()
            .and_then(|dispatch| dispatch.fixture("fixture-contacts.xlsx"))
    {
        return Ok(path);
    }
    #[cfg(feature = "qa-fixtures")]
    if contact_file && let Some(path) = crate::qa::fixture_file("PIGEON_QA_SHEET") {
        return Ok(path);
    }
    let picker = app.dialog().file().set_title(if contact_file {
        "Choose a contact spreadsheet"
    } else {
        "Choose a suppression CSV"
    });
    let picker = if contact_file {
        picker.add_filter("Contact spreadsheet", &["csv", "xlsx"])
    } else {
        picker.add_filter("CSV", &["csv"])
    };
    let window = app
        .get_webview_window("main")
        .ok_or(DataError::Unavailable)?;
    picker
        .set_parent(&window)
        .blocking_pick_file()
        .ok_or(DataError::Cancelled)?
        .into_path()
        .map_err(|_| DataError::FileAccess)
}

pub fn read_selected(path: &std::path::Path) -> DataResult<Vec<u8>> {
    let file = File::open(path).map_err(|_| DataError::FileAccess)?;
    let metadata = file.metadata().map_err(|_| DataError::FileAccess)?;
    if !metadata.is_file() {
        return Err(DataError::FileAccess);
    }
    if metadata.len() > MAX_BYTES as u64 {
        return Err(DataError::FileLimit);
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| DataError::FileAccess)?;
    if bytes.len() > MAX_BYTES {
        return Err(DataError::FileLimit);
    }
    Ok(bytes)
}

pub fn write_selected(app: &AppHandle, name: &str, bytes: &[u8]) -> DataResult<()> {
    #[cfg(feature = "qa-fixtures")]
    if std::env::var_os("PIGEON_QA_AUTO_SAVE").is_some() {
        let path = crate::qa::profile()
            .ok_or(DataError::FileAccess)?
            .join(name);
        return create_export(path, bytes);
    }
    let window = app
        .get_webview_window("main")
        .ok_or(DataError::Unavailable)?;
    let picker = app.dialog().file();
    let picker = if name.ends_with(".json") {
        picker.add_filter("JSON", &["json"])
    } else {
        picker.add_filter("CSV", &["csv"])
    };
    let path = picker
        .set_file_name(name)
        .set_parent(&window)
        .blocking_save_file()
        .ok_or(DataError::Cancelled)?
        .into_path()
        .map_err(|_| DataError::FileAccess)?;
    create_export(path, bytes)
}

fn create_export(path: PathBuf, bytes: &[u8]) -> DataResult<()> {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                DataError::Conflict
            } else {
                DataError::FileAccess
            }
        })?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| DataError::FileAccess)
}

#[tauri::command]
pub async fn import_select(app: AppHandle) -> DataResult<Chosen> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = pick_spreadsheet(&app, true)?;
        let bytes = read_selected(&path)?;
        let file = ImportFile::identify(
            &path
                .file_name()
                .ok_or(DataError::FileAccess)?
                .to_string_lossy(),
            &bytes,
        )?;
        let state = app.state::<ImportState>();
        let mut current = state.0.lock().map_err(|_| DataError::Unavailable)?;
        if current
            .as_ref()
            .is_some_and(|session| session.progress.is_some())
        {
            return Err(DataError::Busy);
        }
        let id = uuid::Uuid::new_v4().to_string();
        *current = Some(Session {
            id: id.clone(),
            file: file.clone(),
            bytes: Arc::new(bytes),
            table: None,
            approved: None,
            progress: None,
        });
        Ok(Chosen { id, file })
    })
    .await
    .map_err(|_| DataError::Unavailable)?
}

#[tauri::command]
pub async fn import_columns(
    app: AppHandle,
    id: String,
    options: WorkbookOptions,
) -> DataResult<Columns> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<ImportState>();
        let (file, bytes) = state.use_session(&id, |session| {
            if session.progress.is_some() {
                return Err(DataError::Busy);
            }
            session.table = None;
            session.approved = None;
            Ok((session.file.clone(), Arc::clone(&session.bytes)))
        })?;
        let table = Arc::new(Table::load(&file, &bytes, options)?);
        let columns = Columns {
            headers: table.headers.clone(),
            suggestions: imports::suggestions(&table.headers),
            samples: table.samples(),
            rows: table.count(),
            warnings: table.warnings.clone(),
        };
        state.use_session(&id, |session| {
            if session.table.is_some() || session.progress.is_some() {
                return Err(DataError::Busy);
            }
            session.table = Some(table);
            Ok(columns)
        })
    })
    .await
    .map_err(|_| DataError::Unavailable)?
}

#[tauri::command]
pub async fn import_preview(app: AppHandle, id: String, plan: Plan) -> DataResult<Preview> {
    let table = app.state::<ImportState>().use_session(&id, |session| {
        if session.progress.is_some() {
            return Err(DataError::Busy);
        }
        session.approved = None;
        session.table.clone().ok_or(DataError::PreviewRequired)
    })?;
    let preview_table = Arc::clone(&table);
    let preview_plan = plan.clone();
    let preview = data(app.clone(), move |db| {
        imports::preview(db, &preview_table, &preview_plan)
    })
    .await?;
    app.state::<ImportState>().use_session(&id, |session| {
        if !session
            .table
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &table))
        {
            return Err(DataError::PreviewRequired);
        }
        session.approved = Some(plan);
        Ok(preview)
    })
}

#[tauri::command]
pub async fn import_commit(app: AppHandle, id: String, plan: Plan) -> DataResult<Receipt> {
    if id.len() > 36 {
        return Err(DataError::InvalidInput);
    }
    let receipt_id = id.clone();
    if let Some(receipt) = data(app.clone(), move |db| imports::receipt(db, &receipt_id)).await? {
        return Ok(receipt);
    }
    let (file, table, progress) = app.state::<ImportState>().use_session(&id, |session| {
        if session.progress.is_some() {
            return Err(DataError::Busy);
        }
        if session.approved.as_ref() != Some(&plan) {
            return Err(DataError::PreviewRequired);
        }
        let table = session.table.clone().ok_or(DataError::PreviewRequired)?;
        let progress = Arc::new(Progress::default());
        progress.total.store(table.count(), Ordering::Relaxed);
        session.progress = Some(Arc::clone(&progress));
        Ok((session.file.clone(), table, progress))
    })?;
    let operation = id.clone();
    let result = data(app.clone(), move |db| {
        imports::commit(db, &operation, &file, &table, &plan, &progress)
    })
    .await;
    app.state::<ImportState>().use_session(&id, |session| {
        session.progress = None;
        if result.is_ok() {
            session.bytes = Arc::new(Vec::new());
            session.table = None;
            session.approved = None;
        }
        Ok(())
    })?;
    result
}

#[tauri::command]
pub fn import_cancel(state: tauri::State<'_, ImportState>, id: String) -> DataResult<()> {
    let mut current = state.0.lock().map_err(|_| DataError::Unavailable)?;
    let session = current
        .as_ref()
        .filter(|session| session.id == id)
        .ok_or(DataError::NotFound)?;
    if let Some(progress) = &session.progress {
        progress.cancelled.store(true, Ordering::Relaxed);
    } else {
        *current = None;
    }
    Ok(())
}

#[tauri::command]
pub fn import_progress(
    state: tauri::State<'_, ImportState>,
    id: String,
) -> DataResult<Option<ImportProgress>> {
    state.use_session(&id, |session| {
        Ok(session.progress.as_ref().map(|progress| ImportProgress {
            processed: progress.processed.load(Ordering::Relaxed),
            total: progress.total.load(Ordering::Relaxed),
        }))
    })
}

#[tauri::command]
pub async fn import_error_report(app: AppHandle, id: String) -> DataResult<()> {
    if id.len() > 36 {
        return Err(DataError::InvalidInput);
    }
    let bytes = data(app.clone(), move |db| imports::error_report(db, &id)).await?;
    tauri::async_runtime::spawn_blocking(move || {
        write_selected(&app, "pigeon-import-errors.csv", &bytes)
    })
    .await
    .map_err(|_| DataError::Unavailable)?
}

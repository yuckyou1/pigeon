use crate::{
    import_commands::{pick_spreadsheet, read_selected, write_selected},
    phase2::data,
};
use pigeon_core::{
    contacts::{DataError, DataResult},
    suppression::{self, ImportSummary, Page, Query},
};
use tauri::AppHandle;

#[tauri::command]
pub async fn suppression_list(app: AppHandle, input: Query) -> DataResult<Page> {
    data(app, move |db| suppression::list(db, input)).await
}
#[tauri::command]
pub async fn suppression_add(app: AppHandle, email: String, reason: String) -> DataResult<bool> {
    data(app, move |db| suppression::add(db, &email, &reason)).await
}
#[tauri::command]
pub async fn suppression_remove(app: AppHandle, email: String, confirmed: bool) -> DataResult<()> {
    data(app, move |db| suppression::remove(db, &email, confirmed)).await
}
#[tauri::command]
pub async fn suppression_import(app: AppHandle) -> DataResult<ImportSummary> {
    let picker = app.clone();
    let parsed = tauri::async_runtime::spawn_blocking(move || {
        let path = pick_spreadsheet(&picker, false)?;
        if !path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("csv"))
        {
            return Err(DataError::UnsupportedFile);
        }
        suppression::parse_csv(&read_selected(&path)?)
    })
    .await
    .map_err(|_| DataError::Unavailable)??;
    data(app, move |db| suppression::import(db, parsed)).await
}
#[tauri::command]
pub async fn suppression_export(app: AppHandle) -> DataResult<()> {
    let bytes = data(app.clone(), |db| suppression::export(db)).await?;
    tauri::async_runtime::spawn_blocking(move || {
        write_selected(&app, "pigeon-suppression.csv", &bytes)
    })
    .await
    .map_err(|_| DataError::Unavailable)?
}

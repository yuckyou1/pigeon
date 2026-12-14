use crate::{phase2::data, workspace::Workspace};
use pigeon_core::{
    contacts::{DataError, DataResult},
    operations::{self as ops, agenda, analytics, backup, reports},
};
use std::{path::PathBuf, sync::Mutex};
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

#[derive(Default)]
pub struct FileActions {
    preview: Mutex<Option<reports::Query>>,
    running: Mutex<()>,
}

fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

#[tauri::command]
pub async fn ops_preferences<R: Runtime>(app: AppHandle<R>) -> DataResult<ops::Preferences> {
    data(app, |db| ops::preferences(db)).await
}

#[tauri::command]
pub async fn ops_save_preferences(
    app: AppHandle,
    input: ops::Preferences,
) -> DataResult<ops::Preferences> {
    data(app, move |db| ops::save_preferences(db, input)).await
}

#[tauri::command]
pub async fn ops_stages(app: AppHandle) -> DataResult<Vec<ops::Stage>> {
    data(app, |db| ops::stages(db)).await
}

#[tauri::command]
pub async fn ops_save_stage(
    app: AppHandle,
    id: Option<i64>,
    name: String,
    position: i64,
) -> DataResult<Vec<ops::Stage>> {
    data(app, move |db| ops::save_stage(db, id, &name, position)).await
}

#[tauri::command]
pub async fn ops_leads(app: AppHandle, input: ops::LeadQuery) -> DataResult<ops::LeadPage> {
    data(app, move |db| ops::leads(db, input)).await
}

#[tauri::command]
pub async fn ops_board(app: AppHandle, input: ops::LeadQuery) -> DataResult<Vec<ops::Column>> {
    data(app, move |db| ops::board(db, input)).await
}

#[tauri::command]
pub async fn ops_lead_detail(app: AppHandle, id: i64) -> DataResult<ops::LeadDetail> {
    data(app, move |db| ops::lead_detail(db, id)).await
}

#[tauri::command]
pub async fn ops_save_lead(app: AppHandle, input: ops::LeadInput) -> DataResult<ops::LeadDetail> {
    data(app, move |db| ops::save_lead(db, input)).await
}

#[tauri::command]
pub async fn ops_move_leads(
    app: AppHandle,
    leads: Vec<ops::LeadRevision>,
    stage_id: i64,
) -> DataResult<()> {
    data(app, move |db| ops::move_leads(db, leads, stage_id)).await
}

#[tauri::command]
pub async fn ops_link_lead(
    app: AppHandle,
    id: i64,
    campaign_id: Option<i64>,
    conversation_id: Option<i64>,
) -> DataResult<ops::LeadDetail> {
    data(app, move |db| {
        ops::link_lead(db, id, campaign_id, conversation_id)
    })
    .await
}

#[tauri::command]
pub async fn ops_add_note(app: AppHandle, id: i64, body: String) -> DataResult<ops::LeadDetail> {
    data(app, move |db| ops::add_note(db, id, &body)).await
}

#[tauri::command]
pub async fn ops_set_value(
    app: AppHandle,
    id: i64,
    kind: String,
    currency: String,
    amount: Option<String>,
) -> DataResult<ops::LeadDetail> {
    data(app, move |db| {
        ops::set_value(db, id, &kind, &currency, amount.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn ops_saved_views(app: AppHandle) -> DataResult<Vec<serde_json::Value>> {
    data(app, |db| ops::saved_views(db)).await
}

#[tauri::command]
pub async fn ops_save_view(app: AppHandle, name: String, input: ops::LeadQuery) -> DataResult<()> {
    data(app, move |db| ops::save_view(db, &name, input)).await
}

#[tauri::command]
pub async fn ops_delete_view(app: AppHandle, id: i64) -> DataResult<()> {
    data(app, move |db| ops::delete_view(db, id)).await
}

#[tauri::command]
pub async fn ops_save_task(app: AppHandle, input: agenda::TaskInput) -> DataResult<agenda::Task> {
    data(app, move |db| agenda::save_task(db, input)).await
}

#[tauri::command]
pub async fn ops_tasks(
    app: AppHandle,
    group: agenda::TaskGroup,
    offset: u32,
) -> DataResult<agenda::TaskPage> {
    data(app, move |db| agenda::tasks(db, group, offset, now())).await
}

#[tauri::command]
pub async fn ops_due_reminders(app: AppHandle) -> DataResult<Vec<agenda::Task>> {
    data(app, move |db| agenda::due_reminders(db, now())).await
}

#[tauri::command]
pub async fn ops_dismiss_reminder(app: AppHandle, id: i64, revision: i64) -> DataResult<()> {
    data(app, move |db| {
        agenda::dismiss_reminder(db, id, revision, now())
    })
    .await
}

#[tauri::command]
pub async fn ops_save_meeting(
    app: AppHandle,
    input: agenda::MeetingInput,
) -> DataResult<agenda::Meeting> {
    data(app, move |db| agenda::save_meeting(db, input)).await
}

#[tauri::command]
pub async fn ops_analytics(
    app: AppHandle,
    input: analytics::Query,
) -> DataResult<analytics::Analytics> {
    data(app, move |db| analytics::analytics(db, input, now())).await
}

#[tauri::command]
pub async fn ops_overview(app: AppHandle) -> DataResult<analytics::Overview> {
    data(app, move |db| analytics::overview(db, now())).await
}

#[tauri::command]
pub async fn ops_delivery_job(
    app: AppHandle,
    campaign_id: i64,
    job_id: i64,
) -> DataResult<serde_json::Value> {
    data(app, move |db| {
        analytics::delivery_job(db, campaign_id, job_id)
    })
    .await
}

#[tauri::command]
pub async fn ops_filter_options(app: AppHandle) -> DataResult<serde_json::Value> {
    data(app, |db| reports::filter_options(db)).await
}

#[tauri::command]
pub fn ops_report_definitions() -> Vec<reports::Definition> {
    reports::definitions()
}

#[tauri::command]
pub async fn ops_report_preview(
    app: AppHandle,
    input: reports::Query,
) -> DataResult<reports::Preview> {
    files(app, move |app, state| {
        let mut approved = state.preview.lock().map_err(|_| DataError::Unavailable)?;
        *approved = None;
        let result = app
            .state::<Workspace>()
            .with_data(|db| reports::preview(db, &input))?;
        *approved = Some(input);
        Ok(result)
    })
    .await
}

async fn files<T: Send + 'static>(
    app: AppHandle,
    operation: impl FnOnce(&AppHandle, &FileActions) -> DataResult<T> + Send + 'static,
) -> DataResult<T> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<FileActions>();
        let _lease = state.running.try_lock().map_err(|_| DataError::Busy)?;
        operation(&app, &state)
    })
    .await
    .map_err(|_| DataError::Unavailable)?
}

fn save_picker(app: &AppHandle, name: &str, format: &str, label: &str) -> DataResult<PathBuf> {
    let window = app
        .get_webview_window("main")
        .ok_or(DataError::Unavailable)?;
    app.dialog()
        .file()
        .set_parent(&window)
        .set_file_name(name)
        .add_filter(label, &[format])
        .blocking_save_file()
        .ok_or(DataError::Cancelled)?
        .into_path()
        .map_err(|_| DataError::FileAccess)
}

fn confirm(app: &AppHandle, title: &str, body: &str) -> DataResult<()> {
    let window = app
        .get_webview_window("main")
        .ok_or(DataError::Unavailable)?;
    if !app
        .dialog()
        .message(body)
        .title(title)
        .parent(&window)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancel)
        .blocking_show()
    {
        return Err(DataError::Cancelled);
    }
    Ok(())
}

#[tauri::command]
pub async fn ops_report_export(
    app: AppHandle,
    input: reports::Query,
    format: reports::Format,
) -> DataResult<usize> {
    files(app,move |app,state| {
        if state.preview.lock().map_err(|_|DataError::Unavailable)?.as_ref()!=Some(&input) {
            return Err(DataError::PreviewRequired);
        }
        if input.include_private {
            confirm(app,"Export private reply text","This file will contain private email reply text. Choose a private local destination and only share the file with people authorized to read those replies.")?;
        }
        let extension=format.extension();
        let selected=save_picker(app,&format!("pigeon-report.{extension}"),extension,"Pigeon report")?;
        app.state::<Workspace>().with_files(|db,root| {
            let path=reports::selected_path(&selected,root,extension)?;
            reports::publish(&path,|file|reports::write(db,&input,format,file))
        })
    }).await
}

#[tauri::command]
pub async fn ops_export_meeting(app: AppHandle, id: i64) -> DataResult<()> {
    files(app, move |app, _| {
        let workspace = app.state::<Workspace>();
        let bytes = workspace.with_data(|db| agenda::ics(db, id))?;
        let selected = save_picker(app, "pigeon-meeting.ics", "ics", "iCalendar")?;
        workspace.with_files(|_, root| {
            let path = reports::selected_path(&selected, root, "ics")?;
            reports::publish(&path, |file| {
                std::io::Write::write_all(file, &bytes).map_err(|_| DataError::FileAccess)
            })
        })
    })
    .await
}

#[tauri::command]
pub async fn ops_backup_create(app: AppHandle) -> DataResult<backup::Created> {
    files(app, move |app, _| {
        confirm(
            app,
            "Create an unencrypted backup?",
            "This archive will contain private workspace records, emails, and attachments in plaintext. Choose a destination that only authorized users can access.",
        )?;
        let selected = save_picker(
            app,
            "pigeon-workspace.pigeonbackup",
            "pigeonbackup",
            "Pigeon backup",
        )?;
        app.state::<Workspace>().with_files(|db, root| {
            let path = reports::selected_path(&selected, root, "pigeonbackup")?;
            reports::publish(&path, |file| backup::create(db, root, file))
        })
    })
    .await
}

#[tauri::command]
pub async fn ops_backup_restore(app: AppHandle) -> DataResult<backup::Restored> {
    files(app,move |app,state| {
        let window=app.get_webview_window("main").ok_or(DataError::Unavailable)?;
        let selection=app.dialog().file().set_parent(&window).add_filter("Pigeon backup",&["pigeonbackup"])
            .blocking_pick_file().ok_or(DataError::Cancelled)?.into_path().map_err(|_|DataError::FileAccess)?;
        if !selection.extension().and_then(|value|value.to_str()).is_some_and(|value|value.eq_ignore_ascii_case("pigeonbackup")) {
            return Err(DataError::UnsupportedFile);
        }
        confirm(app,"Replace this Pigeon workspace?","This replaces the current workspace with the selected backup. Pigeon first saves a recovery backup locally. Dispatch, campaigns, and sender accounts will be paused. Re-enter and verify account credentials and verify inbox coverage before resuming.")?;
        let mut preview=state.preview.lock().map_err(|_|DataError::Unavailable)?;
        let result=app.state::<Workspace>().with_files(|db,root|backup::restore(db,root,&selection,true))?;
        *preview=None;
        Ok(result)
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use pigeon_core::storage::StorageError;
    use tauri::{
        WebviewWindowBuilder,
        ipc::{CallbackFn, InvokeBody},
        test::{INVOKE_KEY, get_ipc_response, mock_builder},
        webview::InvokeRequest,
    };

    #[test]
    fn operations_require_the_local_main_webview() {
        let app = mock_builder()
            .manage(Workspace::new(Err(StorageError::StorageUnavailable)))
            .invoke_handler(tauri::generate_handler![
                ops_preferences,
                ops_report_definitions
            ])
            .build(tauri::generate_context!())
            .unwrap();
        let main = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let other = WebviewWindowBuilder::new(&app, "unprivileged", Default::default())
            .build()
            .unwrap();
        let local = if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        };
        let request = |origin: &str| InvokeRequest {
            cmd: "ops_report_definitions".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: origin.parse().unwrap(),
            body: InvokeBody::default(),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        };
        assert!(get_ipc_response(&main, request(local)).is_ok());
        assert!(get_ipc_response(&other, request(local)).is_err());
        assert!(get_ipc_response(&main, request("https://example.invalid")).is_err());
    }
}

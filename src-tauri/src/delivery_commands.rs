use pigeon_core::{
    contacts::{DataError, DataResult},
    delivery::{
        self, Attempt, Confirmation, Controls, Event, Execution, ExecutionAction, Job, JobQuery,
        LaunchPreview, Resolution,
    },
};
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};

use crate::{delivery_runtime::Dispatch, import_commands::write_selected, phase2::data};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    #[serde(flatten)]
    control: Controls,
    worker_fault: bool,
    controlled: bool,
}

#[tauri::command]
pub async fn delivery_status<R: Runtime>(app: AppHandle<R>) -> DataResult<Status> {
    let state = app.state::<Dispatch>();
    let (worker_fault, controlled) = (state.failed(), state.controlled.is_some());
    data(app, move |db| {
        Ok(Status {
            control: delivery::control(db)?,
            worker_fault,
            controlled,
        })
    })
    .await
}

#[tauri::command]
pub async fn delivery_set_suspended<R: Runtime>(
    app: AppHandle<R>,
    suspended: bool,
    confirmed: bool,
) -> DataResult<Controls> {
    let state = app.state::<Dispatch>().inner().clone();
    data(app, move |db| {
        if !suspended && state.failed() {
            return Err(DataError::Unavailable);
        }
        delivery::set_suspended(db, suspended, confirmed, state.now()?)
    })
    .await
}

#[tauri::command]
pub async fn delivery_launch_preview(
    app: AppHandle,
    campaign_id: i64,
    revision_id: i64,
) -> DataResult<LaunchPreview> {
    let state = app.state::<Dispatch>().inner().clone();
    data(app, move |db| {
        delivery::launch_preview(
            db,
            campaign_id,
            revision_id,
            state.now()?,
            state.controlled.is_some(),
        )
    })
    .await
}

#[tauri::command]
pub async fn delivery_launch(app: AppHandle, input: Confirmation) -> DataResult<i64> {
    let state = app.state::<Dispatch>().inner().clone();
    data(app, move |db| {
        delivery::launch(db, &input, state.now()?, state.controlled.is_some())
    })
    .await
}

#[tauri::command]
pub async fn delivery_executions(
    app: AppHandle,
    campaign_id: i64,
    offset: u32,
) -> DataResult<Vec<Execution>> {
    let state = app.state::<Dispatch>().inner().clone();
    data(app, move |db| {
        delivery::executions(db, campaign_id, offset, state.now()?)
    })
    .await
}

#[tauri::command]
pub async fn delivery_jobs(app: AppHandle, input: JobQuery) -> DataResult<Vec<Job>> {
    data(app, move |db| delivery::jobs(db, &input)).await
}

#[tauri::command]
pub async fn delivery_attempts(
    app: AppHandle,
    job_id: i64,
    before: Option<i64>,
) -> DataResult<Vec<Attempt>> {
    data(app, move |db| delivery::attempt_history(db, job_id, before)).await
}

#[tauri::command]
pub async fn delivery_execution_action(
    app: AppHandle,
    id: i64,
    expected: String,
    action: ExecutionAction,
) -> DataResult<()> {
    let state = app.state::<Dispatch>().inner().clone();
    data(app, move |db| {
        delivery::execution_action(db, id, &expected, action, state.now()?)
    })
    .await
}

#[tauri::command]
pub async fn delivery_account_pause(
    app: AppHandle,
    account_id: i64,
    paused: bool,
) -> DataResult<()> {
    let state = app.state::<Dispatch>().inner().clone();
    data(app, move |db| {
        delivery::set_account_pause(db, account_id, paused, state.now()?)
    })
    .await
}

#[tauri::command]
pub async fn delivery_resolve(
    app: AppHandle,
    job_id: i64,
    expected: String,
    action: Resolution,
    confirmed: bool,
) -> DataResult<()> {
    let state = app.state::<Dispatch>().inner().clone();
    data(app, move |db| {
        delivery::resolve(db, job_id, &expected, action, confirmed, state.now()?)
    })
    .await
}

#[tauri::command]
pub async fn operational_events(
    app: AppHandle,
    before: Option<i64>,
    category: Option<String>,
    search: String,
) -> DataResult<Vec<Event>> {
    data(app, move |db| {
        delivery::events(db, before, category.as_deref(), &search, false)
    })
    .await
}

#[tauri::command]
pub async fn operational_export(app: AppHandle) -> DataResult<()> {
    let events = data(app.clone(), move |db| {
        delivery::events(db, None, None, "", true)
    })
    .await?;
    let bytes = serde_json::to_vec_pretty(
        &serde_json::json!({"format":"pigeon-diagnostics-1","events":events}),
    )
    .map_err(|_| DataError::Unavailable)?;
    tauri::async_runtime::spawn_blocking(move || {
        write_selected(&app, "pigeon-diagnostics.json", &bytes)
    })
    .await
    .map_err(|_| DataError::Unavailable)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Workspace;
    use pigeon_core::storage::Profile;
    use tauri::{
        WebviewWindowBuilder,
        ipc::{CallbackFn, InvokeBody},
        test::{INVOKE_KEY, get_ipc_response, mock_builder},
        webview::InvokeRequest,
    };

    #[test]
    fn unauthorized_webviews_and_origins_cannot_resume_dispatch() {
        let root = tempfile::tempdir().unwrap();
        let app = mock_builder()
            .manage(Workspace::new(Profile::open(root.path())))
            .manage(Dispatch::new(None))
            .invoke_handler(tauri::generate_handler![
                delivery_set_suspended,
                delivery_status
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
            cmd: "delivery_set_suspended".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: origin.parse().unwrap(),
            body: InvokeBody::Json(serde_json::json!({"suspended":false,"confirmed":true})),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        };
        assert!(get_ipc_response(&other, request(local)).is_err());
        assert!(get_ipc_response(&main, request("https://example.invalid")).is_err());
        assert!(
            app.state::<Workspace>()
                .with_data(|db| delivery::control(db))
                .unwrap()
                .suspended
        );
        assert!(get_ipc_response(&main, request(local)).is_ok());
        assert!(
            !app.state::<Workspace>()
                .with_data(|db| delivery::control(db))
                .unwrap()
                .suspended
        );
    }
}

use std::{thread, time::Duration};

use pigeon_core::{
    accounts::{self, NativeCredentials, Protocol},
    contacts::{DataError, DataResult},
    inbox::{self, SettingsInput, Status, SyncStore, imap::ImapSource},
};
use tauri::{AppHandle, Manager, Runtime};

use crate::{delivery_runtime::Dispatch, phase2::data, workspace::Workspace};

impl SyncStore for &Workspace {
    fn access<T>(
        &mut self,
        operation: impl FnOnce(&mut rusqlite::Connection) -> DataResult<T>,
    ) -> DataResult<T> {
        self.with_data(operation)
    }
}

pub fn refresh(app: &AppHandle, account_id: i64) -> DataResult<Status> {
    let workspace = app.state::<Workspace>();
    let dispatch = app.state::<Dispatch>();
    let checked = workspace.with_data(|db| {
        accounts::verification(db, &NativeCredentials, account_id, Protocol::Imap)
    })?;
    let endpoint = &checked.endpoint;
    let identity = inbox::imap::server_key(endpoint)?;
    inbox::synchronize(
        &mut workspace.inner(),
        account_id,
        checked.revision,
        &identity,
        || {
            ImapSource::connect(
                endpoint,
                checked.password?.as_str(),
                dispatch
                    .controlled
                    .as_ref()
                    .map(|profile| profile.ca.as_slice()),
            )
        },
        || {
            if dispatch.stopping() {
                Err(DataError::Unavailable)
            } else {
                dispatch.now()
            }
        },
    )
}

pub fn start(app: AppHandle) -> std::io::Result<()> {
    thread::Builder::new()
        .name("pigeon-inbox".into())
        .spawn(move || {
            let dispatch = app.state::<Dispatch>();
            let workspace = app.state::<Workspace>();
            while !dispatch.stopping() {
                if let Ok(now) = dispatch.now()
                    && let Ok(Some(account)) = workspace.with_data(|db| inbox::polling_due(db, now))
                {
                    let _ = refresh(&app, account);
                }
                thread::sleep(Duration::from_secs(2));
            }
        })?;
    Ok(())
}

#[tauri::command]
pub async fn inbox_status<R: Runtime>(app: AppHandle<R>, account_id: i64) -> DataResult<Status> {
    data(app, move |db| inbox::status(db, account_id)).await
}

#[tauri::command]
pub async fn inbox_configure(app: AppHandle, input: SettingsInput) -> DataResult<Status> {
    data(app, move |db| inbox::configure(db, input)).await
}

#[tauri::command]
pub async fn inbox_refresh(app: AppHandle, account_id: i64) -> DataResult<Status> {
    tauri::async_runtime::spawn_blocking(move || refresh(&app, account_id))
        .await
        .map_err(|_| DataError::Unavailable)?
}

#[tauri::command]
pub async fn inbox_cancel_sync(app: AppHandle, account_id: i64) -> DataResult<()> {
    data(app, move |db| inbox::cancel(db, account_id)).await
}

#[tauri::command]
pub async fn inbox_acknowledge_coverage(
    app: AppHandle,
    account_id: i64,
    confirmed: bool,
) -> DataResult<()> {
    data(app, move |db| {
        inbox::acknowledge_coverage(db, account_id, confirmed)
    })
    .await
}

#[tauri::command]
pub async fn inbox_messages(
    app: AppHandle,
    input: inbox::InboxQuery,
) -> DataResult<Vec<inbox::Summary>> {
    data(app, move |db| inbox::messages(db, input)).await
}

#[tauri::command]
pub async fn inbox_detail(
    app: AppHandle,
    account_id: i64,
    message_id: i64,
) -> DataResult<inbox::Detail> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Workspace>()
            .with_files(|db, root| inbox::detail(db, root, account_id, message_id))
    })
    .await
    .map_err(|_| DataError::Unavailable)?
}

#[tauri::command]
pub async fn inbox_candidates(
    app: AppHandle,
    account_id: i64,
    search: String,
    before: Option<i64>,
) -> DataResult<Vec<inbox::Candidate>> {
    data(app, move |db| {
        inbox::candidates(db, account_id, &search, before)
    })
    .await
}

#[tauri::command]
pub async fn inbox_review<R: Runtime>(
    app: AppHandle<R>,
    input: inbox::DecisionInput,
) -> DataResult<()> {
    let dispatch = app.state::<Dispatch>().inner().clone();
    data(app, move |db| inbox::review(db, input, dispatch.now()?)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use pigeon_core::storage::Profile;
    use tauri::{
        WebviewWindowBuilder,
        ipc::{CallbackFn, InvokeBody},
        test::{INVOKE_KEY, get_ipc_response, mock_builder},
        webview::InvokeRequest,
    };

    #[test]
    fn only_the_local_main_webview_can_read_inbox_state() {
        let root = tempfile::tempdir().unwrap();
        let app = mock_builder()
            .manage(Workspace::new(Profile::open(root.path())))
            .invoke_handler(tauri::generate_handler![inbox_status])
            .build(tauri::generate_context!())
            .unwrap();
        app.state::<Workspace>().with_data(|db| {
            db.execute("INSERT INTO email_accounts(id,display_name,sender_email,sender_name,reply_to,preset)
              VALUES(1,'Fixture','inbound@example.test','','','custom')", [])?;
            Ok(())
        }).unwrap();
        let main = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let isolated = WebviewWindowBuilder::new(&app, "mail-content", Default::default())
            .build()
            .unwrap();
        let origin = if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        };
        let request = |url: &str| InvokeRequest {
            cmd: "inbox_status".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: url.parse().unwrap(),
            body: InvokeBody::Json(serde_json::json!({"accountId": 1})),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        };
        assert!(get_ipc_response(&main, request(origin)).is_ok());
        assert!(get_ipc_response(&isolated, request(origin)).is_err());
        assert!(get_ipc_response(&main, request("https://untrusted.example.test")).is_err());
    }
}

#[tauri::command]
pub async fn inbox_record_opt_out(
    app: AppHandle,
    email: String,
    confirmed: bool,
) -> DataResult<()> {
    let dispatch = app.state::<Dispatch>().inner().clone();
    data(app, move |db| {
        inbox::opt_out(db, &email, confirmed, dispatch.now()?)
    })
    .await
}

use crate::phase2::data;
use pigeon_core::{
    accounts::{self, AccountInput, AccountsView, EndpointView, NativeCredentials, Protocol},
    contacts::{DataError, DataResult},
    mail,
};
use std::time::Duration;
use tauri::{AppHandle, Manager};

#[tauri::command]
pub async fn accounts_list(app: AppHandle) -> DataResult<AccountsView> {
    data(app, |db| accounts::accounts_list(db)).await
}
#[tauri::command]
pub async fn account_save(app: AppHandle, input: AccountInput) -> DataResult<i64> {
    data(app, move |db| accounts::save(db, &NativeCredentials, input)).await
}
#[tauri::command]
pub async fn account_remove(
    app: AppHandle,
    id: i64,
    revision: i64,
    confirmed: bool,
) -> DataResult<u32> {
    data(app, move |db| {
        accounts::remove(db, &NativeCredentials, id, revision, confirmed)
    })
    .await
}
#[tauri::command]
pub async fn account_default(app: AppHandle, id: i64) -> DataResult<()> {
    data(app, move |db| accounts::set_default(db, id)).await
}
#[tauri::command]
pub async fn account_retry_cleanup(app: AppHandle) -> DataResult<u32> {
    data(app, |db| accounts::cleanup(db, &NativeCredentials)).await
}

#[tauri::command]
pub async fn account_verify(
    app: AppHandle,
    id: i64,
    protocol: Protocol,
) -> DataResult<EndpointView> {
    let task = data(app.clone(), move |db| {
        accounts::verification(db, &NativeCredentials, id, protocol)
    })
    .await?;
    let revision = task.revision;
    let controlled = app
        .try_state::<crate::delivery_runtime::Dispatch>()
        .and_then(|runtime| runtime.controlled.clone());
    if controlled.is_some() && !matches!(task.endpoint.host.as_str(), "127.0.0.1" | "::1") {
        return Err(DataError::InvalidInput);
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        #[cfg(feature = "qa-fixtures")]
        let root =
            crate::qa::fixture_file("PIGEON_QA_CA").and_then(|path| std::fs::read(path).ok());
        #[cfg(not(feature = "qa-fixtures"))]
        let root: Option<Vec<u8>> = None;
        let root = controlled
            .as_ref()
            .map(|profile| profile.ca.as_slice())
            .or(root.as_deref());
        task.password.and_then(|password| {
            mail::verify(
                &task.endpoint,
                protocol,
                &password,
                Duration::from_secs(12),
                root,
            )
        })
    })
    .await
    .map_err(|_| DataError::Unavailable)?;
    data(app, move |db| {
        accounts::record_test(db, id, protocol, revision, result)
    })
    .await
}

use crate::workspace::Workspace;
use pigeon_core::contacts::{
    self, Catalog, CatalogInput, CatalogKind, ContactDetail, ContactInput, ContactPage,
    ContactQuery, DataError, DataResult,
};
use tauri::{AppHandle, Manager, Runtime};

pub async fn data<T: Send + 'static, R: Runtime>(
    app: AppHandle<R>,
    operation: impl FnOnce(&mut rusqlite::Connection) -> DataResult<T> + Send + 'static,
) -> DataResult<T> {
    tauri::async_runtime::spawn_blocking(move || app.state::<Workspace>().with_data(operation))
        .await
        .map_err(|_| DataError::Unavailable)?
}

#[tauri::command]
pub async fn contacts_list(app: AppHandle, input: ContactQuery) -> DataResult<ContactPage> {
    data(app, move |db| contacts::contact_list(db, input)).await
}
#[tauri::command]
pub async fn contact_detail(app: AppHandle, id: i64) -> DataResult<ContactDetail> {
    data(app, move |db| contacts::contact_detail(db, id)).await
}
#[tauri::command]
pub async fn contact_save(app: AppHandle, input: ContactInput) -> DataResult<ContactDetail> {
    data(app, move |db| contacts::contact_save(db, input)).await
}
#[tauri::command]
pub async fn contact_delete(app: AppHandle, id: i64, revision: i64) -> DataResult<()> {
    data(app, move |db| contacts::contact_delete(db, id, revision)).await
}
#[tauri::command]
pub async fn contacts_assign(
    app: AppHandle,
    ids: Vec<i64>,
    list_id: Option<i64>,
    tag_ids: Vec<i64>,
) -> DataResult<()> {
    data(app, move |db| {
        contacts::contacts_assign(db, ids, list_id, tag_ids)
    })
    .await
}
#[tauri::command]
pub async fn contact_catalog(app: AppHandle) -> DataResult<Catalog> {
    data(app, move |db| contacts::catalog(db)).await
}
#[tauri::command]
pub async fn catalog_save(app: AppHandle, input: CatalogInput) -> DataResult<i64> {
    data(app, move |db| contacts::catalog_save(db, input)).await
}
#[tauri::command]
pub async fn catalog_delete(app: AppHandle, kind: CatalogKind, id: i64) -> DataResult<()> {
    data(app, move |db| contacts::catalog_delete(db, kind, id)).await
}

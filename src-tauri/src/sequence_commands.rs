use pigeon_core::{
    contacts::{DataError, DataResult},
    delivery::{self, Confirmation},
    sequences::{
        self, Approval, Change, Definition, Draft, EnrollmentQuery, EnrollmentView, Event,
        JourneyStep, Metrics, Review, Summary,
    },
};
use tauri::{AppHandle, Manager};

use crate::{delivery_runtime::Dispatch, phase2::data, workspace::Workspace};

#[tauri::command]
pub async fn sequences_list(
    app: AppHandle,
    archived: bool,
    before: Option<i64>,
) -> DataResult<Vec<Summary>> {
    data(app, move |db| sequences::list(db, archived, before)).await
}

#[tauri::command]
pub async fn sequence_detail(app: AppHandle, id: i64) -> DataResult<Definition> {
    data(app, move |db| sequences::detail(db, id)).await
}

#[tauri::command]
pub async fn sequence_save(
    app: AppHandle,
    id: Option<i64>,
    expected: Option<i64>,
    draft: Draft,
) -> DataResult<Definition> {
    let dispatch = app.state::<Dispatch>().inner().clone();
    data(app, move |db| {
        sequences::save(db, id, expected, draft, dispatch.now()?)
    })
    .await
}

#[tauri::command]
pub async fn sequence_archive(
    app: AppHandle,
    id: i64,
    expected: i64,
    archived: bool,
) -> DataResult<()> {
    let dispatch = app.state::<Dispatch>().inner().clone();
    data(app, move |db| {
        sequences::archive(db, id, expected, archived, dispatch.now()?)
    })
    .await
}

#[tauri::command]
pub async fn sequence_publish(app: AppHandle, id: i64, expected: i64) -> DataResult<i64> {
    tauri::async_runtime::spawn_blocking(move || {
        let now = app.state::<Dispatch>().now()?;
        app.state::<Workspace>()
            .with_files(|db, root| sequences::publish(db, root, id, expected, now))
    })
    .await
    .map_err(|_| DataError::Unavailable)?
}

#[tauri::command]
pub async fn sequence_journey(
    app: AppHandle,
    campaign_id: i64,
    revision_id: i64,
    position: u32,
    draft: Draft,
) -> DataResult<Vec<JourneyStep>> {
    data(app, move |db| {
        sequences::journey(db, campaign_id, revision_id, position, draft)
    })
    .await
}

#[tauri::command]
pub async fn sequence_review(
    app: AppHandle,
    campaign_id: i64,
    revision_id: i64,
    version_id: i64,
) -> DataResult<Review> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Workspace>().with_files(|db, root| {
            sequences::review(db, root, campaign_id, revision_id, version_id)
        })
    })
    .await
    .map_err(|_| DataError::Unavailable)?
}

#[tauri::command]
pub async fn delivery_launch_sequence(
    app: AppHandle,
    input: Confirmation,
    approval: Approval,
) -> DataResult<i64> {
    tauri::async_runtime::spawn_blocking(move || {
        let dispatch = app.state::<Dispatch>();
        let now = dispatch.now()?;
        app.state::<Workspace>().with_files(|db, root| {
            delivery::launch_with_sequence(
                db,
                &input,
                now,
                dispatch.controlled.is_some(),
                Some((root, &approval)),
            )
        })
    })
    .await
    .map_err(|_| DataError::Unavailable)?
}

#[tauri::command]
pub async fn sequence_enrollments(
    app: AppHandle,
    input: EnrollmentQuery,
) -> DataResult<Vec<EnrollmentView>> {
    let dispatch = app.state::<Dispatch>().inner().clone();
    data(app, move |db| {
        sequences::enrollments(db, input, dispatch.now()?)
    })
    .await
}

#[tauri::command]
pub async fn sequence_timeline(
    app: AppHandle,
    enrollment_id: i64,
    before: Option<i64>,
) -> DataResult<Vec<Event>> {
    data(app, move |db| {
        sequences::timeline(db, enrollment_id, before)
    })
    .await
}

#[tauri::command]
pub async fn sequence_change(app: AppHandle, input: Change) -> DataResult<()> {
    let dispatch = app.state::<Dispatch>().inner().clone();
    data(app, move |db| sequences::change(db, input, dispatch.now()?)).await
}

#[tauri::command]
pub async fn campaign_lifecycle_metrics(app: AppHandle, campaign_id: i64) -> DataResult<Metrics> {
    data(app, move |db| sequences::metrics(db, campaign_id)).await
}

#[tauri::command]
pub async fn sequence_counts(
    app: AppHandle,
    sequence_id: i64,
) -> DataResult<std::collections::BTreeMap<String, u32>> {
    let dispatch = app.state::<Dispatch>().inner().clone();
    data(app, move |db| {
        sequences::counts(db, sequence_id, dispatch.now()?)
    })
    .await
}

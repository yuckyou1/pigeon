use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

use crate::{phase2::data, workspace::Workspace};
use pigeon_core::{
    attachments::{self, Asset, Attachment, Limits},
    campaigns::{
        self, Audience, AudiencePage, CampaignRecord, CampaignSummary, Draft, MessagePreview,
        Prepared, Rate, Recipient, Validation,
    },
    contacts::{DataError, DataResult},
    personalization::{self, Body, Rendered, Source, Variable},
    signature_studio::{self, BrandProfile, StudioSignature},
    templates::{self, Signature, TemplateDetail, TemplateDraft, TemplateSummary, TemplateVersion},
};

async fn files<T: Send + 'static>(
    app: AppHandle,
    operation: impl FnOnce(&mut Connection, &Path) -> DataResult<T> + Send + 'static,
) -> DataResult<T> {
    tauri::async_runtime::spawn_blocking(move || app.state::<Workspace>().with_files(operation))
        .await
        .map_err(|_| DataError::Unavailable)?
}

#[tauri::command]
pub async fn studio_variables(app: AppHandle) -> DataResult<Vec<Variable>> {
    data(app, |db| personalization::variables(db)).await
}

#[tauri::command]
pub async fn studio_preview(
    app: AppHandle,
    source: Source,
    signature: Option<Body>,
    contact_id: Option<i64>,
    account_id: Option<i64>,
) -> DataResult<Rendered> {
    data(app, move |db| {
        templates::preview(db, &source, signature.as_ref(), contact_id, account_id)
    })
    .await
}

#[tauri::command]
pub async fn templates_list(
    app: AppHandle,
    search: String,
    archived: bool,
    offset: u32,
) -> DataResult<Vec<TemplateSummary>> {
    data(app, move |db| {
        templates::list(db, &search, archived, offset)
    })
    .await
}

#[tauri::command]
pub async fn template_detail(app: AppHandle, id: i64) -> DataResult<TemplateDetail> {
    data(app, move |db| templates::detail(db, id)).await
}

#[tauri::command]
pub async fn template_save(
    app: AppHandle,
    id: Option<i64>,
    expected: Option<i64>,
    input: TemplateDraft,
) -> DataResult<TemplateDetail> {
    data(app, move |db| templates::save(db, id, expected, input)).await
}

#[tauri::command]
pub async fn template_create_version(
    app: AppHandle,
    id: i64,
    expected: i64,
    restore: Option<i64>,
) -> DataResult<TemplateDetail> {
    data(app, move |db| {
        templates::create_version(db, id, expected, restore)
    })
    .await
}

#[tauri::command]
pub async fn template_version(app: AppHandle, id: i64) -> DataResult<TemplateVersion> {
    data(app, move |db| templates::version(db, id)).await
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Archive,
    Unarchive,
    Duplicate,
    Delete,
}

#[tauri::command]
pub async fn template_action(
    app: AppHandle,
    id: i64,
    expected: i64,
    action: Action,
) -> DataResult<Option<TemplateDetail>> {
    data(app, move |db| match action {
        Action::Archive | Action::Unarchive => {
            templates::archive(db, id, expected, matches!(action, Action::Archive))?;
            Ok(None)
        }
        Action::Delete => {
            templates::delete(db, id, expected)?;
            Ok(None)
        }
        Action::Duplicate => templates::duplicate(db, id).map(Some),
    })
    .await
}

#[tauri::command]
pub async fn signatures_list(app: AppHandle) -> DataResult<Vec<Signature>> {
    data(app, |db| templates::signatures(db)).await
}

#[tauri::command]
pub async fn signature_save(app: AppHandle, input: Signature) -> DataResult<Signature> {
    data(app, move |db| templates::save_signature(db, input)).await
}

#[tauri::command]
pub async fn signature_delete(app: AppHandle, id: i64, expected: i64) -> DataResult<()> {
    data(app, move |db| templates::delete_signature(db, id, expected)).await
}

#[tauri::command]
pub async fn signature_studio_list(app: AppHandle) -> DataResult<Vec<StudioSignature>> {
    data(app, |db| signature_studio::studio_signatures(db)).await
}

#[tauri::command]
pub async fn signature_studio_preview(
    app: AppHandle,
    input: StudioSignature,
    contact_id: Option<i64>,
) -> DataResult<Rendered> {
    data(app, move |db| {
        signature_studio::preview(db, input, contact_id)
    })
    .await
}

#[tauri::command]
pub async fn signature_studio_save(
    app: AppHandle,
    input: StudioSignature,
) -> DataResult<StudioSignature> {
    files(app, move |db, root| signature_studio::save(db, root, input)).await
}

#[tauri::command]
pub async fn brand_profiles_list(app: AppHandle) -> DataResult<Vec<BrandProfile>> {
    data(app, |db| signature_studio::brands(db)).await
}

#[tauri::command]
pub async fn brand_profile_save(app: AppHandle, input: BrandProfile) -> DataResult<BrandProfile> {
    files(app, move |db, root| {
        signature_studio::save_brand(db, root, input)
    })
    .await
}

#[tauri::command]
pub async fn brand_profile_delete(app: AppHandle, id: i64, expected: i64) -> DataResult<()> {
    data(app, move |db| {
        signature_studio::delete_brand(db, id, expected)
    })
    .await
}

#[derive(Default)]
pub struct Picker(AtomicBool);

struct PickerGuard<'a>(&'a AtomicBool);

impl Drop for PickerGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Serialize)]
pub struct SelectedAsset {
    asset: Asset,
    reference: Attachment,
}

#[tauri::command]
pub async fn attachments_pick(
    app: AppHandle,
    inline: Option<bool>,
) -> DataResult<Vec<SelectedAsset>> {
    let inline = inline.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(feature = "qa-fixtures")]
        if let Some(path) = app
            .try_state::<crate::delivery_runtime::Dispatch>()
            .and_then(|dispatch| {
                dispatch.fixture(if inline {
                    "fixture-inline.png"
                } else {
                    "fixture-proposal.pdf"
                })
            })
        {
            return app.state::<Workspace>().with_files(|db, root| {
                let asset = attachments::import_file(db, root, &path)?;
                if inline {
                    attachments::verify_inline(root, &asset)?;
                }
                let reference = Attachment {
                    digest: asset.digest.clone(),
                    display_name: asset.original_name.clone(),
                };
                Ok(vec![SelectedAsset { asset, reference }])
            });
        }
        let picker = app.state::<Picker>();
        picker
            .0
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map_err(|_| DataError::Busy)?;
        let _guard = PickerGuard(&picker.0);
        let parent = app
            .get_webview_window("main")
            .ok_or(DataError::Unavailable)?;
        let picker = app.dialog().file().set_parent(&parent);
        let paths = if inline {
            picker
                .set_title("Choose an inline image")
                .add_filter("PNG and JPEG images", &["png", "jpg", "jpeg"])
                .blocking_pick_file()
                .map(|path| vec![path])
        } else {
            picker
                .set_title("Choose attachments")
                .add_filter(
                    "Business documents and images",
                    &["pdf", "docx", "xlsx", "png", "jpg", "jpeg", "txt"],
                )
                .blocking_pick_files()
        }
        .ok_or(DataError::Cancelled)?;
        if paths.len() > attachments::MAX_COUNT {
            return Err(DataError::FileLimit);
        }
        app.state::<Workspace>().with_files(|db, root| {
            paths
                .into_iter()
                .map(|selected| {
                    let path = selected.into_path().map_err(|_| DataError::FileAccess)?;
                    let asset = attachments::import_file(db, root, &path)?;
                    if inline {
                        attachments::verify_inline(root, &asset)?;
                    }
                    let display_name = path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .ok_or(DataError::FileAccess)?
                        .to_owned();
                    Ok(SelectedAsset {
                        reference: Attachment {
                            digest: asset.digest.clone(),
                            display_name,
                        },
                        asset,
                    })
                })
                .collect()
        })
    })
    .await
    .map_err(|_| DataError::Unavailable)?
}

#[tauri::command]
pub async fn attachment_inline_preview(app: AppHandle, digest: String) -> DataResult<String> {
    files(app, move |db, root| {
        attachments::inline_preview(db, root, &digest)
    })
    .await
}

#[tauri::command]
pub async fn attachment_limits(app: AppHandle, input: Option<Limits>) -> DataResult<Limits> {
    data(app, move |db| match input {
        Some(input) => attachments::set_limits(db, input),
        None => attachments::limits(db),
    })
    .await
}

#[tauri::command]
pub async fn attachment_cleanup(app: AppHandle) -> DataResult<usize> {
    files(app, attachments::cleanup).await
}

#[tauri::command]
pub async fn campaigns_list(
    app: AppHandle,
    search: String,
    archived: bool,
    offset: u32,
) -> DataResult<Vec<CampaignSummary>> {
    data(app, move |db| {
        campaigns::list(db, &search, archived, offset)
    })
    .await
}

#[tauri::command]
pub async fn campaign_detail(app: AppHandle, id: i64) -> DataResult<CampaignRecord> {
    data(app, move |db| campaigns::detail(db, id)).await
}

#[tauri::command]
pub async fn campaign_save(
    app: AppHandle,
    id: Option<i64>,
    expected: Option<i64>,
    input: Draft,
) -> DataResult<CampaignRecord> {
    data(app, move |db| campaigns::save(db, id, expected, input)).await
}

#[tauri::command]
pub async fn campaign_action(
    app: AppHandle,
    id: i64,
    expected: i64,
    action: Action,
) -> DataResult<Option<CampaignRecord>> {
    data(app, move |db| match action {
        Action::Archive | Action::Unarchive => {
            campaigns::archive(db, id, expected, matches!(action, Action::Archive))?;
            Ok(None)
        }
        Action::Delete => {
            campaigns::delete(db, id, expected)?;
            Ok(None)
        }
        Action::Duplicate => campaigns::duplicate(db, id).map(Some),
    })
    .await
}

#[tauri::command]
pub async fn campaign_audience(
    app: AppHandle,
    input: Audience,
    offset: usize,
) -> DataResult<AudiencePage> {
    data(app, move |db| campaigns::audience_page(db, input, offset)).await
}

#[tauri::command]
pub async fn campaign_account_rate(
    app: AppHandle,
    account_id: i64,
    input: Option<Rate>,
) -> DataResult<Rate> {
    data(app, move |db| match input {
        Some(input) => campaigns::set_account_rate(db, account_id, input),
        None => campaigns::account_rate(db, account_id),
    })
    .await
}

#[tauri::command]
pub async fn campaign_validate(app: AppHandle, id: i64, expected: i64) -> DataResult<Validation> {
    files(app, move |db, root| {
        campaigns::validate(db, root, id, expected)
    })
    .await
}

#[tauri::command]
pub async fn campaign_validation_page(
    app: AppHandle,
    id: i64,
    expected: i64,
    offset: usize,
    issues_only: bool,
) -> DataResult<Vec<Recipient>> {
    data(app, move |db| {
        campaigns::validation_page(db, id, expected, offset, issues_only)
    })
    .await
}

#[tauri::command]
pub async fn campaign_preview(
    app: AppHandle,
    id: i64,
    position: usize,
    revision_id: Option<i64>,
) -> DataResult<MessagePreview> {
    files(app, move |db, root| {
        campaigns::preview(db, root, id, position, revision_id)
    })
    .await
}

#[tauri::command]
pub async fn campaign_finalize(
    app: AppHandle,
    id: i64,
    expected: i64,
    digest: String,
) -> DataResult<Prepared> {
    files(app, move |db, root| {
        campaigns::finalize(db, root, id, expected, &digest)
    })
    .await
}

#[tauri::command]
pub async fn campaign_prepared(app: AppHandle, id: i64, revision_id: i64) -> DataResult<Prepared> {
    data(app, move |db| campaigns::prepared(db, id, revision_id)).await
}

#[tauri::command]
pub async fn campaign_new_draft(
    app: AppHandle,
    id: i64,
    expected: i64,
) -> DataResult<CampaignRecord> {
    data(app, move |db| campaigns::new_draft(db, id, expected)).await
}

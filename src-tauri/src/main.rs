#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account_commands;
mod delivery_commands;
mod delivery_runtime;
mod import_commands;
mod inbox_commands;
mod operations_commands;
mod phase2;
#[cfg(feature = "qa-fixtures")]
mod qa;
mod sequence_commands;
mod studio_commands;
mod suppression_commands;
mod workspace;

use delivery_runtime::{Controlled, Dispatch};
use pigeon_core::storage::{Profile, StorageError};
use tauri::{Manager, WebviewWindowBuilder};
use tauri_plugin_window_state::StateFlags;
use workspace::{Workspace, get_preferences, set_theme, workspace_status};

fn workspace_labels(window: &str, webview: &str) -> bool {
    window == "main" && webview == "main"
}

fn main() {
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(import_commands::ImportState::default())
        .manage(studio_commands::Picker::default())
        .manage(operations_commands::FileActions::default())
        .setup(|app| {
            let mode = Controlled::from_args();
            let directory = app
                .path()
                .app_data_dir()
                .map_err(|_| StorageError::StorageUnavailable);
            #[cfg(feature = "qa-fixtures")]
            let directory = if std::env::var_os("PIGEON_QA_PROFILE").is_some() {
                qa::profile().ok_or(StorageError::StorageUnavailable)
            } else {
                directory
            };
            let directory = match &mode {
                Ok(Some(controlled)) => Ok(controlled.root.clone()),
                Ok(None) => directory,
                Err(error) => Err(*error),
            };
            let dispatch = Dispatch::new(mode.ok().flatten());
            let profile = directory.and_then(|root| {
                let mut profile = Profile::open(&root)?;
                let now = dispatch
                    .now()
                    .map_err(|_| StorageError::StorageUnavailable)?;
                pigeon_core::delivery::recover(profile.connection_mut(), now)
                    .map_err(|_| StorageError::StorageFailure)?;
                pigeon_core::inbox::recover(profile.connection_mut())
                    .map_err(|_| StorageError::StorageFailure)?;
                pigeon_core::sequences::recover(profile.connection_mut(), now)
                    .map_err(|_| StorageError::StorageFailure)?;
                Ok(profile)
            });
            let ready = profile.is_ok();

            if profile.is_ok() {
                app.handle().plugin(
                    tauri_plugin_window_state::Builder::default()
                        .with_state_flags(StateFlags::SIZE | StateFlags::MAXIMIZED)
                        .build(),
                )?;
            }
            app.manage(Workspace::new(profile));
            app.manage(dispatch.clone());

            let config = &app.config().app.windows[0];
            WebviewWindowBuilder::from_config(app.handle(), config)?
                .on_navigation(|url| {
                    matches!(
                        (url.scheme(), url.host_str(), url.port()),
                        ("tauri", Some("localhost"), None)
                            | ("http", Some("tauri.localhost"), None)
                    ) || (!cfg!(feature = "custom-protocol")
                        && (url.scheme(), url.host_str(), url.port())
                            == ("http", Some("127.0.0.1"), Some(1420)))
                })
                .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                .build()?;
            if ready {
                dispatch.start(app.handle().clone())?;
                inbox_commands::start(app.handle().clone())?;
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main"
                && matches!(event, tauri::WindowEvent::CloseRequested { .. })
            {
                window.state::<Dispatch>().stop();
            }
        })
        .invoke_handler({
            let handler: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
                workspace_status,
                get_preferences,
                set_theme,
                phase2::contacts_list,
                phase2::contact_detail,
                phase2::contact_save,
                phase2::contact_delete,
                phase2::contacts_assign,
                phase2::contact_catalog,
                phase2::catalog_save,
                phase2::catalog_delete,
                import_commands::import_select,
                import_commands::import_columns,
                import_commands::import_preview,
                import_commands::import_commit,
                import_commands::import_cancel,
                import_commands::import_progress,
                import_commands::import_error_report,
                account_commands::accounts_list,
                account_commands::account_save,
                account_commands::account_remove,
                account_commands::account_default,
                account_commands::account_verify,
                account_commands::account_retry_cleanup,
                suppression_commands::suppression_list,
                suppression_commands::suppression_add,
                suppression_commands::suppression_remove,
                suppression_commands::suppression_import,
                suppression_commands::suppression_export,
                studio_commands::studio_variables,
                studio_commands::studio_preview,
                studio_commands::templates_list,
                studio_commands::template_detail,
                studio_commands::template_save,
                studio_commands::template_create_version,
                studio_commands::template_version,
                studio_commands::template_action,
                studio_commands::signatures_list,
                studio_commands::signature_save,
                studio_commands::signature_delete,
                studio_commands::signature_studio_list,
                studio_commands::signature_studio_preview,
                studio_commands::signature_studio_save,
                studio_commands::brand_profiles_list,
                studio_commands::brand_profile_save,
                studio_commands::brand_profile_delete,
                studio_commands::attachments_pick,
                studio_commands::attachment_inline_preview,
                studio_commands::attachment_limits,
                studio_commands::attachment_cleanup,
                studio_commands::campaigns_list,
                studio_commands::campaign_detail,
                studio_commands::campaign_save,
                studio_commands::campaign_action,
                studio_commands::campaign_audience,
                studio_commands::campaign_account_rate,
                studio_commands::campaign_validate,
                studio_commands::campaign_validation_page,
                studio_commands::campaign_preview,
                studio_commands::campaign_finalize,
                studio_commands::campaign_prepared,
                studio_commands::campaign_new_draft,
                delivery_commands::delivery_status,
                delivery_commands::delivery_set_suspended,
                delivery_commands::delivery_launch_preview,
                delivery_commands::delivery_launch,
                delivery_commands::delivery_executions,
                delivery_commands::delivery_jobs,
                delivery_commands::delivery_attempts,
                delivery_commands::delivery_execution_action,
                delivery_commands::delivery_account_pause,
                delivery_commands::delivery_resolve,
                delivery_commands::operational_events,
                delivery_commands::operational_export,
                inbox_commands::inbox_status,
                inbox_commands::inbox_configure,
                inbox_commands::inbox_refresh,
                inbox_commands::inbox_cancel_sync,
                inbox_commands::inbox_acknowledge_coverage,
                inbox_commands::inbox_messages,
                inbox_commands::inbox_detail,
                inbox_commands::inbox_candidates,
                inbox_commands::inbox_review,
                inbox_commands::inbox_record_opt_out,
                sequence_commands::sequences_list,
                sequence_commands::sequence_detail,
                sequence_commands::sequence_save,
                sequence_commands::sequence_archive,
                sequence_commands::sequence_publish,
                sequence_commands::sequence_journey,
                sequence_commands::sequence_review,
                sequence_commands::delivery_launch_sequence,
                sequence_commands::sequence_enrollments,
                sequence_commands::sequence_timeline,
                sequence_commands::sequence_change,
                sequence_commands::campaign_lifecycle_metrics,
                sequence_commands::sequence_counts,
                operations_commands::ops_preferences,
                operations_commands::ops_save_preferences,
                operations_commands::ops_stages,
                operations_commands::ops_save_stage,
                operations_commands::ops_leads,
                operations_commands::ops_board,
                operations_commands::ops_lead_detail,
                operations_commands::ops_save_lead,
                operations_commands::ops_move_leads,
                operations_commands::ops_link_lead,
                operations_commands::ops_add_note,
                operations_commands::ops_set_value,
                operations_commands::ops_saved_views,
                operations_commands::ops_save_view,
                operations_commands::ops_delete_view,
                operations_commands::ops_save_task,
                operations_commands::ops_tasks,
                operations_commands::ops_due_reminders,
                operations_commands::ops_dismiss_reminder,
                operations_commands::ops_save_meeting,
                operations_commands::ops_export_meeting,
                operations_commands::ops_analytics,
                operations_commands::ops_overview,
                operations_commands::ops_delivery_job,
                operations_commands::ops_filter_options,
                operations_commands::ops_report_definitions,
                operations_commands::ops_report_preview,
                operations_commands::ops_report_export,
                operations_commands::ops_backup_create,
                operations_commands::ops_backup_restore,
            ];
            move |invoke: tauri::ipc::Invoke<tauri::Wry>| {
                let webview = invoke.message.webview();
                if workspace_labels(webview.window().label(), webview.label()) {
                    handler(invoke)
                } else {
                    invoke.resolver.reject("workspace_context_denied");
                    true
                }
            }
        })
        .run(tauri::generate_context!());

    if result.is_err() {
        eprintln!("Pigeon could not start the desktop window.");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod authorization_tests {
    use super::workspace_labels;
    use tauri::ipc::Origin;

    #[test]
    fn production_acl_allows_each_workspace_command_only_from_the_workspace_context() {
        let permission: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/workspace-main.json")).unwrap();
        let mut context: tauri::Context<tauri::Wry> = tauri::generate_context!();
        let authority = context.runtime_authority_mut();
        let remote = Origin::Remote {
            url: "https://origin.example.test/".parse().unwrap(),
        };
        for entry in permission["permissions"].as_array().unwrap() {
            let command = entry
                .as_str()
                .unwrap()
                .strip_prefix("allow-")
                .unwrap()
                .replace('-', "_");
            assert!(
                authority
                    .resolve_access(&command, "main", "main", &Origin::Local)
                    .is_some(),
                "{command}"
            );
            assert!(
                authority
                    .resolve_access(&command, "main", "main", &remote)
                    .is_none(),
                "{command}"
            );
            for window in ["main", "auxiliary"] {
                assert!(
                    authority
                        .resolve_access(&command, window, "overlay", &Origin::Local)
                        .is_none(),
                    "{command}"
                );
            }
        }
        assert!(workspace_labels("main", "main"));
        assert!(!workspace_labels("auxiliary", "main"));
        assert!(!workspace_labels("main", "overlay"));
        assert!(!workspace_labels("auxiliary", "overlay"));
    }
}

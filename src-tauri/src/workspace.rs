use std::sync::Mutex;

use serde::Serialize;

use pigeon_core::contacts::DataError;
use pigeon_core::storage::{Profile, StorageError, Theme};

pub struct Workspace(Result<Mutex<Profile>, StorageError>);

impl Workspace {
    pub fn new(profile: Result<Profile, StorageError>) -> Self {
        Self(profile.map(Mutex::new))
    }

    pub fn with_data<T>(
        &self,
        operation: impl FnOnce(&mut rusqlite::Connection) -> Result<T, DataError>,
    ) -> Result<T, DataError> {
        let profile = self.0.as_ref().map_err(|_| DataError::Unavailable)?;
        let mut guard = profile.lock().map_err(|_| DataError::Unavailable)?;
        operation(guard.connection_mut())
    }

    pub fn with_files<T>(
        &self,
        operation: impl FnOnce(&mut rusqlite::Connection, &std::path::Path) -> Result<T, DataError>,
    ) -> Result<T, DataError> {
        let profile = self.0.as_ref().map_err(|_| DataError::Unavailable)?;
        let mut guard = profile.lock().map_err(|_| DataError::Unavailable)?;
        let root = guard.data_directory().to_owned();
        operation(guard.connection_mut(), &root)
    }

    fn with_profile<T>(
        &self,
        operation: impl FnOnce(&Profile) -> Result<T, StorageError>,
    ) -> Result<T, StorageError> {
        let profile = self.0.as_ref().map_err(|error| *error)?;
        let guard = profile.lock().map_err(|_| StorageError::StorageFailure)?;
        operation(&guard)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceStatus {
    app_version: &'static str,
    sqlite_version: &'static str,
    #[serde(flatten)]
    state: WorkspaceState,
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum WorkspaceState {
    Ready {
        #[serde(rename = "schemaVersion")]
        schema_version: i64,
    },
    Blocked {
        reason: StorageError,
    },
}

#[derive(Serialize)]
pub struct Preferences {
    theme: Theme,
}

#[derive(Debug, Serialize)]
#[serde(tag = "code", content = "reason", rename_all = "snake_case")]
pub enum CommandError {
    InvalidInput,
    Storage(StorageError),
}

#[tauri::command]
pub fn workspace_status(workspace: tauri::State<'_, Workspace>) -> WorkspaceStatus {
    let state = match workspace.with_profile(|profile| Ok(profile.schema_version())) {
        Ok(schema_version) => WorkspaceState::Ready { schema_version },
        Err(reason) => WorkspaceState::Blocked { reason },
    };
    WorkspaceStatus {
        app_version: env!("CARGO_PKG_VERSION"),
        sqlite_version: rusqlite::version(),
        state,
    }
}

#[tauri::command]
pub fn get_preferences(
    workspace: tauri::State<'_, Workspace>,
) -> Result<Preferences, CommandError> {
    workspace
        .with_profile(Profile::theme)
        .map(|theme| Preferences { theme })
        .map_err(CommandError::Storage)
}

#[tauri::command]
pub fn set_theme(
    workspace: tauri::State<'_, Workspace>,
    theme: String,
) -> Result<Preferences, CommandError> {
    save_theme(&workspace, &theme)
}

fn save_theme(workspace: &Workspace, value: &str) -> Result<Preferences, CommandError> {
    let theme = Theme::parse(value).ok_or(CommandError::InvalidInput)?;
    workspace
        .with_profile(|profile| profile.set_theme(theme))
        .map(|theme| Preferences { theme })
        .map_err(CommandError::Storage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::{
        WebviewWindowBuilder,
        ipc::{CallbackFn, InvokeBody},
        test::{INVOKE_KEY, get_ipc_response, mock_builder},
        webview::InvokeRequest,
    };

    #[test]
    fn workspace_commands_require_the_main_webview_and_local_origin() {
        let app = mock_builder()
            .manage(Workspace::new(Err(StorageError::StorageUnavailable)))
            .invoke_handler(tauri::generate_handler![
                workspace_status,
                get_preferences,
                set_theme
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
            cmd: "workspace_status".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: origin.parse().unwrap(),
            body: InvokeBody::default(),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };
        assert!(get_ipc_response(&main, request(local)).is_ok());
        assert!(get_ipc_response(&other, request(local)).is_err());
        assert!(get_ipc_response(&main, request("https://example.invalid")).is_err());
    }

    #[test]
    fn rejects_invalid_ipc_theme_without_mutating_the_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = Workspace::new(Profile::open(dir.path()));
        for invalid in [
            "",
            "DARK",
            "dark ",
            "light'; DROP TABLE workspace_preferences; --",
        ] {
            let result = save_theme(&workspace, invalid);
            assert!(matches!(result, Err(CommandError::InvalidInput)));
        }
        assert_eq!(workspace.with_profile(Profile::theme), Ok(Theme::System));
    }

    #[test]
    fn rejects_writes_in_a_blocked_workspace_with_a_safe_error() {
        let workspace = Workspace::new(Err(StorageError::ProfileInUse));
        let error = save_theme(&workspace, "dark").err().unwrap();
        assert_eq!(
            serde_json::to_value(error).unwrap(),
            serde_json::json!({
                "code": "storage", "reason": "profile_in_use"
            })
        );
    }

    #[test]
    fn converts_valid_input_into_a_typed_preference() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = Workspace::new(Profile::open(dir.path()));
        let result = save_theme(&workspace, "light").unwrap();
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            serde_json::json!({"theme": "light"})
        );
    }
}

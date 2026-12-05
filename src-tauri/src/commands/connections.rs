use natidb_core::model::{
    ConnectionConfig, SecretsInput, SecretsPresence, SessionInfo, TestResult,
};
use natidb_core::{AppError, Core};
use tauri::State;

#[tauri::command]
pub async fn list_connections(core: State<'_, Core>) -> Result<Vec<ConnectionConfig>, AppError> {
    Ok(core.list_connections().await?)
}

#[tauri::command]
pub async fn save_connection(
    core: State<'_, Core>,
    config: ConnectionConfig,
    secrets: SecretsInput,
) -> Result<ConnectionConfig, AppError> {
    Ok(core.save_connection(config, secrets).await?)
}

#[tauri::command]
pub async fn delete_connection(core: State<'_, Core>, id: String) -> Result<(), AppError> {
    Ok(core.delete_connection(&id).await?)
}

#[tauri::command]
pub async fn secrets_presence(
    core: State<'_, Core>,
    id: String,
) -> Result<SecretsPresence, AppError> {
    Ok(core.secrets_presence(&id).await?)
}

#[tauri::command]
pub async fn test_connection(
    core: State<'_, Core>,
    config: ConnectionConfig,
    secrets: SecretsInput,
) -> Result<TestResult, AppError> {
    Ok(core.test_connection(config, secrets).await?)
}

#[tauri::command]
pub async fn connect(core: State<'_, Core>, id: String) -> Result<SessionInfo, AppError> {
    Ok(core.connect(&id).await?)
}

#[tauri::command]
pub async fn disconnect(core: State<'_, Core>, session_id: String) -> Result<(), AppError> {
    Ok(core.disconnect(&session_id).await?)
}

#[tauri::command]
pub async fn list_sessions(core: State<'_, Core>) -> Result<Vec<SessionInfo>, AppError> {
    Ok(core.list_sessions().await?)
}

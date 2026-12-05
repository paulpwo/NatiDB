use natidb_core::model::ThemeDef;
use natidb_core::{AppError, Core};
use tauri::State;

#[tauri::command]
pub async fn list_user_themes(core: State<'_, Core>) -> Result<Vec<ThemeDef>, AppError> {
    Ok(core.list_user_themes().await?)
}

#[tauri::command]
pub async fn themes_dir(core: State<'_, Core>) -> Result<String, AppError> {
    Ok(core.themes_dir())
}

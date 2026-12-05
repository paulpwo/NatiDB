use natidb_core::model::HistoryEntry;
use natidb_core::{AppError, Core};
use tauri::State;

#[tauri::command]
pub async fn history_list(
    core: State<'_, Core>,
    connection_id: String,
    limit: u32,
    query: Option<String>,
) -> Result<Vec<HistoryEntry>, AppError> {
    Ok(core.history_list(&connection_id, limit, query).await?)
}

#[tauri::command]
pub async fn history_add(core: State<'_, Core>, entry: HistoryEntry) -> Result<(), AppError> {
    Ok(core.history_add(entry).await?)
}

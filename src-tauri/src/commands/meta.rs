use natidb_core::model::{CompletionSchema, DbObject, DbObjectRef, ObjectKind, TableInfo};
use natidb_core::{AppError, Core};
use tauri::State;

#[tauri::command]
pub async fn list_objects(
    core: State<'_, Core>,
    session_id: String,
    parent: Option<DbObjectRef>,
    kind_filter: Option<ObjectKind>,
) -> Result<Vec<DbObject>, AppError> {
    Ok(core.list_objects(&session_id, parent, kind_filter).await?)
}

#[tauri::command]
pub async fn describe_table(
    core: State<'_, Core>,
    session_id: String,
    object: DbObjectRef,
) -> Result<TableInfo, AppError> {
    Ok(core.describe_table(&session_id, object).await?)
}

#[tauri::command]
pub async fn completion_schema(
    core: State<'_, Core>,
    session_id: String,
    database: Option<String>,
) -> Result<CompletionSchema, AppError> {
    Ok(core.completion_schema(&session_id, database).await?)
}

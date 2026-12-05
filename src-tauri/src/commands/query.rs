use natidb_core::model::{
    ApplyResult, DbObjectRef, Page, StatementResult, TableEdits, TablePage, TablePageRequest,
};
use natidb_core::sql::{app_error, read_only_refusal};
use natidb_core::{AppError, Core};
use tauri::State;

#[tauri::command]
pub async fn execute(
    core: State<'_, Core>,
    session_id: String,
    sql: String,
    page_size: u32,
    continue_on_error: Option<bool>,
    database: Option<String>,
) -> Result<Vec<StatementResult>, AppError> {
    let results = core
        .execute_in(
            &session_id,
            &sql,
            page_size,
            continue_on_error.unwrap_or(false),
            database,
        )
        .await
        .map_err(app_error)?;
    // A read-only connection that refused the script answers with the `read_only` code.
    match read_only_refusal(&results) {
        Some(refusal) => Err(refusal),
        None => Ok(results),
    }
}

/// One LIMIT/OFFSET page of a table on the session's metadata pool (never the editor connection).
#[tauri::command]
pub async fn table_page(
    core: State<'_, Core>,
    session_id: String,
    request: TablePageRequest,
) -> Result<TablePage, AppError> {
    core.table_page(&session_id, request)
        .await
        .map_err(app_error)
}

/// Total rows of a table (optionally filtered). Costly on big tables, so the UI calls it only on
/// an explicit user action (Last page, fetch all, "calculate total").
#[tauri::command]
pub async fn table_count(
    core: State<'_, Core>,
    session_id: String,
    object: DbObjectRef,
    filter: Option<String>,
) -> Result<u64, AppError> {
    core.table_count(&session_id, object, filter)
        .await
        .map_err(app_error)
}

#[tauri::command]
pub async fn fetch_page(
    core: State<'_, Core>,
    query_id: String,
    page_size: u32,
) -> Result<Page, AppError> {
    Ok(core.fetch_page(&query_id, page_size).await?)
}

#[tauri::command]
pub async fn close_query(core: State<'_, Core>, query_id: String) -> Result<(), AppError> {
    Ok(core.close_query(&query_id).await?)
}

/// Applies the table viewer's pending changes in one transaction (all or nothing).
#[tauri::command]
pub async fn apply_table_edits(
    core: State<'_, Core>,
    session_id: String,
    object: DbObjectRef,
    edits: TableEdits,
) -> Result<ApplyResult, AppError> {
    core.apply_table_edits(&session_id, object, edits)
        .await
        .map_err(app_error)
}

/// The statements `apply_table_edits` would run, with values rendered for review.
#[tauri::command]
pub async fn preview_table_edits(
    core: State<'_, Core>,
    session_id: String,
    object: DbObjectRef,
    edits: TableEdits,
) -> Result<Vec<String>, AppError> {
    core.preview_table_edits(&session_id, object, edits)
        .await
        .map_err(app_error)
}

#[tauri::command]
pub async fn cancel(core: State<'_, Core>, session_id: String) -> Result<(), AppError> {
    Ok(core.cancel(&session_id).await?)
}

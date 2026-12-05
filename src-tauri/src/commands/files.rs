use natidb_core::files::ExportHandle;
use natidb_core::model::{ScriptFile, WorkspaceState};
use natidb_core::{AppError, Core, CoreError};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
pub async fn list_recent_scripts(
    core: State<'_, Core>,
    limit: u32,
) -> Result<Vec<ScriptFile>, AppError> {
    Ok(core.list_recent_scripts(limit).await?)
}

#[tauri::command]
pub async fn new_script(
    core: State<'_, Core>,
    connection_id: Option<String>,
    database: Option<String>,
) -> Result<ScriptFile, AppError> {
    Ok(core.new_script_in(connection_id, database).await?)
}

/// Remembers the connection and database (or schema) a script runs against.
#[tauri::command]
pub async fn set_script_context(
    core: State<'_, Core>,
    path: String,
    connection_id: Option<String>,
    database: Option<String>,
) -> Result<ScriptFile, AppError> {
    Ok(core
        .set_script_context(&path, connection_id, database)
        .await?)
}

#[tauri::command]
pub async fn read_script(core: State<'_, Core>, path: String) -> Result<String, AppError> {
    Ok(core.read_script(&path).await?)
}

#[tauri::command]
pub async fn write_script(
    core: State<'_, Core>,
    path: String,
    content: String,
) -> Result<ScriptFile, AppError> {
    Ok(core.write_script(&path, &content).await?)
}

#[tauri::command]
pub async fn rename_script(
    core: State<'_, Core>,
    path: String,
    new_name: String,
) -> Result<ScriptFile, AppError> {
    Ok(core.rename_script(&path, &new_name).await?)
}

#[tauri::command]
pub async fn delete_script(core: State<'_, Core>, path: String) -> Result<(), AppError> {
    Ok(core.delete_script(&path).await?)
}

/// Native open dialog for a `.sql` file. Only the path the user picks is allowlisted; the webview
/// never supplies a path.
#[tauri::command]
pub async fn pick_external_script(
    app: AppHandle,
    core: State<'_, Core>,
) -> Result<Option<ScriptFile>, AppError> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("SQL script", &["sql"])
            .blocking_pick_file()
    })
    .await
    .map_err(|e| CoreError::Other(format!("dialog task failed: {e}")))?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|e| CoreError::Invalid(format!("unusable path from dialog: {e}")))?;
    Ok(Some(
        core.register_picked_script(&path.to_string_lossy()).await?,
    ))
}

/// Native save dialog, then opens the chosen file for streamed writes. `None` when cancelled.
#[tauri::command]
pub async fn export_begin(
    app: AppHandle,
    core: State<'_, Core>,
    default_name: String,
    format: String,
) -> Result<Option<ExportHandle>, AppError> {
    let ext = match format.as_str() {
        "csv" | "json" => format.clone(),
        other => return Err(CoreError::Invalid(format!("unknown export format: {other}")).into()),
    };
    // The suggested name comes from the webview: keep only a plain file name.
    let name = std::path::Path::new(&default_name)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| format!("export.{ext}"));
    let filter_ext = ext.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_file_name(name)
            .add_filter(filter_ext.to_uppercase(), &[filter_ext.as_str()])
            .blocking_save_file()
    })
    .await
    .map_err(|e| CoreError::Other(format!("dialog task failed: {e}")))?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let mut path = picked
        .into_path()
        .map_err(|e| CoreError::Invalid(format!("unusable path from dialog: {e}")))?;
    if path.extension().is_none() {
        path.set_extension(&ext);
    }
    Ok(Some(core.export_begin_at(&path.to_string_lossy()).await?))
}

#[tauri::command]
pub async fn export_append(
    core: State<'_, Core>,
    id: String,
    chunk: String,
) -> Result<(), AppError> {
    Ok(core.export_append(&id, &chunk).await?)
}

#[tauri::command]
pub async fn export_finish(core: State<'_, Core>, id: String) -> Result<(), AppError> {
    Ok(core.export_finish(&id).await?)
}

/// Closes the export and deletes the partial file.
#[tauri::command]
pub async fn export_abort(core: State<'_, Core>, id: String) -> Result<(), AppError> {
    Ok(core.export_abort(&id).await?)
}

#[tauri::command]
pub async fn load_workspace(core: State<'_, Core>) -> Result<WorkspaceState, AppError> {
    Ok(core.load_workspace().await?)
}

#[tauri::command]
pub async fn save_workspace(core: State<'_, Core>, state: WorkspaceState) -> Result<(), AppError> {
    Ok(core.save_workspace(state).await?)
}

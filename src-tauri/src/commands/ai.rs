use natidb_core::model::{
    AiConfig, AiGenerateRequest, AiKeyName, AiKeyPresence, AiProgress, AiResult, AiTestResult,
    AiTranscribeRequest,
};
use natidb_core::{AppError, Core};
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub async fn ai_key_presence(core: State<'_, Core>) -> Result<AiKeyPresence, AppError> {
    Ok(core.ai_key_presence().await?)
}

/// `None` or an empty value deletes the key. Key values never come back to the UI.
#[tauri::command]
pub async fn ai_set_key(
    core: State<'_, Core>,
    name: AiKeyName,
    value: Option<String>,
) -> Result<(), AppError> {
    Ok(core.ai_set_key(name, value).await?)
}

#[tauri::command]
pub async fn ai_list_models(
    core: State<'_, Core>,
    config: AiConfig,
) -> Result<Vec<String>, AppError> {
    Ok(core.ai_list_models(config).await?)
}

#[tauri::command]
pub async fn ai_test(core: State<'_, Core>, config: AiConfig) -> Result<AiTestResult, AppError> {
    Ok(core.ai_test(config).await?)
}

/// Runs the agent; progress lines go out as `ai-progress` events.
#[tauri::command]
pub async fn ai_generate(
    app: AppHandle,
    core: State<'_, Core>,
    request: AiGenerateRequest,
) -> Result<AiResult, AppError> {
    let emit = move |p: AiProgress| {
        let _ = app.emit("ai-progress", p);
    };
    Ok(core.ai_generate(request, emit).await?)
}

#[tauri::command]
pub async fn ai_cancel(core: State<'_, Core>, request_id: String) -> Result<(), AppError> {
    core.ai_cancel(&request_id);
    Ok(())
}

#[tauri::command]
pub async fn ai_transcribe(
    core: State<'_, Core>,
    request: AiTranscribeRequest,
) -> Result<String, AppError> {
    Ok(core.ai_transcribe(request).await?)
}

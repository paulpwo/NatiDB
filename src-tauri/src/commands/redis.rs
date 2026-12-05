use natidb_core::model::{RedisScan, RedisValue};
use natidb_core::{AppError, Core};
use tauri::State;

#[tauri::command]
pub async fn redis_scan(
    core: State<'_, Core>,
    session_id: String,
    pattern: String,
    cursor: String,
    count: u32,
) -> Result<RedisScan, AppError> {
    Ok(core
        .redis_scan(&session_id, &pattern, &cursor, count)
        .await?)
}

#[tauri::command]
pub async fn redis_get(
    core: State<'_, Core>,
    session_id: String,
    key: String,
) -> Result<RedisValue, AppError> {
    Ok(core.redis_get(&session_id, &key).await?)
}

#[tauri::command]
pub async fn redis_command(
    core: State<'_, Core>,
    session_id: String,
    line: String,
) -> Result<serde_json::Value, AppError> {
    Ok(core.redis_command(&session_id, &line).await?)
}

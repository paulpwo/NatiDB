//! NatiDB Tauri shell: builds `Core` from the platform paths and registers every command.

mod commands;
#[cfg(desktop)]
mod menu;

use commands::{ai, connections, files, history, meta, query, redis, themes};
use natidb_core::{AppPaths, Core};
use tauri::Manager;

const WORKER_THREADS: usize = 2;
const MAX_BLOCKING_THREADS: usize = 16;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Tauri's default runtime starts one worker per core; a DB client is I/O bound and mostly idle, so a small pool
    // keeps thread stacks and wakeups down. Blocking work (keychain, files) has its own capped pool.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(WORKER_THREADS)
        .max_blocking_threads(MAX_BLOCKING_THREADS)
        .thread_name("natidb-worker")
        .enable_all()
        .build()
        .expect("failed to start the async runtime");
    // The handle does not own the runtime: `runtime` must stay alive until the app exits.
    tauri::async_runtime::set(runtime.handle().clone());

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let resolver = app.path();
            let paths = AppPaths::new(resolver.app_config_dir()?, resolver.app_data_dir()?);
            paths.ensure()?;
            app.manage(Core::new(paths));
            // Self-update is desktop only; the endpoint and public key come from tauri.conf.json.
            #[cfg(desktop)]
            {
                app.handle()
                    .plugin(tauri_plugin_updater::Builder::new().build())?;
                // Native menu: custom items are forwarded to the frontend as one `menu` event.
                app.set_menu(menu::build(app.handle())?)?;
                app.on_menu_event(|app, event| menu::on_event(app, event.id().as_ref()));
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            connections::list_connections,
            connections::save_connection,
            connections::delete_connection,
            connections::secrets_presence,
            connections::test_connection,
            connections::connect,
            connections::disconnect,
            connections::list_sessions,
            query::execute,
            query::fetch_page,
            query::table_page,
            query::table_count,
            query::apply_table_edits,
            query::preview_table_edits,
            query::close_query,
            query::cancel,
            meta::list_objects,
            meta::describe_table,
            meta::completion_schema,
            redis::redis_scan,
            redis::redis_get,
            redis::redis_command,
            files::list_recent_scripts,
            files::new_script,
            files::set_script_context,
            files::read_script,
            files::write_script,
            files::rename_script,
            files::delete_script,
            files::load_workspace,
            files::save_workspace,
            files::pick_external_script,
            files::export_begin,
            files::export_append,
            files::export_finish,
            files::export_abort,
            themes::list_user_themes,
            themes::themes_dir,
            history::history_list,
            history::history_add,
            ai::ai_key_presence,
            ai::ai_set_key,
            ai::ai_list_models,
            ai::ai_test,
            ai::ai_generate,
            ai::ai_cancel,
            ai::ai_transcribe,
        ])
        .run(tauri::generate_context!())
        .expect("error while running NatiDB");
    drop(runtime);
}

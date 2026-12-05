//! T6: scripts directory, recent list, path guard and workspace state through the public Core API.

use natidb_core::files::safe_folder_name;
use natidb_core::model::{DbObjectRef, TabState, WorkspaceState};
use natidb_core::{AppPaths, Core};
use std::path::Path;

fn core() -> (tempfile::TempDir, Core) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = AppPaths::new(tmp.path().join("cfg"), tmp.path().join("data"));
    paths.ensure().unwrap();
    (tmp, Core::new(paths))
}

fn s(p: &Path) -> String {
    p.to_str().unwrap().to_string()
}

#[test]
fn folder_names_are_filesystem_safe() {
    assert_eq!(safe_folder_name("prod"), "prod");
    assert_eq!(safe_folder_name("my db/prod:1?"), "my db_prod_1_");
    assert_eq!(safe_folder_name("  ..hidden  "), "_hidden");
    assert_eq!(safe_folder_name("../.."), "___");
    assert_eq!(safe_folder_name("   "), "_unbound");
}

#[tokio::test]
async fn script_numbers_are_unique_across_connection_folders() {
    let (_t, core) = core();
    let a = core.new_script(None).await.unwrap();
    assert_eq!(a.name, "Script-1.sql");
    // A script bound to a connection lives in another folder but must not reuse "Script-1".
    let b = core
        .new_script_in(Some("11111111-1111-4111-8111-111111111111".into()), None)
        .await
        .unwrap();
    assert_eq!(b.name, "Script-2.sql");
    let c = core.new_script(None).await.unwrap();
    assert_eq!(c.name, "Script-3.sql");
}

#[tokio::test]
async fn new_script_uses_next_free_number_in_unbound_folder() {
    let (_t, core) = core();
    let a = core.new_script(None).await.unwrap();
    assert_eq!(a.name, "Script-1.sql");
    assert_eq!(a.connection_id, None);
    assert_eq!(
        Path::new(&a.path),
        core.paths.scripts_dir.join("_unbound/Script-1.sql")
    );
    assert_eq!(std::fs::read_to_string(&a.path).unwrap(), "");
    let b = core.new_script(None).await.unwrap();
    assert_eq!(b.name, "Script-2.sql");
    core.delete_script(&a.path).await.unwrap();
    assert!(!Path::new(&a.path).exists());
    let c = core.new_script(None).await.unwrap();
    assert_eq!(c.name, "Script-3.sql");
}

#[tokio::test]
async fn new_script_for_a_connection_keeps_the_binding() {
    let (_t, core) = core();
    let f = core.new_script(Some("conn-1".into())).await.unwrap();
    assert_eq!(f.connection_id.as_deref(), Some("conn-1"));
    assert!(Path::new(&f.path).starts_with(&core.paths.scripts_dir));
    assert!(!Path::new(&f.path).starts_with(core.paths.scripts_dir.join("_unbound")));
    let listed = core.list_recent_scripts(10).await.unwrap();
    assert_eq!(listed[0].connection_id.as_deref(), Some("conn-1"));
}

#[tokio::test]
async fn write_is_atomic_and_round_trips() {
    let (_t, core) = core();
    let f = core.new_script(None).await.unwrap();
    let w = core.write_script(&f.path, "select 1;").await.unwrap();
    assert_eq!(w.path, f.path);
    assert_eq!(core.read_script(&f.path).await.unwrap(), "select 1;");
    core.write_script(&f.path, "select 2; -- ñ").await.unwrap();
    assert_eq!(core.read_script(&f.path).await.unwrap(), "select 2; -- ñ");
    let leftovers: Vec<_> = std::fs::read_dir(Path::new(&f.path).parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(leftovers, vec!["Script-1.sql".to_string()]);
}

#[tokio::test]
async fn paths_outside_scripts_are_refused_until_opened_explicitly() {
    let (t, core) = core();
    let outside = t.path().join("elsewhere.sql");
    std::fs::write(&outside, "select 9;").unwrap();
    let outside_s = s(&outside);

    for err in [
        core.read_script(&outside_s).await.unwrap_err(),
        core.write_script(&outside_s, "x").await.unwrap_err(),
        core.delete_script(&outside_s).await.unwrap_err(),
    ] {
        assert_eq!(err.code(), "invalid");
    }
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "select 9;");

    // Traversal through the scripts dir is refused too.
    let sneaky = format!(
        "{}/_unbound/../../../elsewhere.sql",
        s(&core.paths.scripts_dir)
    );
    assert_eq!(
        core.read_script(&sneaky).await.unwrap_err().code(),
        "invalid"
    );

    let opened = core.register_picked_script(&outside_s).await.unwrap();
    assert_eq!(opened.name, "elsewhere.sql");
    assert_eq!(core.read_script(&outside_s).await.unwrap(), "select 9;");
    core.write_script(&outside_s, "select 10;").await.unwrap();
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "select 10;");

    // The allowlist survives a restart (a new Core on the same paths).
    let again = Core::new(core.paths.clone());
    assert_eq!(again.read_script(&outside_s).await.unwrap(), "select 10;");

    // Another file next to it is still refused.
    let other = t.path().join("other.sql");
    std::fs::write(&other, "x").unwrap();
    assert_eq!(
        again.read_script(&s(&other)).await.unwrap_err().code(),
        "invalid"
    );
}

#[tokio::test]
async fn register_picked_script_requires_an_existing_file() {
    let (t, core) = core();
    let missing = s(&t.path().join("nope.sql"));
    assert_eq!(
        core.register_picked_script(&missing)
            .await
            .unwrap_err()
            .code(),
        "not_found"
    );
    assert_eq!(
        core.register_picked_script("relative.sql")
            .await
            .unwrap_err()
            .code(),
        "invalid"
    );
}

#[tokio::test]
async fn recent_list_orders_by_our_write_time_and_honors_limit() {
    let (_t, core) = core();
    let a = core.new_script(None).await.unwrap();
    let b = core.new_script(None).await.unwrap();
    let c = core.new_script(None).await.unwrap();
    core.write_script(&a.path, "a").await.unwrap();
    core.write_script(&b.path, "b").await.unwrap();
    core.write_script(&c.path, "c").await.unwrap();
    core.write_script(&a.path, "a2").await.unwrap();

    let names: Vec<_> = core
        .list_recent_scripts(10)
        .await
        .unwrap()
        .into_iter()
        .map(|f| f.name)
        .collect();
    assert_eq!(names, ["Script-1.sql", "Script-3.sql", "Script-2.sql"]);
    assert_eq!(core.list_recent_scripts(2).await.unwrap().len(), 2);

    // Deleted files and renamed files follow the index.
    core.delete_script(&c.path).await.unwrap();
    let renamed = core.rename_script(&b.path, "report").await.unwrap();
    assert_eq!(renamed.name, "report.sql");
    let after = core.list_recent_scripts(10).await.unwrap();
    let after_names: Vec<_> = after.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(after_names, ["Script-1.sql", "report.sql"]);
    assert!(!Path::new(&b.path).exists());
    assert_eq!(std::fs::read_to_string(&renamed.path).unwrap(), "b");
}

#[tokio::test]
async fn rename_refuses_path_separators_and_existing_targets() {
    let (_t, core) = core();
    let a = core.new_script(None).await.unwrap();
    let b = core.new_script(None).await.unwrap();
    assert_eq!(
        core.rename_script(&a.path, "../x")
            .await
            .unwrap_err()
            .code(),
        "invalid"
    );
    assert_eq!(
        core.rename_script(&a.path, &b.name)
            .await
            .unwrap_err()
            .code(),
        "invalid"
    );
    assert!(Path::new(&a.path).exists());
}

#[tokio::test]
async fn workspace_round_trips_and_defaults_when_missing_or_corrupt() {
    let (_t, core) = core();
    let empty = core.load_workspace().await.unwrap();
    assert!(empty.tabs.is_empty());
    assert_eq!(empty.active_tab, None);

    let state = WorkspaceState {
        tabs: vec![
            TabState {
                id: "t1".into(),
                kind: "sql".into(),
                path: Some("/s/a.sql".into()),
                connection_id: Some("c1".into()),
                cursor: Some(12),
                scroll_top: Some(340),
                object: None,
                database: Some("shop".into()),
            },
            TabState {
                id: "t2".into(),
                kind: "table".into(),
                path: None,
                connection_id: Some("c1".into()),
                cursor: None,
                scroll_top: None,
                object: Some(DbObjectRef {
                    database: None,
                    schema: Some("public".into()),
                    name: "users".into(),
                }),
                database: None,
            },
        ],
        active_tab: Some("t2".into()),
        sidebar_width: 300,
        theme: "natidb-light".into(),
    };
    core.save_workspace(state.clone()).await.unwrap();
    assert_eq!(core.load_workspace().await.unwrap(), state);

    // A corrupt file never blocks startup.
    std::fs::write(core.paths.workspace_file(), "{ not json").unwrap();
    assert!(core.load_workspace().await.unwrap().tabs.is_empty());
}

#[tokio::test]
async fn export_handle_writes_the_exact_content() {
    let (t, core) = core();
    let target = t.path().join("out/result.csv");
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    let h = core.export_begin_at(&s(&target)).await.unwrap();
    core.export_append(&h.id, "a,b\n").await.unwrap();
    core.export_append(&h.id, "1,2\n").await.unwrap();
    core.export_finish(&h.id).await.unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "a,b\n1,2\n");
    // A second export truncates the previous content.
    let h = core.export_begin_at(&s(&target)).await.unwrap();
    core.export_append(&h.id, "x").await.unwrap();
    core.export_finish(&h.id).await.unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "x");
    assert_eq!(
        std::fs::read_dir(target.parent().unwrap()).unwrap().count(),
        1
    );
    assert_eq!(
        core.export_begin_at("rel.csv").await.unwrap_err().code(),
        "invalid"
    );
}

#[tokio::test]
async fn script_context_persists_in_the_recent_list() {
    let (_t, core) = core();
    let a = core
        .new_script_in(Some("c1".into()), Some("shop".into()))
        .await
        .unwrap();
    assert_eq!(a.database.as_deref(), Some("shop"));
    let b = core.new_script(Some("c1".into())).await.unwrap();
    assert_eq!(b.database, None);

    let moved = core
        .set_script_context(&b.path, Some("c2".into()), Some("sales".into()))
        .await
        .unwrap();
    assert_eq!(moved.connection_id.as_deref(), Some("c2"));
    // A plain write keeps the binding.
    core.write_script(&b.path, "select 1").await.unwrap();
    let recent = core.list_recent_scripts(10).await.unwrap();
    let got = recent.iter().find(|f| f.path == b.path).unwrap();
    assert_eq!(got.connection_id.as_deref(), Some("c2"));
    assert_eq!(got.database.as_deref(), Some("sales"));
    // Rename keeps it too.
    let renamed = core.rename_script(&b.path, "Renamed").await.unwrap();
    assert_eq!(renamed.database.as_deref(), Some("sales"));
    // Clearing the database is possible.
    let cleared = core
        .set_script_context(&renamed.path, Some("c2".into()), None)
        .await
        .unwrap();
    assert_eq!(cleared.database, None);
}

#[tokio::test]
async fn recent_index_without_database_still_loads() {
    let (t, core) = core();
    let a = core.new_script(Some("c1".into())).await.unwrap();
    let recent_file = t.path().join("data").join("recent.json");
    let json = std::fs::read_to_string(&recent_file).unwrap();
    assert!(!json.contains("database"));
    let list = core.list_recent_scripts(10).await.unwrap();
    assert_eq!(list[0].path, a.path);
    assert_eq!(list[0].database, None);
}

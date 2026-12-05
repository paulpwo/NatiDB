//! T11 (F-4): a failed apply reports how many statements ran before the failing one
//! (`failure.applied`), in the documented order: updates, then inserts, then deletes. Needs
//! NATIDB_IT=1 and the dev stack; objects are prefixed `t11_` and cleaned up.

mod common;
mod common_t3;
mod common_t7;

use natidb_core::model::*;
use natidb_core::Core;
use serde_json::json;

use common::test_core;
use common_t3::rows;
use common_t7::{base, pw};

fn cv(c: &str, v: Cell) -> ColumnValue {
    ColumnValue {
        column: c.into(),
        value: v,
    }
}

async fn session(core: &Core, engine: Engine) -> String {
    let (name, port) = match engine {
        Engine::Mysql => ("t11-mysql", 13306),
        Engine::Mariadb => ("t11-mariadb", 13307),
        _ => ("t11-pg", 15432),
    };
    let saved = core
        .save_connection(base(name, engine, "127.0.0.1", port), pw("natidb"))
        .await
        .unwrap();
    core.connect(&saved.id).await.unwrap().session_id
}

/// One update, one insert, then a delete of a row that does not exist (the third statement fails).
fn edits() -> TableEdits {
    TableEdits {
        updates: vec![RowUpdate {
            key: vec![cv("id", json!(1))],
            set: vec![cv("note", json!("changed"))],
        }],
        inserts: vec![RowInsert {
            values: vec![cv("id", json!(3)), cv("note", json!("three"))],
        }],
        deletes: vec![RowDelete {
            key: vec![cv("id", json!(99))],
        }],
    }
}

async fn setup(core: &Core, sid: &str, table: &str, suffix: &str) {
    core.execute(
        sid,
        &format!(
            "DROP TABLE IF EXISTS {table}; \
             CREATE TABLE {table} (id INT PRIMARY KEY, note VARCHAR(20)){suffix}; \
             INSERT INTO {table} VALUES (1, 'one'), (2, 'two')"
        ),
        10,
        false,
    )
    .await
    .unwrap();
}

fn object(table: &str, engine: Engine) -> DbObjectRef {
    DbObjectRef {
        database: matches!(engine, Engine::Mysql | Engine::Mariadb).then(|| "natidb".into()),
        schema: None,
        name: table.into(),
    }
}

#[tokio::test]
async fn t11_myisam_failure_reports_the_statements_that_stay_saved() {
    if !common_t3::enabled() {
        eprintln!("skipped: set NATIDB_IT=1 to run");
        return;
    }
    for engine in [Engine::Mysql, Engine::Mariadb] {
        let tmp = tempfile::tempdir().unwrap();
        let core = test_core(tmp.path());
        let sid = session(&core, engine).await;
        setup(&core, &sid, "t11_applied_myisam", " ENGINE=MyISAM").await;
        let res = core
            .apply_table_edits(&sid, object("t11_applied_myisam", engine), edits())
            .await
            .unwrap();
        let after = core
            .execute(
                &sid,
                "SELECT id, note FROM t11_applied_myisam ORDER BY id",
                10,
                false,
            )
            .await
            .unwrap();
        let saved = rows(&after[0]).to_vec();
        core.execute(&sid, "DROP TABLE IF EXISTS t11_applied_myisam", 10, true)
            .await
            .unwrap();
        assert!(!res.ok);
        let f = res.failure.unwrap();
        assert_eq!(f.index, 2, "{engine:?}");
        assert_eq!(f.applied, 2, "{engine:?}: the update and the insert ran");
        assert_eq!(saved.len(), 3, "{engine:?}: the insert really stayed");
        assert_eq!(saved[0][1], json!("changed"), "{engine:?}");
    }
}

#[tokio::test]
async fn t11_transactional_failure_rolls_everything_back_but_still_counts_what_ran() {
    if !common_t3::enabled() {
        eprintln!("skipped: set NATIDB_IT=1 to run");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let sid = session(&core, Engine::Postgres).await;
    setup(&core, &sid, "t11_applied_pg", "").await;
    let res = core
        .apply_table_edits(&sid, object("t11_applied_pg", Engine::Postgres), edits())
        .await
        .unwrap();
    let after = core
        .execute(
            &sid,
            "SELECT id, note FROM t11_applied_pg ORDER BY id",
            10,
            false,
        )
        .await
        .unwrap();
    let left = rows(&after[0]).to_vec();
    core.execute(&sid, "DROP TABLE IF EXISTS t11_applied_pg", 10, true)
        .await
        .unwrap();
    let f = res.failure.unwrap();
    assert_eq!((f.index, f.applied), (2, 2));
    assert!(f.message.contains("nothing was saved"), "{}", f.message);
    assert_eq!(left.len(), 2, "rolled back");
    assert_eq!(left[0][1], json!("one"), "rolled back");
}

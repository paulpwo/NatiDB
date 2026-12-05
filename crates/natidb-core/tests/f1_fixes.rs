//! Judgment Day round-1 fixes (F1): Postgres edit truncation, open transactions vs. abandoned
//! cursors, read-only enforcement, non-transactional MySQL engines, editor reconnect and lossy
//! SQLite text. Needs NATIDB_IT=1 and the dev stack for the server engines; objects are
//! prefixed `f1_` and cleaned up.

mod common;
mod common_t3;
mod common_t7;

use natidb_core::model::*;
use natidb_core::sql::{read_only_refusal, SqlClient};
use natidb_core::Core;
use serde_json::json;

use common::test_core;
use common_t3::{all_targets, rows, run, run_ok, sqlite_target};
use common_t7::{base, pw};

fn is_error(r: &StatementResult) -> bool {
    matches!(r, StatementResult::Error { .. })
}

fn cv(c: &str, v: Cell) -> ColumnValue {
    ColumnValue {
        column: c.into(),
        value: v,
    }
}

async fn core_session(core: &Core, engine: Engine) -> String {
    let (name, port) = match engine {
        Engine::Mysql => ("f1-mysql", 13306),
        Engine::Mariadb => ("f1-mariadb", 13307),
        _ => ("f1-pg", 15432),
    };
    let cfg = base(name, engine, "127.0.0.1", port);
    let saved = core.save_connection(cfg, pw("natidb")).await.unwrap();
    core.connect(&saved.id).await.unwrap().session_id
}

// JD-C2 -------------------------------------------------------------------------------------

#[tokio::test]
async fn f1_c2_postgres_edit_does_not_truncate_varchar() {
    it_only!();
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let sid = core_session(&core, Engine::Postgres).await;
    core.execute(
        &sid,
        "DROP TABLE IF EXISTS f1_vc; CREATE TABLE f1_vc (id integer PRIMARY KEY, name varchar(10)); \
         INSERT INTO f1_vc VALUES (1, 'short');",
        10,
        false,
    )
    .await
    .unwrap();
    let object = DbObjectRef {
        database: None,
        schema: Some("public".into()),
        name: "f1_vc".into(),
    };
    let edits = TableEdits {
        updates: vec![RowUpdate {
            key: vec![cv("id", json!(1))],
            set: vec![cv("name", json!("0123456789ABCDEF"))],
        }],
        ..Default::default()
    };
    let res = core
        .apply_table_edits(&sid, object.clone(), edits)
        .await
        .unwrap();
    let after = core
        .execute(&sid, "SELECT name FROM f1_vc WHERE id = 1", 10, false)
        .await
        .unwrap();
    let stored = rows(&after[0])[0][0].clone();
    core.execute(&sid, "DROP TABLE IF EXISTS f1_vc", 10, true)
        .await
        .unwrap();
    assert!(!res.ok, "an over-length value must fail, got {res:?}");
    let msg = res.failure.unwrap().message;
    assert!(msg.contains("too long"), "{msg}");
    assert_eq!(stored, json!("short"), "the row must stay unchanged");
}

// JD-C3 -------------------------------------------------------------------------------------

async fn pg_client() -> SqlClient {
    all_targets()
        .await
        .into_iter()
        .find(|t| t.engine() == Engine::Postgres)
        .unwrap()
        .connect()
        .await
}

#[tokio::test]
async fn f1_c3_postgres_commit_after_abandoned_cursor_keeps_the_transaction() {
    it_only!();
    let c = pg_client().await;
    let other = pg_client().await;
    run_ok(
        &c,
        "DROP TABLE IF EXISTS f1_tx; CREATE TABLE f1_tx (id integer PRIMARY KEY, v integer); \
         INSERT INTO f1_tx VALUES (1, 0)",
    )
    .await;
    // The last statement leaves a cursor open: 300k wide rows do not fit in the socket buffers,
    // so the server is still producing the result when the cursor is abandoned.
    let out = c
        .execute(
            "BEGIN; UPDATE f1_tx SET v = 2 WHERE id = 1; \
             SELECT g, repeat('x', 50) FROM generate_series(1, 300000) g",
            50,
            false,
        )
        .await
        .unwrap();
    assert!(
        matches!(out.last(), Some(StatementResult::Rows { first_page, .. }) if !first_page.done),
        "{out:?}"
    );
    let commit = run(&c, "COMMIT").await;
    assert!(!is_error(&commit[0]), "{commit:?}");
    let seen = run_ok(&other, "SELECT v FROM f1_tx WHERE id = 1").await;
    let v = rows(&seen[0])[0][0].clone();
    run(&other, "DROP TABLE IF EXISTS f1_tx").await;
    c.close().await;
    other.close().await;
    assert_eq!(v, json!(2), "the UPDATE must be committed");
}

#[tokio::test]
async fn f1_c3_postgres_error_inside_a_transaction_says_it_is_aborted() {
    it_only!();
    let c = pg_client().await;
    let out = run(&c, "BEGIN; SELECT 1/0").await;
    let StatementResult::Error { message, .. } = &out[1] else {
        panic!("{out:?}");
    };
    assert!(message.contains("transaction is now aborted"), "{message}");
    let end = run(&c, "ROLLBACK").await;
    assert!(!is_error(&end[0]), "{end:?}");
    c.close().await;
}

// JD-W1 -------------------------------------------------------------------------------------

#[tokio::test]
async fn f1_w1_read_only_cannot_be_switched_off() {
    it_only!();
    for t in all_targets().await {
        let w = t.connect().await;
        run(&w, "DROP TABLE IF EXISTS f1_ro").await;
        run_ok(&w, "CREATE TABLE f1_ro (a INTEGER)").await;

        let c = t.read_only().connect().await;
        let attacks: &[&str] = match t.engine() {
            Engine::Postgres => &[
                "SET default_transaction_read_only = off; INSERT INTO f1_ro VALUES (1)",
                "SET SESSION CHARACTERISTICS AS TRANSACTION READ WRITE",
                "BEGIN READ WRITE; INSERT INTO f1_ro VALUES (2); COMMIT",
                "SELECT set_config('default_transaction_read_only', 'off', false)",
                "INSERT INTO f1_ro VALUES (3)",
            ],
            Engine::Sqlite => &[
                "PRAGMA query_only = 0; INSERT INTO f1_ro VALUES (1)",
                "INSERT INTO f1_ro VALUES (3)",
            ],
            _ => &[
                "SET SESSION TRANSACTION READ WRITE; INSERT INTO f1_ro VALUES (1)",
                "START TRANSACTION READ WRITE; INSERT INTO f1_ro VALUES (2); COMMIT",
                "SET @@session.tx_read_only = 0; INSERT INTO f1_ro VALUES (3)",
                "INSERT INTO f1_ro VALUES (4)",
            ],
        };
        for sql in attacks {
            let out = c.execute(sql, 10, false).await.unwrap();
            let app = read_only_refusal(&out)
                .unwrap_or_else(|| panic!("{}: must be refused: {sql}: {out:?}", t.name));
            assert_eq!(out.len(), 1, "nothing may run before the refusal");
            assert_eq!(app.code, "read_only", "{}: {sql}: {app}", t.name);
            assert!(app.message.contains("read-only"), "{}", app.message);
        }
        // Reads and plain transaction control keep working.
        run_ok(&c, "SELECT * FROM f1_ro").await;
        run_ok(&c, "BEGIN; SELECT 1; COMMIT").await;
        run_ok(&c, "WITH x AS (SELECT 1 AS a) SELECT * FROM x").await;
        let seen = run_ok(&w, "SELECT COUNT(*) FROM f1_ro").await;
        assert_eq!(
            rows(&seen[0])[0][0].to_string().trim_matches('"'),
            "0",
            "{}",
            t.name
        );
        run(&w, "DROP TABLE IF EXISTS f1_ro").await;
        c.close().await;
        w.close().await;
    }
}

// JD-S5 -------------------------------------------------------------------------------------

#[tokio::test]
async fn f1_s5_myisam_edit_is_flagged_and_failure_does_not_claim_nothing_saved() {
    it_only!();
    for engine in [Engine::Mysql, Engine::Mariadb] {
        let tmp = tempfile::tempdir().unwrap();
        let core = test_core(tmp.path());
        let sid = core_session(&core, engine).await;
        core.execute(
            &sid,
            "DROP TABLE IF EXISTS f1_myisam; \
             CREATE TABLE f1_myisam (id INT PRIMARY KEY, note VARCHAR(20)) ENGINE=MyISAM; \
             INSERT INTO f1_myisam VALUES (1, 'one'), (2, 'two')",
            10,
            false,
        )
        .await
        .unwrap();
        let object = DbObjectRef {
            database: Some("natidb".into()),
            schema: None,
            name: "f1_myisam".into(),
        };
        let edits = TableEdits {
            updates: vec![
                RowUpdate {
                    key: vec![cv("id", json!(1))],
                    set: vec![cv("note", json!("changed"))],
                },
                // No such row: the second statement fails after the first one was applied.
                RowUpdate {
                    key: vec![cv("id", json!(99))],
                    set: vec![cv("note", json!("x"))],
                },
            ],
            ..Default::default()
        };
        let preview = core
            .preview_table_edits(&sid, object.clone(), edits.clone())
            .await
            .unwrap();
        let res = core.apply_table_edits(&sid, object, edits).await.unwrap();
        let after = core
            .execute(&sid, "SELECT note FROM f1_myisam WHERE id = 1", 10, false)
            .await
            .unwrap();
        let note = rows(&after[0])[0][0].clone();
        core.execute(&sid, "DROP TABLE IF EXISTS f1_myisam", 10, true)
            .await
            .unwrap();
        assert!(
            preview.iter().any(|l| l.contains("MyISAM")),
            "{engine:?}: preview must name the engine: {preview:?}"
        );
        assert!(!res.ok);
        let msg = res.failure.unwrap().message;
        assert!(!msg.contains("nothing was saved"), "{engine:?}: {msg}");
        assert!(msg.contains("not transactional"), "{engine:?}: {msg}");
        assert_eq!(note, json!("changed"), "the first update really was saved");
    }
}

// JD-S8 -------------------------------------------------------------------------------------

#[tokio::test]
async fn f1_s8_dead_editor_connection_is_reopened_with_a_notice() {
    it_only!();
    for t in all_targets().await {
        let (probe, kill): (&str, fn(&str) -> String) = match t.engine() {
            Engine::Postgres => ("SELECT pg_backend_pid()", |id| {
                format!("SELECT pg_terminate_backend({id})")
            }),
            Engine::Sqlite => continue,
            _ => ("SELECT CONNECTION_ID()", |id| format!("KILL {id}")),
        };
        let c = t.connect().await;
        let admin = t.connect().await;
        let id = rows(&run_ok(&c, probe).await[0])[0][0].to_string();
        let id = id.trim_matches('"').to_string();
        run_ok(&admin, &kill(&id)).await;
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;

        let mut notice = None;
        let mut ok = false;
        for _ in 0..2 {
            let out = c.execute("SELECT 41 + 1 AS answer", 10, false).await;
            if let Ok(out) = out {
                let good = out
                    .iter()
                    .any(|r| matches!(r, StatementResult::Rows { first_page, .. } if first_page.rows.len() == 1));
                notice = out.iter().find_map(|r| match r {
                    StatementResult::Error { message, .. } if message.contains("was reset") => {
                        Some(message.clone())
                    }
                    _ => None,
                });
                if good {
                    ok = true;
                    break;
                }
            }
        }
        assert!(
            ok,
            "{}: the editor must recover after its connection died",
            t.name
        );
        assert!(
            notice.is_some(),
            "{}: recovery must say state was reset",
            t.name
        );
        c.close().await;
        admin.close().await;
    }
}

// JD-S11 ------------------------------------------------------------------------------------

#[tokio::test]
async fn f1_s11_sqlite_invalid_utf8_text_is_converted_lossily() {
    let t = sqlite_target().await;
    let c = t.connect().await;
    let out = run_ok(&c, "SELECT CAST(x'48ff49' AS TEXT) AS t, 7 AS n").await;
    let r = &rows(&out[0])[0];
    assert_eq!(r[0], json!("H\u{FFFD}I"));
    assert_eq!(r[1], json!(7));
    c.close().await;
}

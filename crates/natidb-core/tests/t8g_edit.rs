//! Table editing (S11) against MySQL, PostgreSQL and SQLite. MySQL/Postgres need NATIDB_IT=1 and
//! the dev stack; SQLite always runs. Every object created here is prefixed `t8g_`.

mod common;
mod common_t7;

use natidb_core::model::*;
use natidb_core::{Core, CoreError};
use serde_json::json;

use common::{skip_without_it, test_core};
use common_t7::*;

struct Env {
    core: Core,
    engine: Engine,
    sid: String,
    quoted: String,
    _tmp: tempfile::TempDir,
}

fn q(engine: Engine, name: &str) -> String {
    match engine {
        Engine::Mysql | Engine::Mariadb => format!("`{}`", name.replace('`', "``")),
        _ => format!("\"{}\"", name.replace('"', "\"\"")),
    }
}

fn cv(c: &str, v: Cell) -> ColumnValue {
    ColumnValue {
        column: c.into(),
        value: v,
    }
}

fn obj(engine: Engine, name: &str) -> DbObjectRef {
    DbObjectRef {
        database: matches!(engine, Engine::Mysql).then(|| "natidb".to_string()),
        schema: matches!(engine, Engine::Postgres).then(|| "public".to_string()),
        name: name.into(),
    }
}

fn text(c: &Cell) -> String {
    match c {
        Cell::Null => "NULL".into(),
        Cell::String(s) => s.clone(),
        other => other.to_string(),
    }
}

async fn open(engine: Engine, read_only: bool, tmp: &tempfile::TempDir, core: &Core) -> String {
    let mut cfg = match engine {
        Engine::Mysql => base("t8g-mysql", Engine::Mysql, "127.0.0.1", 13306),
        Engine::Postgres => base("t8g-pg", Engine::Postgres, "127.0.0.1", 15432),
        _ => {
            let mut c = base("t8g-sqlite", Engine::Sqlite, "", 0);
            let path = tmp.path().join("t8g.db");
            if !path.exists() {
                std::fs::File::create(&path).unwrap();
            }
            c.sqlite_path = Some(path.to_string_lossy().into_owned());
            c.database = None;
            c.username = None;
            c
        }
    };
    cfg.read_only = read_only;
    let secrets = if engine == Engine::Sqlite {
        SecretsInput::default()
    } else {
        pw("natidb")
    };
    let saved = core.save_connection(cfg, secrets).await.unwrap();
    core.connect(&saved.id).await.unwrap().session_id
}

async fn setup(engine: Engine) -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let sid = open(engine, false, &tmp, &core).await;
    let quoted = if engine == Engine::Mysql {
        "t8g_q`x".to_string()
    } else {
        "t8g_q\"x".to_string()
    };
    let script = format!(
        "DROP TABLE IF EXISTS t8g_items; DROP TABLE IF EXISTS t8g_nopk; DROP TABLE IF EXISTS {qt};\n\
         CREATE TABLE t8g_items (id INTEGER PRIMARY KEY, note TEXT, qty INTEGER);\n\
         CREATE TABLE t8g_nopk (a INTEGER, b TEXT);\n\
         CREATE TABLE {qt} (id INTEGER PRIMARY KEY, {qc} TEXT);\n\
         INSERT INTO t8g_items (id, note, qty) VALUES (1, 'one', 10), (2, 'two', 20), (3, 'three', 30);\n\
         INSERT INTO t8g_nopk VALUES (1, 'x');\n\
         INSERT INTO {qt} (id, {qc}) VALUES (1, 'old');",
        qt = q(engine, &quoted),
        qc = q(engine, "we\"ird"),
    );
    let out = core.execute(&sid, &script, 100, false).await.unwrap();
    assert!(
        out.iter()
            .all(|r| !matches!(r, StatementResult::Error { .. })),
        "{out:?}"
    );
    Env {
        core,
        engine,
        sid,
        quoted,
        _tmp: tmp,
    }
}

impl Env {
    async fn rows(&self, sql: &str) -> Vec<Vec<String>> {
        let r = self.core.execute(&self.sid, sql, 100, false).await.unwrap();
        let (_, rows) = first_rows(&r);
        rows.iter().map(|r| r.iter().map(text).collect()).collect()
    }

    async fn item(&self, id: i64) -> Option<(String, String)> {
        let r = self
            .rows(&format!("SELECT note, qty FROM t8g_items WHERE id = {id}"))
            .await;
        r.first().map(|r| (r[0].clone(), r[1].clone()))
    }

    async fn apply(&self, name: &str, e: TableEdits) -> ApplyResult {
        self.core
            .apply_table_edits(&self.sid, obj(self.engine, name), e)
            .await
            .unwrap()
    }

    async fn cleanup(&self) {
        let q = q(self.engine, &self.quoted);
        let _ = self
            .core
            .execute(
                &self.sid,
                &format!("DROP TABLE IF EXISTS t8g_items; DROP TABLE IF EXISTS t8g_nopk; DROP TABLE IF EXISTS {q}"),
                10,
                true,
            )
            .await;
        let _ = self.core.disconnect(&self.sid).await;
    }
}

async fn scenario(engine: Engine) {
    let env = setup(engine).await;

    // The table viewer keeps a cursor open on its editor connection while the user edits; saving
    // must not be blocked by it (SQLite readers and writers share the file).
    let cursor_sid = open(engine, false, &env._tmp, &env.core).await;
    let held = env
        .core
        .execute(&cursor_sid, "SELECT * FROM t8g_items ORDER BY id", 1, false)
        .await
        .unwrap();
    assert!(matches!(&held[0], StatementResult::Rows { first_page, .. } if !first_page.done));

    // UPDATE with a value that would break string-built SQL: proves binding.
    let nasty = "it's \"q\"; DROP TABLE t8g_items; -- \\";
    let r = env
        .apply(
            "t8g_items",
            TableEdits {
                updates: vec![RowUpdate {
                    key: vec![cv("id", json!(1))],
                    set: vec![cv("note", json!(nasty)), cv("qty", json!(11))],
                }],
                ..Default::default()
            },
        )
        .await;
    assert!(r.ok, "{r:?}");
    assert_eq!((r.statements, r.rows_affected), (1, 1));
    assert_eq!(
        env.item(1).await,
        Some((nasty.to_string(), "11".to_string()))
    );
    assert_eq!(env.rows("SELECT count(*) FROM t8g_items").await[0][0], "3");

    // NULL, and an update that changes nothing still counts as one matched row.
    let r = env
        .apply(
            "t8g_items",
            TableEdits {
                updates: vec![
                    RowUpdate {
                        key: vec![cv("id", json!(2))],
                        set: vec![cv("note", Cell::Null)],
                    },
                    RowUpdate {
                        key: vec![cv("id", json!(3))],
                        set: vec![cv("qty", json!(30))],
                    },
                ],
                ..Default::default()
            },
        )
        .await;
    assert!(r.ok, "{r:?}");
    assert_eq!(env.item(2).await, Some(("NULL".into(), "20".into())));
    assert_eq!(env.item(3).await, Some(("three".into(), "30".into())));

    // INSERT (with a quote-and-semicolon value) and DELETE in one transaction.
    let r = env
        .apply(
            "t8g_items",
            TableEdits {
                inserts: vec![RowInsert {
                    values: vec![
                        cv("id", json!(10)),
                        cv("note", json!("a'b;c")),
                        cv("qty", json!(7)),
                    ],
                }],
                deletes: vec![RowDelete {
                    key: vec![cv("id", json!(3))],
                }],
                ..Default::default()
            },
        )
        .await;
    assert!(r.ok, "{r:?}");
    assert_eq!((r.statements, r.rows_affected), (2, 2));
    assert_eq!(env.item(10).await, Some(("a'b;c".into(), "7".into())));
    assert_eq!(env.item(3).await, None);

    // A failing statement (no matching row) rolls back the statements before it.
    let r = env
        .apply(
            "t8g_items",
            TableEdits {
                updates: vec![
                    RowUpdate {
                        key: vec![cv("id", json!(1))],
                        set: vec![cv("note", json!("changed"))],
                    },
                    RowUpdate {
                        key: vec![cv("id", json!(999))],
                        set: vec![cv("note", json!("ghost"))],
                    },
                ],
                ..Default::default()
            },
        )
        .await;
    assert!(!r.ok);
    let f = r.failure.expect("failure details");
    assert_eq!(f.index, 1);
    assert!(
        f.statement.contains("999") && f.statement.contains("ghost"),
        "{f:?}"
    );
    assert!(f.message.contains("exactly 1 row"), "{f:?}");
    assert_eq!(env.item(1).await.unwrap().0, nasty);

    // A database error (duplicate key) also rolls everything back.
    let r = env
        .apply(
            "t8g_items",
            TableEdits {
                updates: vec![RowUpdate {
                    key: vec![cv("id", json!(1))],
                    set: vec![cv("note", json!("changed"))],
                }],
                inserts: vec![RowInsert {
                    values: vec![cv("id", json!(1)), cv("note", json!("dup"))],
                }],
                ..Default::default()
            },
        )
        .await;
    assert!(!r.ok);
    assert_eq!(r.failure.as_ref().unwrap().index, 1);
    assert!(!r.failure.unwrap().message.is_empty());
    assert_eq!(env.item(1).await.unwrap().0, nasty);

    // Table whose name and column contain quote characters.
    let weird = q(engine, "we\"ird");
    let r = env
        .apply(
            &env.quoted.clone(),
            TableEdits {
                updates: vec![RowUpdate {
                    key: vec![cv("id", json!(1))],
                    set: vec![cv("we\"ird", json!("new"))],
                }],
                ..Default::default()
            },
        )
        .await;
    assert!(r.ok, "{r:?}");
    let got = env
        .rows(&format!(
            "SELECT {weird} FROM {} WHERE id = 1",
            q(engine, &env.quoted)
        ))
        .await;
    assert_eq!(got[0][0], "new");

    // Preview renders the statements and changes nothing.
    let pv = env
        .core
        .preview_table_edits(
            &env.sid,
            obj(engine, "t8g_items"),
            TableEdits {
                deletes: vec![RowDelete {
                    key: vec![cv("id", json!(1))],
                }],
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(pv.len(), 1);
    assert!(
        pv[0].starts_with("DELETE FROM") && pv[0].ends_with("= 1"),
        "{pv:?}"
    );
    assert!(env.item(1).await.is_some());

    // No primary key: refused, nothing changes.
    let e = env
        .core
        .apply_table_edits(
            &env.sid,
            obj(engine, "t8g_nopk"),
            TableEdits {
                updates: vec![RowUpdate {
                    key: vec![cv("a", json!(1))],
                    set: vec![cv("b", json!("y"))],
                }],
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(
        matches!(e, CoreError::Invalid(_)) && e.to_string().contains("no primary key"),
        "{e}"
    );
    assert_eq!(env.rows("SELECT b FROM t8g_nopk").await[0][0], "x");

    // Read-only connection: refused before any statement runs.
    let ro = open(engine, true, &env._tmp, &env.core).await;
    let e = env
        .core
        .apply_table_edits(
            &ro,
            obj(engine, "t8g_items"),
            TableEdits {
                deletes: vec![RowDelete {
                    key: vec![cv("id", json!(1))],
                }],
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(e.to_string().contains("read-only"), "{e}");
    assert!(env.item(1).await.is_some());
    let _ = env.core.disconnect(&ro).await;
    let _ = env.core.disconnect(&cursor_sid).await;

    env.cleanup().await;
}

#[tokio::test]
async fn t8g_edit_sqlite() {
    scenario(Engine::Sqlite).await;
}

#[tokio::test]
async fn t8g_edit_mysql() {
    if skip_without_it("t8g_edit_mysql") {
        return;
    }
    scenario(Engine::Mysql).await;
}

#[tokio::test]
async fn t8g_edit_postgres() {
    if skip_without_it("t8g_edit_postgres") {
        return;
    }
    scenario(Engine::Postgres).await;
}

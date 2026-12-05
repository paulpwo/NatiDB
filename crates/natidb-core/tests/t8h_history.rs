//! Query history (T8H): recording in the backend, listing, masking, caps. Uses SQLite, so no dev stack.

mod common;

use std::time::Duration;

use natidb_core::model::{Engine, HistoryEntry, SecretsInput, StatementResult};
use natidb_core::Core;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::Connection;

use common::{mysql_config, test_core};

struct Fixture {
    _tmp: tempfile::TempDir,
    core: Core,
    connection_id: String,
    session_id: String,
}

async fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let db = tmp.path().join("t8h.db");
    let opts = SqliteConnectOptions::new()
        .filename(&db)
        .create_if_missing(true);
    sqlx::SqliteConnection::connect_with(&opts)
        .await
        .unwrap()
        .close()
        .await
        .unwrap();
    let mut cfg = mysql_config("t8h");
    cfg.engine = Engine::Sqlite;
    cfg.host = String::new();
    cfg.port = 0;
    cfg.database = None;
    cfg.username = None;
    cfg.sqlite_path = Some(db.to_string_lossy().into_owned());
    let saved = core
        .save_connection(
            cfg,
            SecretsInput {
                password: None,
                ssh_password: None,
                ssh_key_passphrase: None,
            },
        )
        .await
        .unwrap();
    let session = core.connect(&saved.id).await.unwrap();
    Fixture {
        _tmp: tmp,
        core,
        connection_id: saved.id,
        session_id: session.session_id,
    }
}

/// Recording runs in a spawned task, so wait until `n` entries are visible.
async fn wait_for(core: &Core, id: &str, n: usize) -> Vec<HistoryEntry> {
    for _ in 0..100 {
        let got = core.history_list(id, 10_000, None).await.unwrap();
        if got.len() >= n {
            return got;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    core.history_list(id, 10_000, None).await.unwrap()
}

fn entry(connection_id: &str, sql: &str) -> HistoryEntry {
    HistoryEntry {
        id: String::new(),
        connection_id: connection_id.into(),
        sql: sql.into(),
        executed_at: String::new(),
        elapsed_ms: 1,
        ok: true,
        rows: None,
    }
}

fn history_file(f: &Fixture) -> std::path::PathBuf {
    let dir = f.core.paths.history_dir();
    let files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

#[tokio::test]
async fn execute_records_one_entry_per_statement_newest_first() {
    let f = fixture().await;
    f.core
        .execute(
            &f.session_id,
            "CREATE TABLE t8h_a (n INTEGER);\n  INSERT INTO t8h_a VALUES (1),(2); SELECT n FROM t8h_a;  ",
            100,
            false,
        )
        .await
        .unwrap();
    let got = wait_for(&f.core, &f.connection_id, 3).await;
    assert_eq!(got.len(), 3, "{got:?}");
    assert_eq!(got[0].sql, "SELECT n FROM t8h_a");
    assert_eq!(got[0].rows, Some(2));
    assert_eq!(got[1].sql, "INSERT INTO t8h_a VALUES (1),(2)");
    assert_eq!(got[1].rows, Some(2));
    assert_eq!(got[2].sql, "CREATE TABLE t8h_a (n INTEGER)");
    for e in &got {
        assert!(e.ok, "{e:?}");
        assert_eq!(e.connection_id, f.connection_id);
        assert!(
            chrono::DateTime::parse_from_rfc3339(&e.executed_at).is_ok(),
            "{e:?}"
        );
        assert!(!e.id.is_empty());
    }
    let ids: std::collections::HashSet<_> = got.iter().map(|e| e.id.clone()).collect();
    assert_eq!(ids.len(), 3);
}

#[tokio::test]
async fn failed_statement_is_recorded_as_not_ok() {
    let f = fixture().await;
    let out = f
        .core
        .execute(&f.session_id, "SELECT * FROM t8h_missing", 100, false)
        .await
        .unwrap();
    assert!(matches!(out[0], StatementResult::Error { .. }));
    let got = wait_for(&f.core, &f.connection_id, 1).await;
    assert_eq!(got.len(), 1);
    assert!(!got[0].ok);
    assert_eq!(got[0].rows, None);
    assert_eq!(got[0].sql, "SELECT * FROM t8h_missing");
}

#[tokio::test]
async fn list_honours_limit_and_text_filter() {
    let f = fixture().await;
    for i in 0..5 {
        f.core
            .history_add(entry(&f.connection_id, &format!("SELECT {i} FROM Alpha")))
            .await
            .unwrap();
    }
    f.core
        .history_add(entry(&f.connection_id, "SELECT 1 FROM beta"))
        .await
        .unwrap();
    let two = f
        .core
        .history_list(&f.connection_id, 2, None)
        .await
        .unwrap();
    assert_eq!(two.len(), 2);
    assert_eq!(two[0].sql, "SELECT 1 FROM beta");
    let alpha = f
        .core
        .history_list(&f.connection_id, 3, Some("alpha".into()))
        .await
        .unwrap();
    assert_eq!(
        alpha.iter().map(|e| e.sql.as_str()).collect::<Vec<_>>(),
        [
            "SELECT 4 FROM Alpha",
            "SELECT 3 FROM Alpha",
            "SELECT 2 FROM Alpha"
        ]
    );
    let none = f
        .core
        .history_list(&f.connection_id, 10, Some("zzz".into()))
        .await
        .unwrap();
    assert!(none.is_empty());
    // An empty filter means no filter.
    let all = f
        .core
        .history_list(&f.connection_id, 10, Some(String::new()))
        .await
        .unwrap();
    assert_eq!(all.len(), 6);
    // Unknown connection: empty, not an error.
    assert!(f
        .core
        .history_list("nope", 10, None)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn passwords_are_masked_before_they_reach_disk() {
    let f = fixture().await;
    let cases = [
        (
            "CREATE USER bob IDENTIFIED BY 'sekret1'",
            "CREATE USER bob IDENTIFIED BY '***'",
        ),
        (
            "create user bob identified with mysql_native_password by \"sekret2\"",
            "create user bob identified with mysql_native_password by \"***\"",
        ),
        (
            "ALTER ROLE bob WITH PASSWORD 'sekret3' LOGIN",
            "ALTER ROLE bob WITH PASSWORD '***' LOGIN",
        ),
        (
            "SET PASSWORD FOR bob = 'sekret4'",
            "SET PASSWORD FOR bob = '***'",
        ),
        (
            "CREATE USER x IDENTIFIED BY 'it''s sekret5'; SELECT 'ok'",
            "CREATE USER x IDENTIFIED BY '***'; SELECT 'ok'",
        ),
        (
            "SELECT 'password policy' AS note",
            "SELECT 'password policy' AS note",
        ),
    ];
    for (raw, _) in &cases {
        f.core
            .history_add(entry(&f.connection_id, raw))
            .await
            .unwrap();
    }
    let got = f
        .core
        .history_list(&f.connection_id, 100, None)
        .await
        .unwrap();
    let sqls: Vec<_> = got.iter().rev().map(|e| e.sql.clone()).collect();
    for ((_, want), have) in cases.iter().zip(&sqls) {
        assert_eq!(have, want);
    }
    let on_disk = std::fs::read_to_string(history_file(&f)).unwrap();
    for s in ["sekret1", "sekret2", "sekret3", "sekret4", "sekret5"] {
        assert!(!on_disk.contains(s), "{s} leaked: {on_disk}");
    }
}

#[tokio::test]
async fn executed_statement_with_password_is_masked_too() {
    let f = fixture().await;
    // SQLite rejects it, which is fine: the attempt is still recorded, masked.
    f.core
        .execute(
            &f.session_id,
            "CREATE USER bob IDENTIFIED BY 'sekret9'",
            10,
            false,
        )
        .await
        .unwrap();
    let got = wait_for(&f.core, &f.connection_id, 1).await;
    assert_eq!(got[0].sql, "CREATE USER bob IDENTIFIED BY '***'");
    assert!(!std::fs::read_to_string(history_file(&f))
        .unwrap()
        .contains("sekret9"));
}

#[tokio::test]
async fn long_statements_are_capped_at_64_kib() {
    let f = fixture().await;
    let sql = format!("SELECT '{}'", "é".repeat(50_000)); // ~100 KB, multi-byte
    f.core
        .history_add(entry(&f.connection_id, &sql))
        .await
        .unwrap();
    let got = f
        .core
        .history_list(&f.connection_id, 1, None)
        .await
        .unwrap();
    assert!(got[0].sql.len() <= 64 * 1024, "{}", got[0].sql.len());
    assert!(got[0].sql.len() > 60 * 1024);
    assert!(got[0].sql.starts_with("SELECT 'é"));
}

#[tokio::test]
async fn file_is_compacted_to_the_last_5000_entries() {
    let f = fixture().await;
    for i in 0..6001 {
        f.core
            .history_add(entry(&f.connection_id, &format!("SELECT {i}")))
            .await
            .unwrap();
    }
    let got = f
        .core
        .history_list(&f.connection_id, 100_000, None)
        .await
        .unwrap();
    assert_eq!(got.len(), 5000);
    assert_eq!(got[0].sql, "SELECT 6000");
    assert_eq!(got[4999].sql, "SELECT 1001");
    let lines = std::fs::read_to_string(history_file(&f))
        .unwrap()
        .lines()
        .count();
    assert_eq!(lines, 5000);
    // Appending keeps working after compaction.
    f.core
        .history_add(entry(&f.connection_id, "SELECT after"))
        .await
        .unwrap();
    let got = f
        .core
        .history_list(&f.connection_id, 1, None)
        .await
        .unwrap();
    assert_eq!(got[0].sql, "SELECT after");
}

#[tokio::test]
async fn connection_ids_cannot_escape_the_history_dir_and_do_not_mix() {
    let f = fixture().await;
    f.core
        .history_add(entry("../evil", "SELECT 'evil'"))
        .await
        .unwrap();
    f.core
        .history_add(entry("other", "SELECT 'other'"))
        .await
        .unwrap();
    let dir = f.core.paths.history_dir();
    for e in std::fs::read_dir(&dir).unwrap() {
        assert_eq!(e.unwrap().path().parent().unwrap(), dir);
    }
    assert!(!dir.parent().unwrap().join("evil.jsonl").exists());
    let evil = f.core.history_list("../evil", 10, None).await.unwrap();
    assert_eq!(evil.len(), 1);
    assert_eq!(evil[0].sql, "SELECT 'evil'");
    let other = f.core.history_list("other", 10, None).await.unwrap();
    assert_eq!(other.len(), 1);
    assert_eq!(other[0].sql, "SELECT 'other'");
}

#[tokio::test]
async fn damaged_lines_are_skipped() {
    let f = fixture().await;
    f.core
        .history_add(entry(&f.connection_id, "SELECT 1"))
        .await
        .unwrap();
    let path = history_file(&f);
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str("{not json\n\n");
    std::fs::write(&path, text).unwrap();
    f.core
        .history_add(entry(&f.connection_id, "SELECT 2"))
        .await
        .unwrap();
    let got = f
        .core
        .history_list(&f.connection_id, 10, None)
        .await
        .unwrap();
    assert_eq!(
        got.iter().map(|e| e.sql.as_str()).collect::<Vec<_>>(),
        ["SELECT 2", "SELECT 1"]
    );
}

#[tokio::test]
async fn a_broken_history_store_never_fails_the_query() {
    let f = fixture().await;
    let dir = f.core.paths.history_dir();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::write(&dir, b"a file where the directory should be").unwrap();
    let out = f
        .core
        .execute(&f.session_id, "SELECT 42 AS answer", 10, false)
        .await
        .unwrap();
    assert!(matches!(out[0], StatementResult::Rows { .. }));
    tokio::time::sleep(Duration::from_millis(200)).await;
}

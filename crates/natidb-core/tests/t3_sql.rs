//! Integration tests for the SQL engines against the dev services (NATIDB_IT=1).

mod common_t3;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common_t3::*;
use natidb_core::model::{DbObjectRef, Engine, ObjectKind, StatementResult, TlsMode};
use natidb_core::CoreError;
use serde_json::json;

/// The metadata tests share table names: run them one at a time.
static META_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn is_error(r: &StatementResult) -> bool {
    matches!(r, StatementResult::Error { .. })
}

#[tokio::test]
async fn t3_server_version_is_reported() {
    it_only!();
    for t in all_targets().await {
        let c = t.connect().await;
        assert!(!c.server_version().is_empty(), "{}", t.name);
        c.close().await;
    }
}

#[tokio::test]
async fn t3_connect_errors_are_clear() {
    it_only!();
    let mut cfg = config(Engine::Postgres, 15432);
    cfg.username = Some("nobody".into());
    let ep = natidb_core::model::Endpoint {
        host: cfg.host.clone(),
        port: cfg.port,
    };
    let err = natidb_core::sql::SqlClient::connect(&cfg, &secrets(), &ep)
        .await
        .err()
        .expect("must fail");
    assert!(matches!(err, CoreError::Database(_)), "{err:?}");
    assert!(err.to_string().contains("could not connect"), "{err}");

    // Nothing listens here: fails fast, inside the 10 s budget.
    let mut cfg = config(Engine::Mysql, 1);
    cfg.host = "127.0.0.1".into();
    let ep = natidb_core::model::Endpoint {
        host: cfg.host.clone(),
        port: cfg.port,
    };
    let t0 = Instant::now();
    let err = natidb_core::sql::SqlClient::connect(&cfg, &secrets(), &ep)
        .await
        .err()
        .expect("must fail");
    assert!(t0.elapsed() < Duration::from_secs(11));
    assert!(err.to_string().contains("could not connect"), "{err}");

    // A SQLite file that does not exist is not created.
    let mut cfg = config(Engine::Sqlite, 0);
    cfg.sqlite_path = Some("/nonexistent-t3-dir/none.db".into());
    let ep = natidb_core::model::Endpoint {
        host: String::new(),
        port: 0,
    };
    let err = natidb_core::sql::SqlClient::connect(&cfg, &secrets(), &ep)
        .await
        .err()
        .expect("must fail");
    assert!(err.to_string().contains("could not open"), "{err}");
    assert!(!std::path::Path::new("/nonexistent-t3-dir").exists());
}

#[tokio::test]
async fn t3_script_with_mixed_results() {
    it_only!();
    for t in all_targets().await {
        let c = t.connect().await;
        run(&c, "DROP TABLE IF EXISTS t3_mixed").await;
        let out = run(
            &c,
            "CREATE TABLE t3_mixed (id INTEGER PRIMARY KEY, name VARCHAR(50));
             INSERT INTO t3_mixed VALUES (1, 'a'), (2, 'b'), (3, 'c');
             SELECT id, name FROM t3_mixed ORDER BY id;
             UPDATE t3_mixed SET name = 'z' WHERE id > 1;
             SELECT id, name FROM t3_mixed WHERE id > 100;",
        )
        .await;
        assert_eq!(out.len(), 5, "{}: {out:?}", t.name);
        assert!(
            matches!(out[0], StatementResult::Affected { .. }),
            "{}",
            t.name
        );
        match &out[1] {
            StatementResult::Affected { rows_affected, .. } => {
                assert_eq!(*rows_affected, 3, "{}", t.name)
            }
            o => panic!("{}: {o:?}", t.name),
        }
        match &out[2] {
            StatementResult::Rows {
                columns,
                first_page,
                sql,
                ..
            } => {
                assert_eq!(
                    columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
                    ["id", "name"]
                );
                assert_eq!(
                    first_page.rows,
                    vec![
                        vec![json!(1), json!("a")],
                        vec![json!(2), json!("b")],
                        vec![json!(3), json!("c")],
                    ]
                );
                assert!(first_page.done);
                assert!(sql.starts_with("SELECT id, name"));
            }
            o => panic!("{}: {o:?}", t.name),
        }
        match &out[3] {
            StatementResult::Affected { rows_affected, .. } => {
                assert_eq!(*rows_affected, 2, "{}", t.name)
            }
            o => panic!("{}: {o:?}", t.name),
        }
        // Zero rows still reports the columns.
        match &out[4] {
            StatementResult::Rows {
                columns,
                first_page,
                ..
            } => {
                assert_eq!(
                    columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
                    ["id", "name"],
                    "{}",
                    t.name
                );
                assert!(
                    columns.iter().all(|c| !c.type_name.is_empty()),
                    "{}",
                    t.name
                );
                assert!(first_page.rows.is_empty());
                assert!(first_page.done);
            }
            o => panic!("{}: {o:?}", t.name),
        }
        run(&c, "DROP TABLE IF EXISTS t3_mixed").await;
        c.close().await;
    }
}

#[tokio::test]
async fn t3_errors_stop_the_script_unless_asked_otherwise() {
    it_only!();
    for t in all_targets().await {
        let c = t.connect().await;
        let stop = c
            .execute(
                "SELECT 1; SELECT * FROM t3_no_such_table; SELECT 2",
                10,
                false,
            )
            .await
            .unwrap();
        assert_eq!(stop.len(), 2, "{}: {stop:?}", t.name);
        assert!(is_error(&stop[1]), "{}", t.name);
        if let StatementResult::Error { sql, message } = &stop[1] {
            assert_eq!(sql, "SELECT * FROM t3_no_such_table");
            assert!(
                message.contains("t3_no_such_table"),
                "{}: {message}",
                t.name
            );
        }
        let go = c
            .execute(
                "SELECT 1; SELECT * FROM t3_no_such_table; SELECT 2",
                10,
                true,
            )
            .await
            .unwrap();
        assert_eq!(go.len(), 3, "{}: {go:?}", t.name);
        assert_eq!(rows(&go[2]), &vec![vec![json!(2)]]);
        // The session survives a failed statement.
        assert_eq!(rows(&run(&c, "SELECT 7").await[0]), &vec![vec![json!(7)]]);
        c.close().await;
    }
}

/// Session setting that lets a recursive CTE reach 200k rows.
fn cte_prep(engine: Engine) -> Option<&'static str> {
    match engine {
        Engine::Mysql => Some("SET SESSION cte_max_recursion_depth = 200000"),
        Engine::Mariadb => Some("SET SESSION max_recursive_iterations = 200000"),
        _ => None,
    }
}

/// Server-side generator of N rows per engine.
fn series(engine: Engine, n: u32) -> String {
    match engine {
        Engine::Postgres => format!("SELECT g AS n, 'row-' || g AS label FROM generate_series(1, {n}) g"),
        Engine::Sqlite => format!(
            "WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM seq WHERE n < {n}) SELECT n, 'row-' || n AS label FROM seq"
        ),
        Engine::Mysql | Engine::Mariadb | Engine::Redis => format!(
            "WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM seq WHERE n < {n}) SELECT n, CONCAT('row-', n) AS label FROM seq"
        ),
    }
}

#[tokio::test]
async fn t3_pages_over_100k_rows() {
    it_only!();
    for t in all_targets().await {
        let c = t.connect().await;
        if let Some(prep) = cte_prep(t.engine()) {
            run_ok(&c, prep).await;
        }
        let out = c
            .execute(&series(t.engine(), 100_000), 5_000, false)
            .await
            .unwrap();
        let (qid, first) = match &out[0] {
            StatementResult::Rows {
                query_id,
                first_page,
                ..
            } => (query_id.clone(), first_page.clone()),
            o => panic!("{}: {o:?}", t.name),
        };
        assert_eq!(first.rows.len(), 5_000);
        assert!(!first.done, "{}", t.name);
        assert!(c.owns_query(&qid));
        let mut pages = 1;
        let mut total = first.rows.len();
        let mut last = first.rows[4_999][0].clone();
        loop {
            let p = c.fetch_page(&qid, 5_000).await.unwrap();
            assert!(p.rows.len() <= 5_000);
            pages += 1;
            total += p.rows.len();
            last = p.rows.last().map(|r| r[0].clone()).unwrap_or(last);
            if p.done {
                break;
            }
            assert_eq!(p.rows.len(), 5_000, "{}", t.name);
        }
        assert_eq!(total, 100_000, "{}", t.name);
        assert_eq!(pages, 20, "{}", t.name);
        assert_eq!(last, json!(100_000), "{}", t.name);
        // Past the end the cursor answers with an empty finished page.
        let p = c.fetch_page(&qid, 10).await.unwrap();
        assert!(p.rows.is_empty() && p.done);
        c.close_query(&qid).await.unwrap();
        assert!(!c.owns_query(&qid));
        assert!(matches!(
            c.fetch_page(&qid, 10).await,
            Err(CoreError::NotFound(_))
        ));
        c.close().await;
    }
}

/// Resident set size of this process in KiB.
fn rss_kib() -> u64 {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .unwrap_or(0)
}

#[tokio::test]
async fn t3_paging_a_million_rows_keeps_memory_flat() {
    it_only!();
    let t = all_targets()
        .await
        .into_iter()
        .find(|t| t.name == "postgres")
        .unwrap();
    let c = t.connect().await;
    let before = rss_kib();
    let out = c
        .execute(&series(Engine::Postgres, 1_000_000), 10_000, false)
        .await
        .unwrap();
    let qid = match &out[0] {
        StatementResult::Rows { query_id, .. } => query_id.clone(),
        o => panic!("{o:?}"),
    };
    let mut total = 10_000usize;
    let mut peak = 0;
    loop {
        let p = c.fetch_page(&qid, 10_000).await.unwrap();
        total += p.rows.len();
        peak = peak.max(rss_kib());
        if p.done {
            break;
        }
    }
    assert_eq!(total, 1_000_000);
    // Buffering the whole result would cost well over 100 MiB.
    let grown = peak.saturating_sub(before);
    assert!(grown < 60 * 1024, "RSS grew by {grown} KiB");
    c.close().await;
}

#[tokio::test]
async fn t3_new_execution_closes_the_previous_cursor() {
    it_only!();
    for t in all_targets().await {
        let c = t.connect().await;
        if let Some(prep) = cte_prep(t.engine()) {
            run_ok(&c, prep).await;
        }
        let first = c
            .execute(&series(t.engine(), 1_000), 10, false)
            .await
            .unwrap();
        let q1 = match &first[0] {
            StatementResult::Rows {
                query_id,
                first_page,
                ..
            } => {
                assert!(!first_page.done);
                query_id.clone()
            }
            o => panic!("{o:?}"),
        };
        assert!(c.owns_query(&q1));
        let second = c
            .execute(&series(t.engine(), 1_000), 10, false)
            .await
            .unwrap();
        let q2 = match &second[0] {
            StatementResult::Rows { query_id, .. } => query_id.clone(),
            o => panic!("{o:?}"),
        };
        assert_ne!(q1, q2);
        assert!(!c.owns_query(&q1), "{}", t.name);
        assert!(c.owns_query(&q2), "{}", t.name);
        assert!(
            matches!(c.fetch_page(&q1, 10).await, Err(CoreError::NotFound(_))),
            "{}",
            t.name
        );
        assert_eq!(c.fetch_page(&q2, 10).await.unwrap().rows.len(), 10);
        // Non-row statements also retire the open cursor.
        run_ok(&c, "SELECT 1").await;
        assert!(!c.owns_query(&q2), "{}", t.name);
        c.close().await;
    }
}

#[tokio::test]
async fn t3_session_state_persists_between_executions() {
    it_only!();
    for t in all_targets().await {
        let c = t.connect().await;
        // Temp tables live on the editor connection.
        run_ok(&c, "CREATE TEMPORARY TABLE t3_tmp (a INTEGER)").await;
        run_ok(&c, "INSERT INTO t3_tmp VALUES (41), (42)").await;
        let out = run_ok(&c, "SELECT a FROM t3_tmp ORDER BY a").await;
        assert_eq!(
            rows(&out[0]),
            &vec![vec![json!(41)], vec![json!(42)]],
            "{}",
            t.name
        );
        match t.engine() {
            Engine::Mysql | Engine::Mariadb => {
                run_ok(&c, "SET @t3_var = 5").await;
                assert_eq!(rows(&run_ok(&c, "SELECT @t3_var").await[0])[0][0], json!(5));
                // USE sticks as well.
                run_ok(&c, "USE information_schema").await;
                assert_eq!(
                    rows(&run_ok(&c, "SELECT DATABASE()").await[0])[0][0],
                    json!("information_schema")
                );
            }
            Engine::Postgres => {
                run_ok(&c, "SET application_name = 't3_session'").await;
                assert_eq!(
                    rows(&run_ok(&c, "SHOW application_name").await[0])[0][0],
                    json!("t3_session")
                );
                // Transactions span executions.
                run_ok(&c, "BEGIN").await;
                run_ok(&c, "CREATE TEMPORARY TABLE t3_tx (a int)").await;
                run_ok(&c, "ROLLBACK").await;
                assert!(run(&c, "SELECT * FROM t3_tx").await.iter().any(is_error));
            }
            _ => {
                run_ok(&c, "BEGIN").await;
                run_ok(&c, "INSERT INTO seed VALUES (1)").await;
                run_ok(&c, "ROLLBACK").await;
                assert!(rows(&run_ok(&c, "SELECT * FROM seed").await[0]).is_empty());
            }
        }
        // The metadata pool is a separate connection: it does not see the temp table.
        let tables = c.list_objects(None, None).await.unwrap();
        assert!(!tables.is_empty());
        c.close().await;
    }
}

#[tokio::test]
async fn t3_cancel_returns_quickly() {
    it_only!();
    for t in all_targets().await {
        let c = Arc::new(t.connect().await);
        let sql = match t.engine() {
            Engine::Mysql | Engine::Mariadb => "SELECT SLEEP(30)".to_string(),
            Engine::Postgres => "SELECT pg_sleep(30)".to_string(),
            _ => "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 4000000000) SELECT count(*) FROM c".to_string(),
        };
        let runner = {
            let c = c.clone();
            tokio::spawn(async move { c.execute(&sql, 10, false).await })
        };
        tokio::time::sleep(Duration::from_millis(600)).await;
        let t0 = Instant::now();
        c.cancel().await.unwrap();
        let out = tokio::time::timeout(Duration::from_secs(2), runner)
            .await
            .unwrap_or_else(|_| panic!("{}: execute still running 2 s after cancel", t.name))
            .unwrap()
            .unwrap();
        assert!(t0.elapsed() < Duration::from_secs(2), "{}", t.name);
        assert_eq!(out.len(), 1);
        // MySQL answers an interrupted SLEEP with 1; the others report an error.
        if !matches!(t.engine(), Engine::Mysql | Engine::Mariadb) {
            assert!(is_error(&out[0]), "{}: {out:?}", t.name);
        }
        // The session is usable afterwards.
        assert_eq!(
            rows(&run_ok(&c, "SELECT 5").await[0]),
            &vec![vec![json!(5)]]
        );
        c.close().await;
    }
}

#[tokio::test]
async fn t3_value_types() {
    it_only!();
    let long = |t: &Target| match t.engine() {
        Engine::Postgres => "SELECT repeat('x', 70000)",
        Engine::Sqlite => "SELECT substr(replace(hex(zeroblob(40000)), '0', 'x'), 1, 70000)",
        _ => "SELECT REPEAT('x', 70000)",
    };
    for t in all_targets().await {
        let c = t.connect().await;
        let sql = match t.engine() {
            Engine::Mysql | Engine::Mariadb => {
                "SELECT 42, -7, CAST(9007199254740993 AS SIGNED), CAST(18446744073709551615 AS UNSIGNED), \
                 CAST('12345678901234567890.123456789' AS DECIMAL(40,9)), CAST(1.5 AS DOUBLE), \
                 DATE '2024-01-02', TIME '03:04:05', TIMESTAMP '2024-01-02 03:04:05', \
                 JSON_OBJECT('a', 1), X'DEADBEEF', NULL, 'héllo'"
            }
            Engine::Postgres => {
                "SELECT 42::int4, 7::int2, 9007199254740993::int8, 12345678901234567890.123456789::numeric, \
                 1.5::float8, 'NaN'::float8, 'Infinity'::float8, DATE '2024-01-02', TIME '03:04:05', \
                 TIMESTAMP '2024-01-02 03:04:05', TIMESTAMPTZ '2024-01-02 03:04:05+00', \
                 '{\"a\":1}'::jsonb, '123e4567-e89b-12d3-a456-426614174000'::uuid, '\\xdeadbeef'::bytea, \
                 NULL, 'héllo', true, ARRAY[1,2]::int4[]"
            }
            _ => "SELECT 42, 9007199254740993, 1.5, 'héllo', X'DEADBEEF', NULL, 'x'",
        };
        let out = run_ok(&c, sql).await;
        let r = &rows(&out[0])[0];
        let cols = match &out[0] {
            StatementResult::Rows { columns, .. } => columns.clone(),
            _ => unreachable!(),
        };
        assert_eq!(cols.len(), r.len());
        match t.engine() {
            Engine::Mysql | Engine::Mariadb => {
                assert_eq!(r[0], json!(42));
                assert_eq!(r[1], json!(-7));
                assert_eq!(r[2], json!("9007199254740993"), "beyond 2^53 -> string");
                assert_eq!(r[3], json!("18446744073709551615"));
                assert_eq!(r[4], json!("12345678901234567890.123456789"));
                assert_eq!(r[5], json!(1.5));
                assert_eq!(r[6], json!("2024-01-02"));
                assert_eq!(r[7], json!("03:04:05"));
                assert_eq!(r[8], json!("2024-01-02T03:04:05"));
                assert!(r[9].as_str().unwrap().contains("\"a\""), "{:?}", r[9]);
                assert_eq!(r[10], json!("0xdeadbeef"));
                assert_eq!(r[11], json!(null));
                assert_eq!(r[12], json!("héllo"));
            }
            Engine::Postgres => {
                assert_eq!(r[0], json!(42));
                assert_eq!(r[1], json!(7));
                assert_eq!(r[2], json!("9007199254740993"));
                assert_eq!(r[3], json!("12345678901234567890.123456789"));
                assert_eq!(r[4], json!(1.5));
                assert_eq!(r[5], json!("NaN"));
                assert_eq!(r[6], json!("Infinity"));
                assert_eq!(r[7], json!("2024-01-02"));
                assert_eq!(r[8], json!("03:04:05"));
                assert_eq!(r[9], json!("2024-01-02T03:04:05"));
                assert_eq!(r[10], json!("2024-01-02T03:04:05+00:00"));
                assert_eq!(r[11], json!("{\"a\": 1}"));
                assert_eq!(r[12], json!("123e4567-e89b-12d3-a456-426614174000"));
                assert_eq!(r[13], json!("0xdeadbeef"));
                assert_eq!(r[14], json!(null));
                assert_eq!(r[15], json!("héllo"));
                assert_eq!(r[16], json!(true));
                assert_eq!(r[17], json!("{1,2}"), "arrays fall back to text");
            }
            _ => {
                assert_eq!(r[0], json!(42));
                assert_eq!(r[1], json!("9007199254740993"));
                assert_eq!(r[2], json!(1.5));
                assert_eq!(r[3], json!("héllo"));
                assert_eq!(r[4], json!("0xdeadbeef"));
                assert_eq!(r[5], json!(null));
            }
        }
        // Large text is cut at 64 KiB and the page says so.
        let out = run_ok(&c, long(&t)).await;
        match &out[0] {
            StatementResult::Rows { first_page, .. } => {
                assert!(first_page.truncated, "{}", t.name);
                assert_eq!(first_page.rows[0][0].as_str().unwrap().len(), 64 * 1024);
            }
            o => panic!("{o:?}"),
        }
        // Small values do not set the flag.
        match &run_ok(&c, "SELECT 'small'").await[0] {
            StatementResult::Rows { first_page, .. } => assert!(!first_page.truncated),
            o => panic!("{o:?}"),
        }
        c.close().await;
    }
}

#[tokio::test]
async fn t3_sqlite_integers_and_blobs() {
    it_only!();
    let t = sqlite_target().await;
    let c = t.connect().await;
    let out = run_ok(
        &c,
        "SELECT 9007199254740992, -9007199254740993, 1e300, typeof(1.0)",
    )
    .await;
    let r = &rows(&out[0])[0];
    assert_eq!(r[0], json!(9007199254740992_i64));
    assert_eq!(r[1], json!("-9007199254740993"));
    assert_eq!(r[2], json!(1e300));
    assert_eq!(r[3], json!("real"));
    c.close().await;
}

#[tokio::test]
async fn t3_read_only_rejects_writes() {
    it_only!();
    for t in all_targets().await {
        // Prepare a table with a writable client first (SQLite already has seed).
        let w = t.connect().await;
        run(&w, "DROP TABLE IF EXISTS t3_ro").await;
        run_ok(&w, "CREATE TABLE t3_ro (a INTEGER)").await;
        w.close().await;

        let c = t.read_only().connect().await;
        let out = run(&c, "INSERT INTO t3_ro VALUES (1)").await;
        assert!(is_error(&out[0]), "{}: write must fail: {out:?}", t.name);
        let out = run(&c, "CREATE TABLE t3_ro2 (a INTEGER)").await;
        assert!(is_error(&out[0]), "{}: DDL must fail: {out:?}", t.name);
        // Reads keep working.
        assert!(rows(&run_ok(&c, "SELECT * FROM t3_ro").await[0]).is_empty());
        c.close().await;

        let w = t.connect().await;
        run(&w, "DROP TABLE IF EXISTS t3_ro").await;
        w.close().await;
    }
}

async fn meta_fixture(t: &Target) -> natidb_core::sql::SqlClient {
    let c = t.connect().await;
    run(&c, "DROP VIEW IF EXISTS t3_meta_v").await;
    run(&c, "DROP TABLE IF EXISTS t3_meta").await;
    let create = match t.engine() {
        Engine::Mysql | Engine::Mariadb => "CREATE TABLE t3_meta (id INTEGER NOT NULL PRIMARY KEY COMMENT 'the key', name VARCHAR(40) NOT NULL DEFAULT 'anon', note TEXT NULL) COMMENT 'meta table'",
        _ => "CREATE TABLE t3_meta (id INTEGER NOT NULL PRIMARY KEY, name VARCHAR(40) NOT NULL DEFAULT 'anon', note TEXT NULL)",
    };
    run_ok(&c, create).await;
    run_ok(&c, "CREATE UNIQUE INDEX t3_meta_name_ux ON t3_meta (name)").await;
    run_ok(&c, "CREATE VIEW t3_meta_v AS SELECT id FROM t3_meta").await;
    if t.engine() == Engine::Postgres {
        run_ok(
            &c,
            "COMMENT ON COLUMN t3_meta.id IS 'the key'; COMMENT ON TABLE t3_meta IS 'meta table'",
        )
        .await;
    }
    c
}

async fn meta_cleanup(c: &natidb_core::sql::SqlClient) {
    run(c, "DROP VIEW IF EXISTS t3_meta_v").await;
    run(c, "DROP TABLE IF EXISTS t3_meta").await;
}

#[tokio::test]
async fn t3_navigator_tree() {
    it_only!();
    let _lock = META_LOCK.lock().await;
    for t in all_targets().await {
        let c = meta_fixture(&t).await;
        let root = c.list_objects(None, None).await.unwrap();
        let (db_ref, kids) = match t.engine() {
            Engine::Postgres => {
                assert!(root.iter().all(|o| o.kind == ObjectKind::Database));
                assert!(root.iter().any(|o| o.name == "natidb"));
                let db = DbObjectRef {
                    database: Some("natidb".into()),
                    schema: None,
                    name: "natidb".into(),
                };
                let schemas = c.list_objects(Some(db), None).await.unwrap();
                assert!(schemas.iter().all(|o| o.kind == ObjectKind::Schema));
                assert!(schemas.iter().any(|o| o.name == "public"), "{schemas:?}");
                let schema = DbObjectRef {
                    database: Some("natidb".into()),
                    schema: Some("public".into()),
                    name: "public".into(),
                };
                let kids = c.list_objects(Some(schema.clone()), None).await.unwrap();
                // Other databases are not browsable from this connection.
                let other = DbObjectRef {
                    database: Some("postgres".into()),
                    schema: None,
                    name: "postgres".into(),
                };
                assert!(c.list_objects(Some(other), None).await.is_err());
                (schema, kids)
            }
            Engine::Sqlite => {
                assert_eq!(root.len(), 1);
                assert_eq!(root[0].name, "main");
                assert_eq!(root[0].kind, ObjectKind::Database);
                let db = DbObjectRef {
                    database: Some("main".into()),
                    schema: None,
                    name: "main".into(),
                };
                (db.clone(), c.list_objects(Some(db), None).await.unwrap())
            }
            _ => {
                assert!(root
                    .iter()
                    .any(|o| o.name == "natidb" && o.kind == ObjectKind::Database));
                let db = DbObjectRef {
                    database: Some("natidb".into()),
                    schema: None,
                    name: "natidb".into(),
                };
                (db.clone(), c.list_objects(Some(db), None).await.unwrap())
            }
        };
        let table = kids
            .iter()
            .find(|o| o.name == "t3_meta")
            .unwrap_or_else(|| panic!("{}: {kids:?}", t.name));
        assert_eq!(table.kind, ObjectKind::Table);
        let view = kids.iter().find(|o| o.name == "t3_meta_v").unwrap();
        assert_eq!(view.kind, ObjectKind::View);
        if matches!(
            t.engine(),
            Engine::Mysql | Engine::Mariadb | Engine::Postgres
        ) {
            assert_eq!(table.comment.as_deref(), Some("meta table"), "{}", t.name);
        }
        // Kind filter.
        let only_views = c
            .list_objects(Some(db_ref.clone()), Some(ObjectKind::View))
            .await
            .unwrap();
        assert!(only_views.iter().all(|o| o.kind == ObjectKind::View));
        assert!(only_views.iter().any(|o| o.name == "t3_meta_v"));
        assert!(!only_views.iter().any(|o| o.name == "t3_meta"));
        meta_cleanup(&c).await;
        c.close().await;
    }
}

#[tokio::test]
async fn t3_routines_sequences_and_matviews() {
    it_only!();
    for t in all_targets()
        .await
        .into_iter()
        .filter(|t| t.engine() != Engine::Sqlite)
    {
        let c = t.connect().await;
        match t.engine() {
            Engine::Postgres => {
                run(&c, "DROP MATERIALIZED VIEW IF EXISTS t3_mv; DROP SEQUENCE IF EXISTS t3_seq; DROP FUNCTION IF EXISTS t3_fn(); DROP PROCEDURE IF EXISTS t3_proc()").await;
                run_ok(&c, "CREATE MATERIALIZED VIEW t3_mv AS SELECT 1 AS a").await;
                run_ok(&c, "CREATE SEQUENCE t3_seq").await;
                run_ok(
                    &c,
                    "CREATE FUNCTION t3_fn() RETURNS int LANGUAGE sql AS 'SELECT 1'",
                )
                .await;
                run_ok(&c, "CREATE PROCEDURE t3_proc() LANGUAGE sql AS 'SELECT 1'").await;
                let schema = DbObjectRef {
                    database: Some("natidb".into()),
                    schema: Some("public".into()),
                    name: "public".into(),
                };
                let kids = c.list_objects(Some(schema), None).await.unwrap();
                let kind_of = |n: &str| kids.iter().find(|o| o.name == n).map(|o| o.kind);
                assert_eq!(kind_of("t3_mv"), Some(ObjectKind::MaterializedView));
                assert_eq!(kind_of("t3_seq"), Some(ObjectKind::Sequence));
                assert_eq!(kind_of("t3_fn"), Some(ObjectKind::Function));
                assert_eq!(kind_of("t3_proc"), Some(ObjectKind::Procedure));
                run(&c, "DROP MATERIALIZED VIEW t3_mv; DROP SEQUENCE t3_seq; DROP FUNCTION t3_fn(); DROP PROCEDURE t3_proc()").await;
            }
            _ => {
                // Creating stored routines needs more privileges than the dev user has (binary logging).
                let mut root_cfg = t.config.clone();
                root_cfg.username = Some("root".into());
                // caching_sha2_password's first login needs TLS (sqlx's RSA backend is not enabled).
                root_cfg.tls.mode = TlsMode::Prefer;
                let ep = natidb_core::model::Endpoint {
                    host: root_cfg.host.clone(),
                    port: root_cfg.port,
                };
                let root_secrets = natidb_core::model::ResolvedSecrets {
                    password: Some("natidb".into()),
                    ..Default::default()
                };
                let root = natidb_core::sql::SqlClient::connect(&root_cfg, &root_secrets, &ep)
                    .await
                    .unwrap();
                run(
                    &root,
                    "DROP FUNCTION IF EXISTS t3_fn; DROP PROCEDURE IF EXISTS t3_proc",
                )
                .await;
                run_ok(
                    &root,
                    "CREATE FUNCTION t3_fn() RETURNS INT DETERMINISTIC NO SQL RETURN 1",
                )
                .await;
                run_ok(&root, "CREATE PROCEDURE t3_proc() SELECT 1").await;
                let db = DbObjectRef {
                    database: Some("natidb".into()),
                    schema: None,
                    name: "natidb".into(),
                };
                let kids = c.list_objects(Some(db), None).await.unwrap();
                let kind_of = |n: &str| kids.iter().find(|o| o.name == n).map(|o| o.kind);
                assert_eq!(kind_of("t3_fn"), Some(ObjectKind::Function), "{}", t.name);
                assert_eq!(
                    kind_of("t3_proc"),
                    Some(ObjectKind::Procedure),
                    "{}",
                    t.name
                );
                run(&root, "DROP FUNCTION t3_fn; DROP PROCEDURE t3_proc").await;
                root.close().await;
            }
        }
        c.close().await;
    }
}

#[tokio::test]
async fn t3_describe_table() {
    it_only!();
    let _lock = META_LOCK.lock().await;
    for t in all_targets().await {
        let c = meta_fixture(&t).await;
        let obj = match t.engine() {
            Engine::Postgres => DbObjectRef {
                database: Some("natidb".into()),
                schema: Some("public".into()),
                name: "t3_meta".into(),
            },
            Engine::Sqlite => DbObjectRef {
                database: Some("main".into()),
                schema: None,
                name: "t3_meta".into(),
            },
            _ => DbObjectRef {
                database: Some("natidb".into()),
                schema: None,
                name: "t3_meta".into(),
            },
        };
        let info = c.describe_table(obj.clone()).await.unwrap();
        assert_eq!(info.object, obj);
        let names: Vec<_> = info.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["id", "name", "note"], "{}", t.name);
        let id = &info.columns[0];
        assert!(id.primary_key && !id.nullable, "{}: {id:?}", t.name);
        assert!(!id.type_name.is_empty());
        let name = &info.columns[1];
        assert!(!name.nullable && !name.primary_key, "{}", t.name);
        assert!(
            name.default.as_deref().is_some_and(|d| d.contains("anon")),
            "{}: {name:?}",
            t.name
        );
        assert!(
            name.type_name.to_lowercase().contains("char"),
            "{}: {}",
            t.name,
            name.type_name
        );
        let note = &info.columns[2];
        assert!(
            note.nullable && note.default.is_none(),
            "{}: {note:?}",
            t.name
        );
        if t.engine() != Engine::Sqlite {
            assert_eq!(id.comment.as_deref(), Some("the key"), "{}", t.name);
            assert_eq!(note.comment, None, "{}", t.name);
        }
        let unique = info
            .indexes
            .iter()
            .find(|i| i.name == "t3_meta_name_ux")
            .unwrap_or_else(|| panic!("{}: {:?}", t.name, info.indexes));
        assert!(unique.unique && !unique.primary);
        assert_eq!(unique.columns, ["name"]);
        let pk = info
            .indexes
            .iter()
            .find(|i| i.primary)
            .unwrap_or_else(|| panic!("{}: {:?}", t.name, info.indexes));
        assert_eq!(pk.columns, ["id"], "{}", t.name);
        assert!(pk.unique);
        let ddl = info.ddl.as_deref().expect("ddl");
        assert!(
            ddl.to_lowercase().contains("create table"),
            "{}: {ddl}",
            t.name
        );
        assert!(
            ddl.contains("t3_meta") && ddl.contains("anon"),
            "{}: {ddl}",
            t.name
        );
        // Estimates come from catalog stats and may be absent, never wrong-signed.
        assert!(info.row_estimate.is_none_or(|n| n >= 0), "{}", t.name);
        // Missing table is a clear error.
        let missing = DbObjectRef {
            name: "t3_missing_table".into(),
            ..obj
        };
        assert!(
            matches!(c.describe_table(missing).await, Err(CoreError::NotFound(_))),
            "{}",
            t.name
        );
        meta_cleanup(&c).await;
        c.close().await;
    }
}

#[tokio::test]
async fn t3_row_estimate_comes_from_catalog_stats() {
    it_only!();
    for t in all_targets().await.into_iter().filter(|t| {
        matches!(
            t.engine(),
            Engine::Mysql | Engine::Mariadb | Engine::Postgres
        )
    }) {
        let c = t.connect().await;
        run(&c, "DROP TABLE IF EXISTS t3_est").await;
        run_ok(&c, "CREATE TABLE t3_est (id INTEGER PRIMARY KEY)").await;
        if let Some(prep) = cte_prep(t.engine()) {
            run_ok(&c, prep).await;
        }
        let fill = match t.engine() {
            Engine::Postgres => "INSERT INTO t3_est SELECT g FROM generate_series(1, 5000) g; ANALYZE t3_est",
            _ => "INSERT INTO t3_est WITH RECURSIVE s(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM s WHERE n < 5000) SELECT n FROM s; ANALYZE TABLE t3_est",
        };
        run_ok(&c, fill).await;
        let (database, schema) = if t.engine() == Engine::Postgres {
            (Some("natidb".to_string()), Some("public".to_string()))
        } else {
            (Some("natidb".to_string()), None)
        };
        let info = c
            .describe_table(DbObjectRef {
                database,
                schema,
                name: "t3_est".into(),
            })
            .await
            .unwrap();
        let est = info
            .row_estimate
            .unwrap_or_else(|| panic!("{}: no estimate", t.name));
        assert!((4000..=6000).contains(&est), "{}: estimate {est}", t.name);
        run(&c, "DROP TABLE IF EXISTS t3_est").await;
        c.close().await;
    }
}

#[tokio::test]
async fn t3_completion_schema() {
    it_only!();
    let _lock = META_LOCK.lock().await;
    for t in all_targets().await {
        let c = meta_fixture(&t).await;
        let schema = c.completion_schema(None).await.unwrap();
        let tbl = schema
            .tables
            .iter()
            .find(|x| x.name == "t3_meta")
            .unwrap_or_else(|| panic!("{}: missing in {} tables", t.name, schema.tables.len()));
        assert_eq!(tbl.columns, ["id", "name", "note"], "{}", t.name);
        if t.engine() == Engine::Postgres {
            assert_eq!(tbl.schema.as_deref(), Some("public"));
        }
        let view = schema
            .tables
            .iter()
            .find(|x| x.name == "t3_meta_v")
            .expect("views are completable");
        assert_eq!(view.columns, ["id"]);
        // An explicit database narrows the answer on MySQL.
        if matches!(t.engine(), Engine::Mysql | Engine::Mariadb) {
            let other = c
                .completion_schema(Some("information_schema".into()))
                .await
                .unwrap();
            assert!(other
                .tables
                .iter()
                .any(|x| x.name.eq_ignore_ascii_case("tables")));
            assert!(!other.tables.iter().any(|x| x.name == "t3_meta"));
        }
        meta_cleanup(&c).await;
        c.close().await;
    }
}

#[tokio::test]
async fn t3_postgres_tls_modes() {
    it_only!();
    for (mode, client) in [
        (TlsMode::Require, false),
        (TlsMode::VerifyCa, false),
        (TlsMode::VerifyFull, false),
        (TlsMode::VerifyFull, true),
    ] {
        let t = tls_target(mode, client);
        let c = t.connect().await;
        let out = run_ok(
            &c,
            "SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()",
        )
        .await;
        assert_eq!(rows(&out[0])[0][0], json!(true), "{mode:?} client={client}");
        // The metadata pool uses TLS too.
        assert!(!c.list_objects(None, None).await.unwrap().is_empty());
        c.close().await;
    }
    // Plain TCP is refused only when the client insists on verification with the wrong CA.
    let mut bad = tls_target(TlsMode::VerifyCa, false);
    bad.config.tls.ca_cert_path = Some(
        dev_dir()
            .join("certs/client.crt")
            .to_string_lossy()
            .into_owned(),
    );
    let ep = natidb_core::model::Endpoint {
        host: bad.config.host.clone(),
        port: bad.config.port,
    };
    let err = natidb_core::sql::SqlClient::connect(&bad.config, &secrets(), &ep)
        .await
        .err()
        .expect("wrong CA must fail");
    assert!(err.to_string().contains("could not connect"), "{err}");
}

#[tokio::test]
async fn t3_tunnel_style_endpoint_keeps_the_configured_host_for_verification() {
    it_only!();
    // The dial target differs from the configured host (as with an SSH tunnel on 127.0.0.1):
    // verify-full must still check the certificate against "localhost".
    let t = tls_target(TlsMode::VerifyFull, false);
    let ep = natidb_core::model::Endpoint {
        host: "127.0.0.1".into(),
        port: 15433,
    };
    let c = natidb_core::sql::SqlClient::connect(&t.config, &secrets(), &ep)
        .await
        .unwrap();
    assert!(!c.server_version().is_empty());
    c.close().await;
}

#[tokio::test]
async fn t3_earlier_row_statements_keep_only_their_first_page() {
    it_only!();
    for t in all_targets().await {
        let c = t.connect().await;
        if let Some(prep) = cte_prep(t.engine()) {
            run_ok(&c, prep).await;
        }
        let script = format!("{}; SELECT 5", series(t.engine(), 1_000));
        let out = c.execute(&script, 10, false).await.unwrap();
        assert_eq!(out.len(), 2, "{}", t.name);
        let first_id = match &out[0] {
            StatementResult::Rows {
                query_id,
                first_page,
                ..
            } => {
                assert_eq!(first_page.rows.len(), 10);
                assert!(!first_page.done);
                query_id.clone()
            }
            o => panic!("{o:?}"),
        };
        // Only the last statement keeps a live cursor (one connection, one open result).
        assert!(!c.owns_query(&first_id), "{}", t.name);
        assert!(matches!(
            c.fetch_page(&first_id, 10).await,
            Err(CoreError::NotFound(_))
        ));
        assert_eq!(rows(&out[1]), &vec![vec![json!(5)]]);
        // The connection is clean for the next execution.
        assert_eq!(
            rows(&run_ok(&c, "SELECT 6").await[0]),
            &vec![vec![json!(6)]]
        );
        c.close().await;
    }
}

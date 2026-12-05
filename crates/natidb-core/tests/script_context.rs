//! Per-script database/schema context on the shared editor connection. Needs NATIDB_IT=1;
//! databases and schemas are prefixed `ctx_it_` (unique per test) and dropped at the end.

mod common_t3;

use natidb_core::model::*;
use natidb_core::sql::SqlClient;

use common_t3::{all_targets, rows, run_ok, Target};

async fn target(engine: Engine) -> Target {
    let mut t = all_targets()
        .await
        .into_iter()
        .find(|t| t.engine() == engine)
        .unwrap();
    // The dev root user may create databases; the app user may not.
    if matches!(engine, Engine::Mysql | Engine::Mariadb) {
        t.config.username = Some("root".into());
    }
    t
}

/// Two scope names unique to one test, so parallel tests never share them.
fn scopes(tag: &str) -> (String, String) {
    (format!("ctx_it_{tag}_a"), format!("ctx_it_{tag}_b"))
}

async fn in_ctx(c: &SqlClient, sql: &str, db: &str) -> Vec<StatementResult> {
    c.execute_in(sql, 100, false, Some(db)).await.unwrap()
}

fn first_cell(out: &[StatementResult]) -> String {
    let cell = &rows(out.last().expect("a result"))[0][0];
    cell.as_str()
        .map(str::to_string)
        .unwrap_or_else(|| cell.to_string())
}

fn kind(engine: Engine) -> (&'static str, &'static str) {
    if engine == Engine::Postgres {
        ("SCHEMA", " CASCADE")
    } else {
        ("DATABASE", "")
    }
}

/// Creates two scopes (databases or schemas) with a same-named table holding different values.
async fn setup(c: &SqlClient, engine: Engine, tag: &str) {
    let (kw, cascade) = kind(engine);
    let (a, b) = scopes(tag);
    for s in [&a, &b] {
        run_ok(c, &format!("DROP {kw} IF EXISTS {s}{cascade}")).await;
        run_ok(c, &format!("CREATE {kw} {s}")).await;
        run_ok(
            c,
            &format!(
                "CREATE TABLE {s}.t (id integer PRIMARY KEY, v varchar(40)); \
                 INSERT INTO {s}.t VALUES (1, '{s}')"
            ),
        )
        .await;
    }
}

async fn teardown(c: &SqlClient, engine: Engine, tag: &str) {
    let (kw, cascade) = kind(engine);
    let (a, b) = scopes(tag);
    for s in [&a, &b] {
        let _ = c
            .execute(&format!("DROP {kw} IF EXISTS {s}{cascade}"), 10, false)
            .await;
    }
}

async fn two_runs_see_their_own_tables(engine: Engine, tag: &str) {
    let c = target(engine).await.connect().await;
    let (a, b) = scopes(tag);
    setup(&c, engine, tag).await;
    for _ in 0..2 {
        assert_eq!(first_cell(&in_ctx(&c, "SELECT v FROM t", &a).await), a);
        assert_eq!(first_cell(&in_ctx(&c, "SELECT v FROM t", &b).await), b);
    }
    // The same context twice in a row keeps working (the second run skips the switch).
    assert_eq!(first_cell(&in_ctx(&c, "SELECT v FROM t", &b).await), b);
    teardown(&c, engine, tag).await;
}

#[tokio::test]
async fn mysql_runs_use_their_own_database() {
    it_only!();
    two_runs_see_their_own_tables(Engine::Mysql, "my").await;
}

#[tokio::test]
async fn mariadb_runs_use_their_own_database() {
    it_only!();
    two_runs_see_their_own_tables(Engine::Mariadb, "ma").await;
}

#[tokio::test]
async fn postgres_runs_use_their_own_search_path() {
    it_only!();
    two_runs_see_their_own_tables(Engine::Postgres, "pg").await;
}

#[tokio::test]
async fn postgres_switch_sets_first_schema_in_search_path() {
    it_only!();
    let c = target(Engine::Postgres).await.connect().await;
    let (a, _) = scopes("pgfirst");
    setup(&c, Engine::Postgres, "pgfirst").await;
    let out = in_ctx(&c, "SELECT (current_schemas(false))[1]", &a).await;
    assert_eq!(first_cell(&out), a);
    // public stays reachable after the chosen schema.
    let out = in_ctx(&c, "SELECT 'public' = ANY(current_schemas(false))", &a).await;
    assert_eq!(first_cell(&out), "true");
    teardown(&c, Engine::Postgres, "pgfirst").await;
}

#[tokio::test]
async fn user_use_statement_does_not_leave_a_stale_context() {
    it_only!();
    let c = target(Engine::Mysql).await.connect().await;
    let (a, b) = scopes("stale");
    setup(&c, Engine::Mysql, "stale").await;
    assert_eq!(first_cell(&in_ctx(&c, "SELECT v FROM t", &a).await), a);
    // The script moves the connection itself; the next bound run must switch back.
    run_ok(&c, &format!("USE {b}")).await;
    assert_eq!(first_cell(&in_ctx(&c, "SELECT v FROM t", &a).await), a);
    teardown(&c, Engine::Mysql, "stale").await;
}

async fn switching_inside_a_transaction_keeps_it(engine: Engine, tag: &str) {
    let c = target(engine).await.connect().await;
    let (a, b) = scopes(tag);
    setup(&c, engine, tag).await;
    in_ctx(&c, "BEGIN; INSERT INTO t VALUES (2, 'tx')", &a).await;
    // Another context while the transaction is open.
    assert_eq!(first_cell(&in_ctx(&c, "SELECT v FROM t", &b).await), b);
    assert_eq!(
        first_cell(&in_ctx(&c, "SELECT count(*) FROM t", &a).await),
        "2"
    );
    run_ok(&c, "ROLLBACK").await;
    let after = in_ctx(&c, "SELECT count(*) FROM t", &a).await;
    assert_eq!(
        first_cell(&after),
        "1",
        "rollback must undo the insert made before the switch"
    );
    teardown(&c, engine, tag).await;
}

#[tokio::test]
async fn mysql_switch_keeps_the_open_transaction() {
    it_only!();
    switching_inside_a_transaction_keeps_it(Engine::Mysql, "mytx").await;
}

#[tokio::test]
async fn postgres_switch_keeps_the_open_transaction() {
    it_only!();
    switching_inside_a_transaction_keeps_it(Engine::Postgres, "pgtx").await;
}

#[tokio::test]
async fn sqlite_ignores_the_context() {
    it_only!();
    let c = target(Engine::Sqlite).await.connect().await;
    let out = in_ctx(&c, "SELECT count(*) FROM seed", "whatever").await;
    assert_eq!(first_cell(&out), "0");
}

#[tokio::test]
async fn read_only_connection_still_runs_in_a_context() {
    it_only!();
    let admin = target(Engine::Mysql).await.connect().await;
    let (_, b) = scopes("ro");
    setup(&admin, Engine::Mysql, "ro").await;
    let ro = target(Engine::Mysql).await.read_only().connect().await;
    assert_eq!(first_cell(&in_ctx(&ro, "SELECT v FROM t", &b).await), b);
    // The guard still refuses user writes.
    let refused = in_ctx(&ro, "DROP TABLE t", &b).await;
    assert!(matches!(refused[0], StatementResult::Error { .. }));
    teardown(&admin, Engine::Mysql, "ro").await;
}

#[tokio::test]
async fn postgres_completion_includes_the_chosen_schema() {
    it_only!();
    let c = target(Engine::Postgres).await.connect().await;
    let (a, _) = scopes("pgcomp");
    setup(&c, Engine::Postgres, "pgcomp").await;
    let without = c.completion_schema(None).await.unwrap();
    assert!(!without
        .tables
        .iter()
        .any(|t| t.schema.as_deref() == Some(a.as_str())));
    let with = c.completion_schema(Some(a.clone())).await.unwrap();
    assert!(with
        .tables
        .iter()
        .any(|t| t.schema.as_deref() == Some(a.as_str()) && t.name == "t"));
    teardown(&c, Engine::Postgres, "pgcomp").await;
}

async fn current_db(c: &SqlClient, db: Option<&str>) -> String {
    let out = c
        .execute_in("SELECT DATABASE()", 10, false, db)
        .await
        .unwrap();
    first_cell(&out)
}

async fn first_schema(c: &SqlClient, db: Option<&str>) -> String {
    let out = c
        .execute_in("SELECT (current_schemas(false))[1]", 10, false, db)
        .await
        .unwrap();
    first_cell(&out)
}

// Probe 2: a leading comment must not hide a user USE from the remembered context.
#[tokio::test]
async fn mysql_use_behind_a_comment_is_noticed() {
    it_only!();
    let c = target(Engine::Mysql).await.connect().await;
    let (a, b) = scopes("cmt");
    setup(&c, Engine::Mysql, "cmt").await;
    assert_eq!(current_db(&c, Some(&a)).await, a);
    // Another script moves the shared connection behind a comment.
    c.execute_in(&format!("-- go\nUSE {b}; SELECT 1"), 10, false, None)
        .await
        .unwrap();
    assert_eq!(current_db(&c, Some(&a)).await, a);
    teardown(&c, Engine::Mysql, "cmt").await;
}

// Probe 3: a script bound to nothing does not inherit the previous script's schema.
#[tokio::test]
async fn postgres_unbound_run_goes_back_to_the_default_path() {
    it_only!();
    let c = target(Engine::Postgres).await.connect().await;
    let (a, _) = scopes("pgdef");
    setup(&c, Engine::Postgres, "pgdef").await;
    assert_eq!(first_schema(&c, Some(&a)).await, a);
    assert_ne!(first_schema(&c, None).await, a);
    teardown(&c, Engine::Postgres, "pgdef").await;
}

// Probe 4: on MySQL an unbound run returns to the connection's configured database.
#[tokio::test]
async fn mysql_unbound_run_returns_to_the_configured_database() {
    it_only!();
    let t = target(Engine::Mysql).await;
    let default_db = t.config.database.clone().unwrap();
    let c = t.connect().await;
    let (a, _) = scopes("mydef");
    setup(&c, Engine::Mysql, "mydef").await;
    assert_eq!(current_db(&c, Some(&a)).await, a);
    assert_eq!(current_db(&c, None).await, default_db);
    teardown(&c, Engine::Mysql, "mydef").await;
}

// Probe 5: an aborted transaction can still be rolled back by a bound script.
#[tokio::test]
async fn postgres_rollback_runs_before_the_switch_in_an_aborted_transaction() {
    it_only!();
    let c = target(Engine::Postgres).await.connect().await;
    let (a, _) = scopes("pgab");
    setup(&c, Engine::Postgres, "pgab").await;
    c.execute_in(
        "BEGIN; SET LOCAL search_path = public; SELECT bad_col FROM t;",
        10,
        false,
        Some(&a),
    )
    .await
    .unwrap();
    let out = c
        .execute_in("ROLLBACK;", 10, false, Some(&a))
        .await
        .unwrap();
    assert!(
        out.iter()
            .all(|r| !matches!(r, StatementResult::Error { .. })),
        "{out:?}"
    );
    assert_eq!(first_schema(&c, Some(&a)).await, a);
    teardown(&c, Engine::Postgres, "pgab").await;
}

// Probe 6: a switch made inside a transaction is undone by ROLLBACK and must be redone.
#[tokio::test]
async fn postgres_switch_is_redone_after_a_rollback() {
    it_only!();
    let c = target(Engine::Postgres).await.connect().await;
    let (a, _) = scopes("pgrb");
    setup(&c, Engine::Postgres, "pgrb").await;
    c.execute_in("BEGIN", 10, false, None).await.unwrap();
    // The switch happens inside the open transaction.
    assert_eq!(first_schema(&c, Some(&a)).await, a);
    let out = c
        .execute_in(
            "ROLLBACK; SELECT (current_schemas(false))[1]",
            10,
            false,
            Some(&a),
        )
        .await
        .unwrap();
    assert_eq!(first_cell(&out), a);
    teardown(&c, Engine::Postgres, "pgrb").await;
}

/// No database selected and none configured (DBeaver-style "no default database"): autocomplete
/// still knows every database's tables, qualified by database.
#[tokio::test]
async fn mysql_completion_without_a_database_lists_every_database() {
    it_only!();
    for engine in [Engine::Mysql, Engine::Mariadb] {
        let mut t = target(engine).await;
        t.config.database = None;
        let c = t.connect().await;
        let tag = if engine == Engine::Mysql {
            "nodb_my"
        } else {
            "nodb_ma"
        };
        let (a, b) = scopes(tag);
        setup(&c, engine, tag).await;
        let schema = c.completion_schema(None).await.unwrap();
        for s in [&a, &b] {
            let tbl = schema
                .tables
                .iter()
                .find(|x| x.name == "t" && x.schema.as_deref() == Some(s.as_str()))
                .unwrap_or_else(|| panic!("{engine:?}: {s}.t missing"));
            assert_eq!(tbl.columns, ["id", "v"]);
        }
        assert!(
            !schema
                .tables
                .iter()
                .any(|x| x.schema.as_deref() == Some("mysql")),
            "system databases are left out"
        );
        teardown(&c, engine, tag).await;
    }
}

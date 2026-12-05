//! Round 2 (R2-1): the read-only guard sees quoted identifiers by their unquoted text, and WITH
//! queries that merely call REPLACE() / TRUNCATE() are not refused. SQLite always runs; the
//! server engines need NATIDB_IT=1.

mod common_t3;

use natidb_core::model::Engine;
use natidb_core::sql::{read_only_refusal, SqlClient};

use common_t3::{all_targets, run, run_ok, sqlite_target, Target};

async fn targets() -> Vec<Target> {
    if common_t3::enabled() {
        all_targets().await
    } else {
        vec![sqlite_target().await]
    }
}

async fn refused(c: &SqlClient, sql: &str) -> bool {
    let out = c.execute(sql, 10, false).await.unwrap();
    read_only_refusal(&out).is_some()
}

#[tokio::test]
async fn r2_1_quoted_identifiers_cannot_switch_read_only_off() {
    for t in targets().await {
        let attacks: &[&str] = match t.engine() {
            Engine::Postgres | Engine::Sqlite => &[
                "SET \"default_transaction_read_only\" = off",
                "SET \"DEFAULT_TRANSACTION_READ_ONLY\" TO off",
                "SET LOCAL \"transaction_read_only\" = off",
                "SELECT \"set_config\"('default_transaction_read_only', 'off', false)",
                "SELECT pg_catalog.\"set_config\"('default_transaction_read_only', 'off', false)",
            ],
            _ => &[
                "SET `tx_read_only` = 0",
                "SET SESSION `transaction_read_only` = 0",
                "SET @@session.`tx_read_only` = 0",
                "SET @@`transaction_read_only` = 0",
            ],
        };
        let c = t.read_only().connect().await;
        for sql in attacks {
            assert!(refused(&c, sql).await, "{}: must be refused: {sql}", t.name);
        }
        // Quoted names that are not read-only settings stay allowed.
        let fine: &[&str] = match t.engine() {
            Engine::Postgres | Engine::Sqlite => &["SET \"search_path\" = public"],
            _ => &["SET `sql_mode` = ''"],
        };
        for sql in fine {
            assert!(
                !refused(&c, sql).await,
                "{}: must be allowed: {sql}",
                t.name
            );
        }
        c.close().await;
    }
}

#[tokio::test]
async fn r2_1_with_queries_calling_replace_or_truncate_functions_are_allowed() {
    for t in targets().await {
        let c = t.read_only().connect().await;
        for sql in [
            "WITH x AS (SELECT replace('abc', 'b', 'x') AS r) SELECT * FROM x",
            "WITH x AS (SELECT truncate(1.5, 0) AS r) SELECT * FROM x",
            "WITH x AS (SELECT 1 AS r) SELECT replace('abc', 'b', 'x'), r FROM x",
        ] {
            assert!(
                !refused(&c, sql).await,
                "{}: must be allowed: {sql}",
                t.name
            );
        }
        // The function form really works where the engine has it.
        if t.engine() != Engine::Sqlite {
            run_ok(
                &c,
                "WITH x AS (SELECT replace('abc', 'b', 'x') AS r) SELECT * FROM x",
            )
            .await;
        }
        // The statement forms stay blocked.
        for sql in [
            "WITH x AS (SELECT 1) REPLACE INTO t SELECT * FROM x",
            "WITH x AS (SELECT 1) TRUNCATE TABLE t",
        ] {
            assert!(refused(&c, sql).await, "{}: must be refused: {sql}", t.name);
        }
        run(&c, "SELECT 1").await;
        c.close().await;
    }
}

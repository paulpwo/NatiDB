//! Round 2 (R2-2, R2-3): transaction tracking and the bounded drain of an abandoned cursor on
//! Postgres. Needs NATIDB_IT=1; objects are prefixed `r2_` and cleaned up.

mod common_t3;

use std::time::{Duration, Instant};

use natidb_core::model::*;
use natidb_core::sql::SqlClient;
use serde_json::json;

use common_t3::{all_targets, rows, run, run_ok};

async fn pg_client() -> SqlClient {
    all_targets()
        .await
        .into_iter()
        .find(|t| t.engine() == Engine::Postgres)
        .unwrap()
        .connect()
        .await
}

fn is_rows_open(r: Option<&StatementResult>) -> bool {
    matches!(r, Some(StatementResult::Rows { first_page, .. }) if !first_page.done)
}

// R2-2 --------------------------------------------------------------------------------------

#[tokio::test]
async fn r2_2_commit_and_chain_keeps_the_transaction_open() {
    it_only!();
    let c = pg_client().await;
    let other = pg_client().await;
    run_ok(
        &c,
        "DROP TABLE IF EXISTS r2_chain; CREATE TABLE r2_chain (id integer PRIMARY KEY, v integer); \
         INSERT INTO r2_chain VALUES (1, 0)",
    )
    .await;
    // COMMIT AND CHAIN opens the next transaction at once; its UPDATE must survive an
    // abandoned cursor and the final COMMIT.
    let out = c
        .execute(
            "BEGIN; COMMIT AND CHAIN; UPDATE r2_chain SET v = 2 WHERE id = 1; \
             SELECT g, repeat('x', 50) FROM generate_series(1, 300000) g",
            50,
            false,
        )
        .await
        .unwrap();
    assert!(is_rows_open(out.last()), "{out:?}");
    let commit = run(&c, "COMMIT").await;
    assert!(
        !commit
            .iter()
            .any(|r| matches!(r, StatementResult::Error { .. })),
        "{commit:?}"
    );
    let seen = run_ok(&other, "SELECT v FROM r2_chain WHERE id = 1").await;
    let v = rows(&seen[0])[0][0].clone();
    run(&other, "DROP TABLE IF EXISTS r2_chain").await;
    c.close().await;
    other.close().await;
    assert_eq!(
        v,
        json!(2),
        "the chained transaction's UPDATE must be committed"
    );
}

// R2-3 --------------------------------------------------------------------------------------

#[tokio::test]
async fn r2_3_drain_inside_a_transaction_is_bounded_and_reports_the_abort() {
    it_only!();
    let c = pg_client().await;
    let other = pg_client().await;
    c.set_tx_drain_limit(Duration::from_secs(1));
    run_ok(
        &c,
        "DROP TABLE IF EXISTS r2_drain; CREATE TABLE r2_drain (id integer PRIMARY KEY, v integer); \
         INSERT INTO r2_drain VALUES (1, 0)",
    )
    .await;
    // pg_sleep makes the server produce about 1000 rows per second: far too slow to drain.
    let out = c
        .execute(
            "BEGIN; UPDATE r2_drain SET v = 2 WHERE id = 1; \
             SELECT g, pg_sleep(0.001) FROM generate_series(1, 300000) g",
            50,
            false,
        )
        .await
        .unwrap();
    assert!(is_rows_open(out.last()), "{out:?}");

    let started = Instant::now();
    let next = tokio::time::timeout(Duration::from_secs(30), c.execute("COMMIT", 10, false))
        .await
        .expect("the drain must be bounded")
        .unwrap();
    let took = started.elapsed();
    let Some(StatementResult::Error { sql, message }) = next.first() else {
        panic!("the next result must start with an abort notice: {next:?}");
    };
    assert!(sql.is_empty(), "the notice has no SQL: {sql}");
    assert!(
        message.contains("transaction was aborted") && message.contains("not saved"),
        "{message}"
    );
    assert!(took < Duration::from_secs(20), "took {took:?}");

    // The connection is usable again and nothing was committed silently.
    run_ok(&c, "SELECT 1").await;
    let seen = run_ok(&other, "SELECT v FROM r2_drain WHERE id = 1").await;
    let v = rows(&seen[0])[0][0].clone();
    run(&other, "DROP TABLE IF EXISTS r2_drain").await;
    c.close().await;
    other.close().await;
    assert_eq!(v, json!(0));
}

#[tokio::test]
async fn r2_3_a_fast_drain_inside_a_transaction_still_keeps_the_transaction() {
    it_only!();
    let c = pg_client().await;
    let other = pg_client().await;
    run_ok(
        &c,
        "DROP TABLE IF EXISTS r2_fast; CREATE TABLE r2_fast (id integer PRIMARY KEY, v integer); \
         INSERT INTO r2_fast VALUES (1, 0)",
    )
    .await;
    let out = c
        .execute(
            "BEGIN; UPDATE r2_fast SET v = 2 WHERE id = 1; \
             SELECT g, repeat('x', 50) FROM generate_series(1, 300000) g",
            50,
            false,
        )
        .await
        .unwrap();
    assert!(is_rows_open(out.last()), "{out:?}");
    let commit = run(&c, "COMMIT").await;
    assert!(
        matches!(commit.first(), Some(StatementResult::Affected { .. })),
        "no notice when the drain finished in time: {commit:?}"
    );
    let seen = run_ok(&other, "SELECT v FROM r2_fast WHERE id = 1").await;
    let v = rows(&seen[0])[0][0].clone();
    run(&other, "DROP TABLE IF EXISTS r2_fast").await;
    c.close().await;
    other.close().await;
    assert_eq!(v, json!(2));
}

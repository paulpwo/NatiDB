//! Cancel safety of the assistant's metadata reads (review finding new-1-0): dropping the future
//! of `read_meta_rows` mid-query must not return a connection with an open transaction to the
//! pool. Needs NATIDB_IT=1.

mod common_t3;

use std::time::Duration;

use natidb_core::model::*;
use natidb_core::sql::SqlClient;

use common_t3::{all_targets, rows, run_ok};

async fn client_of(engine: Engine) -> SqlClient {
    all_targets()
        .await
        .into_iter()
        .find(|t| t.engine() == engine)
        .unwrap()
        .connect()
        .await
}

#[tokio::test]
async fn cancelled_meta_read_leaves_no_transaction_open_postgres() {
    it_only!();
    let c = client_of(Engine::Postgres).await;
    let other = client_of(Engine::Postgres).await;
    let before = idle_in_tx(&other).await;
    // Dropped by the timeout while the server is still sleeping inside BEGIN READ ONLY.
    let cancelled = tokio::time::timeout(
        Duration::from_millis(300),
        c.read_meta_rows("SELECT pg_sleep(1.5)", 10, None),
    )
    .await;
    assert!(cancelled.is_err(), "the read should still be running");
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(
        idle_in_tx(&other).await,
        before,
        "a transaction was left open"
    );
    // The metadata pool is still usable.
    c.read_meta_rows("SELECT 1", 10, None).await.unwrap();
}

async fn idle_in_tx(c: &SqlClient) -> i64 {
    let out = run_ok(
        c,
        "SELECT count(*) FROM pg_stat_activity WHERE state LIKE 'idle in transaction%' \
         AND datname = current_database()",
    )
    .await;
    match &rows(out.last().unwrap())[0][0] {
        serde_json::Value::Number(n) => n.as_i64().unwrap(),
        serde_json::Value::String(s) => s.parse().unwrap(),
        other => panic!("{other:?}"),
    }
}

//! F5: resident memory while paging a large MySQL table (T8H). Needs NATIDB_IT=1 and the dev stack.
//! Prints RSS (via `ps`) at each stage; asserts that repeated paging does not keep growing it.

mod common_t3;

use std::process::Command;

use natidb_core::model::{Engine, StatementResult};

use common_t3::{all_targets, run_ok};

fn rss_mb() -> f64 {
    let out = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .unwrap_or(0.0)
        / 1024.0
}

/// Opens `sql`, pages `pages` times of 500 rows, then closes the cursor.
async fn page_through(client: &natidb_core::sql::SqlClient, sql: &str, pages: usize) -> usize {
    let out = client.execute(sql, 500, false).await.unwrap();
    let StatementResult::Rows {
        query_id,
        first_page,
        ..
    } = &out[0]
    else {
        panic!("{:?}", out[0]);
    };
    // The command layer serializes every page to JSON for the webview; mimic that transient copy.
    let mut json_bytes = serde_json::to_string(&out).unwrap().len();
    let mut rows = first_page.rows.len();
    for _ in 1..pages {
        let p = client.fetch_page(query_id, 500).await.unwrap();
        json_bytes += serde_json::to_string(&p).unwrap().len();
        rows += p.rows.len();
        if p.done {
            break;
        }
    }
    client.close_query(query_id).await.unwrap();
    assert!(json_bytes > 0);
    rows
}

#[tokio::test(flavor = "multi_thread")]
async fn t8h_rss_while_paging_a_150k_row_table() {
    it_only!();
    let target = all_targets()
        .await
        .into_iter()
        .find(|t| t.engine() == Engine::Mysql)
        .unwrap();
    let setup = target.connect().await;
    run_ok(&setup, "SET SESSION cte_max_recursion_depth = 200000").await;
    run_ok(
        &setup,
        "DROP TABLE IF EXISTS t8h_big;\
         CREATE TABLE t8h_big (id INT PRIMARY KEY, label VARCHAR(40), note VARCHAR(80));\
         INSERT INTO t8h_big SELECT n, CONCAT('row-', n), CONCAT('some note text for row ', n) FROM \
         (WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM seq WHERE n < 150000) SELECT n FROM seq) s",
    )
    .await;
    setup.close().await;

    let baseline = rss_mb();
    let a = target.connect().await;
    let b = target.connect().await;
    let connected = rss_mb();
    let mut stages = Vec::new();
    for round in 1..=3 {
        let n = page_through(&a, "SELECT * FROM t8h_big ORDER BY id", 15).await;
        let m = page_through(&b, "SELECT * FROM t8h_big ORDER BY id", 15).await;
        assert_eq!((n, m), (7500, 7500));
        stages.push((round, rss_mb()));
    }
    // A cursor left open and abandoned by a new statement.
    let _ = a
        .execute("SELECT * FROM t8h_big", 500, false)
        .await
        .unwrap();
    let open = rss_mb();
    a.execute("SELECT 1", 10, false).await.unwrap();
    let after_close = rss_mb();
    a.close().await;
    b.close().await;
    let closed = rss_mb();
    eprintln!("F5 baseline {baseline:.1} MB, two sessions {connected:.1} MB");
    for (r, v) in &stages {
        eprintln!("F5 after paging round {r}: {v:.1} MB");
    }
    eprintln!("F5 cursor open {open:.1}, after replaced {after_close:.1}, after close {closed:.1}");

    let cleanup = target.connect().await;
    run_ok(&cleanup, "DROP TABLE IF EXISTS t8h_big").await;
    cleanup.close().await;

    // Allocator high-water mark is fine; unbounded growth between rounds is not.
    let growth = stages[2].1 - stages[0].1;
    assert!(growth < 15.0, "RSS kept growing across rounds: {stages:?}");
}

//! Abandoning a half-read cursor must not poison the next statement on the same connection (T8H).
//! Needs NATIDB_IT=1 and the dev stack.

mod common_t3;

use natidb_core::model::{Engine, StatementResult};

use common_t3::{all_targets, run_ok};

#[tokio::test]
async fn t8h_next_statement_runs_cleanly_after_closing_a_half_read_cursor() {
    it_only!();
    for t in all_targets().await {
        if t.engine() == Engine::Sqlite {
            continue;
        }
        let c = t.connect().await;
        let big = match t.engine() {
            Engine::Postgres => {
                "SELECT g, repeat('x', 50) FROM generate_series(1, 300000) g".to_string()
            }
            _ => {
                let prep = if t.engine() == Engine::Mariadb {
                    "SET SESSION max_recursive_iterations = 400000"
                } else {
                    "SET SESSION cte_max_recursion_depth = 400000"
                };
                run_ok(&c, prep).await;
                "WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM seq WHERE n < 300000) \
                 SELECT n, REPEAT('x', 50) FROM seq"
                    .to_string()
            }
        };
        for i in 0..15 {
            let out = c.execute(&big, 200, false).await.unwrap();
            let StatementResult::Rows { query_id, .. } = &out[0] else {
                panic!("{}: round {i}: {:?}", t.name, out[0]);
            };
            c.fetch_page(query_id, 200).await.unwrap();
            // Either close the cursor or replace it with a new statement.
            if i % 2 == 0 {
                c.close_query(query_id).await.unwrap();
            }
            let next = c
                .execute("SELECT 41 + 1 AS answer", 10, false)
                .await
                .unwrap();
            assert!(
                matches!(&next[0], StatementResult::Rows { first_page, .. } if first_page.rows.len() == 1),
                "{}: round {i}: {:?}",
                t.name,
                next[0]
            );
        }
        c.close().await;
    }
}

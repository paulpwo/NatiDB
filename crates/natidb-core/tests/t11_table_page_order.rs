//! T11 (F-2): table_page order for tables without a primary key. Postgres orders by ctid (real
//! tables only), SQLite by rowid, MySQL/MariaDB and views add no ORDER BY and say so through
//! `unstable_order`. SQLite always runs; the server engines need NATIDB_IT=1. Objects: `t11_`.

mod common_t3;

use natidb_core::model::*;
use natidb_core::sql::SqlClient;

use common_t3::{all_targets, run, run_ok, sqlite_target, Target};

async fn targets() -> Vec<Target> {
    if common_t3::enabled() {
        all_targets().await
    } else {
        vec![sqlite_target().await]
    }
}

fn request(name: &str, sort: &[(&str, bool)], offset: u64, limit: u32) -> TablePageRequest {
    TablePageRequest {
        object: DbObjectRef {
            database: None,
            schema: None,
            name: name.into(),
        },
        filter: None,
        sort: sort
            .iter()
            .map(|(c, d)| TableSort {
                column: (*c).into(),
                desc: *d,
            })
            .collect(),
        offset,
        limit,
    }
}

/// Reads a whole table in pages of 7; returns the first column of every row and the page flags.
async fn read_all(c: &SqlClient, name: &str, sort: &[(&str, bool)]) -> (Vec<i64>, bool) {
    let mut seen = Vec::new();
    let mut unstable = false;
    let mut offset = 0u64;
    loop {
        let page = c.table_page(&request(name, sort, offset, 7)).await.unwrap();
        unstable |= page.unstable_order;
        seen.extend(page.rows.iter().map(|r| r[0].as_i64().unwrap()));
        if !page.has_more {
            return (seen, unstable);
        }
        offset += 7;
        assert!(offset < 1_000, "paging does not end");
    }
}

async fn drop_all(c: &SqlClient, n: u8) {
    run(c, &format!("DROP VIEW IF EXISTS t11_ord{n}_view")).await;
    run(c, &format!("DROP TABLE IF EXISTS t11_ord{n}")).await;
}

#[tokio::test]
async fn t11_table_without_primary_key_pages_with_the_best_order_the_engine_offers() {
    for t in targets().await {
        let c = t.connect().await;
        drop_all(&c, 1).await;
        // Types without an ordering operator (json[]) must not break paging.
        let extra = match t.engine() {
            Engine::Postgres => ", doc json[]",
            _ => "",
        };
        run_ok(
            &c,
            &format!("CREATE TABLE t11_ord1 (v INTEGER, grp INTEGER{extra})"),
        )
        .await;
        let values: Vec<String> = (0..30)
            .map(|i| format!("({}, {})", (i * 11) % 30, i % 3))
            .collect();
        run_ok(
            &c,
            &format!("INSERT INTO t11_ord1 (v, grp) VALUES {}", values.join(", ")),
        )
        .await;
        for sort in [&[][..], &[("grp", false)][..]] {
            let (mut seen, unstable) = read_all(&c, "t11_ord1", sort).await;
            let stable = matches!(t.engine(), Engine::Postgres | Engine::Sqlite);
            assert_eq!(unstable, !stable, "{} sort {sort:?}", t.name);
            assert_eq!(seen.len(), 30, "{} sort {sort:?}", t.name);
            if stable {
                seen.sort_unstable();
                assert_eq!(
                    seen,
                    (0..30).collect::<Vec<_>>(),
                    "{}: each row once",
                    t.name
                );
            }
        }
        drop_all(&c, 1).await;
        c.close().await;
    }
}

#[tokio::test]
async fn t11_a_table_with_a_primary_key_is_never_flagged() {
    for t in targets().await {
        let c = t.connect().await;
        drop_all(&c, 2).await;
        run_ok(
            &c,
            "CREATE TABLE t11_ord2 (id INTEGER PRIMARY KEY, grp INTEGER)",
        )
        .await;
        run_ok(&c, "INSERT INTO t11_ord2 VALUES (1, 1), (2, 1), (3, 2)").await;
        let (seen, unstable) = read_all(&c, "t11_ord2", &[("grp", true)]).await;
        assert!(!unstable, "{}", t.name);
        assert_eq!(seen, vec![3, 1, 2], "{}", t.name);
        drop_all(&c, 2).await;
        c.close().await;
    }
}

#[tokio::test]
async fn t11_postgres_views_get_no_order_by_and_are_flagged() {
    if !common_t3::enabled() {
        eprintln!("skipped: set NATIDB_IT=1 to run");
        return;
    }
    for t in all_targets().await {
        if t.engine() != Engine::Postgres {
            continue;
        }
        let c = t.connect().await;
        drop_all(&c, 3).await;
        run_ok(
            &c,
            "CREATE TABLE t11_ord3 (id INTEGER PRIMARY KEY, doc json)",
        )
        .await;
        run_ok(&c, "INSERT INTO t11_ord3 VALUES (1, '{}'), (2, '{}')").await;
        run_ok(
            &c,
            "CREATE VIEW t11_ord3_view AS SELECT id, doc FROM t11_ord3",
        )
        .await;
        let page = c
            .table_page(&request("t11_ord3_view", &[], 0, 10))
            .await
            .unwrap();
        assert_eq!(page.rows.len(), 2);
        assert!(page.unstable_order);
        drop_all(&c, 3).await;
        c.close().await;
    }
}

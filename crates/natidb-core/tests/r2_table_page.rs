//! Round 2 (R2-6): table_page ordering is total, so paging returns every row exactly once.
//! SQLite always runs; the server engines need NATIDB_IT=1. Objects are prefixed `r2_`.

mod common_t3;

use std::collections::BTreeMap;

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

fn object(name: &str) -> DbObjectRef {
    DbObjectRef {
        database: None,
        schema: None,
        name: name.into(),
    }
}

/// Reads the whole table through pages of `limit` rows; returns each row as "a|b".
async fn read_all(c: &SqlClient, name: &str, sort: &[(&str, bool)], limit: u32) -> Vec<String> {
    let mut seen = Vec::new();
    let mut offset = 0u64;
    loop {
        let page = c
            .table_page(&TablePageRequest {
                object: object(name),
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
            })
            .await
            .unwrap();
        for r in &page.rows {
            seen.push(format!("{}|{}", r[0], r[1]));
        }
        if !page.has_more {
            return seen;
        }
        offset += u64::from(limit);
        assert!(offset < 10_000, "paging does not end");
    }
}

fn assert_each_once(seen: &[String], expected: usize, what: &str) {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for s in seen {
        *counts.entry(s).or_default() += 1;
    }
    let dup: Vec<_> = counts.iter().filter(|(_, n)| **n > 1).collect();
    assert!(dup.is_empty(), "{what}: rows returned twice: {dup:?}");
    assert_eq!(seen.len(), expected, "{what}: rows skipped");
}

/// 600 rows, values inserted in scrambled order, `grp` has only 3 distinct values.
fn insert_sql(table: &str) -> String {
    let values: Vec<String> = (0..600)
        .map(|i| {
            let k = (i * 7919) % 600;
            format!("({}, {})", k % 3, k)
        })
        .collect();
    format!("INSERT INTO {table} VALUES {}", values.join(", "))
}

#[tokio::test]
async fn r2_6_user_sort_on_a_non_unique_column_pages_every_row_once() {
    for t in targets().await {
        let c = t.connect().await;
        run(&c, "DROP TABLE IF EXISTS r2_sort").await;
        run_ok(
            &c,
            "CREATE TABLE r2_sort (grp INTEGER, id INTEGER PRIMARY KEY)",
        )
        .await;
        run_ok(&c, &insert_sql("r2_sort")).await;
        for limit in [7, 25] {
            let seen = read_all(&c, "r2_sort", &[("grp", false)], limit).await;
            assert_each_once(&seen, 600, &format!("{} limit {limit}", t.name));
            let seen = read_all(&c, "r2_sort", &[("grp", true)], limit).await;
            assert_each_once(&seen, 600, &format!("{} desc limit {limit}", t.name));
        }
        run(&c, "DROP TABLE IF EXISTS r2_sort").await;
        c.close().await;
    }
}

#[tokio::test]
async fn r2_6_table_without_primary_key_pages_every_row_once() {
    for t in targets().await {
        let c = t.connect().await;
        run(&c, "DROP TABLE IF EXISTS r2_nopk").await;
        run_ok(&c, "CREATE TABLE r2_nopk (grp INTEGER, val INTEGER)").await;
        run_ok(&c, &insert_sql("r2_nopk")).await;
        // An exact duplicate row: identical rows are the only allowed ties.
        run_ok(&c, "INSERT INTO r2_nopk VALUES (0, 0)").await;
        for sort in [&[][..], &[("grp", false)][..], &[("grp", true)][..]] {
            let seen = read_all(&c, "r2_nopk", sort, 7).await;
            // MySQL/MariaDB have no row identifier (T11 F-2): the page order is not stable there,
            // so only the row count is checked; Postgres (ctid) and SQLite (rowid) stay exact.
            if matches!(t.engine(), Engine::Mysql | Engine::Mariadb) {
                assert_eq!(seen.len(), 601, "{} sort {sort:?}", t.name);
                continue;
            }
            // 0|0 exists twice on purpose; every other row exactly once.
            let (dups, rest): (Vec<String>, Vec<String>) =
                seen.into_iter().partition(|s| s == "0|0");
            assert_eq!(dups.len(), 2, "{} sort {sort:?}", t.name);
            assert_each_once(&rest, 599, &format!("{} sort {sort:?}", t.name));
        }
        run(&c, "DROP TABLE IF EXISTS r2_nopk").await;
        c.close().await;
    }
}

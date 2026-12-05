//! T11: `table_count` (SELECT COUNT(*) on the metadata pool) for every engine: with and without a
//! filter, the same filter validation and read-only guard as `table_page`. SQLite always runs;
//! the server engines need NATIDB_IT=1. Objects are prefixed `t11_`.

mod common_t3;

use natidb_core::model::*;
use natidb_core::sql::{app_error, SqlClient};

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

async fn count(c: &SqlClient, table: &str, filter: Option<&str>) -> u64 {
    c.table_count(&object(table), filter).await.unwrap()
}

async fn fixture(t: &Target, table: &str) -> SqlClient {
    let c = t.connect().await;
    run(&c, &format!("DROP TABLE IF EXISTS {table}")).await;
    run_ok(
        &c,
        &format!("CREATE TABLE {table} (id INTEGER PRIMARY KEY, name VARCHAR(20), grp INTEGER)"),
    )
    .await;
    let values: Vec<String> = (1..=25)
        .map(|i| format!("({i}, 'n{i}', {})", i % 3))
        .collect();
    run_ok(
        &c,
        &format!("INSERT INTO {table} VALUES {}", values.join(", ")),
    )
    .await;
    c
}

#[tokio::test]
async fn t11_counts_all_rows_and_filtered_rows() {
    for t in targets().await {
        let c = fixture(&t, "t11_count").await;
        let name = t.name;
        assert_eq!(count(&c, "t11_count", None).await, 25, "{name}");
        assert_eq!(
            count(&c, "t11_count", Some("   ")).await,
            25,
            "{name}: blank filter"
        );
        assert_eq!(count(&c, "t11_count", Some("grp = 1")).await, 9, "{name}");
        // A trailing comment must not break the statement.
        assert_eq!(
            count(&c, "t11_count", Some("grp = 1 -- group one")).await,
            9,
            "{name}"
        );
        assert_eq!(count(&c, "t11_count", Some("id > 100")).await, 0, "{name}");
        assert_eq!(
            count(&c, "t11_count", Some("name = 'a;b' OR id = 3")).await,
            1,
            "{name}: a quoted semicolon is data"
        );
        run(&c, "DROP TABLE IF EXISTS t11_count").await;
        c.close().await;
    }
}

#[tokio::test]
async fn t11_refuses_the_filters_table_page_refuses() {
    for t in targets().await {
        let c = fixture(&t, "t11_refuse").await;
        for bad in [
            "id = 1; DROP TABLE t11_refuse",
            "id = 1;",
            "id = 1) OR (id = 2",
            "name = 'open",
        ] {
            let e = c
                .table_count(&object("t11_refuse"), Some(bad))
                .await
                .expect_err(&format!("{}: {bad}", t.name));
            assert_eq!(app_error(e).code, "invalid", "{}: {bad}", t.name);
        }
        assert_eq!(
            count(&c, "t11_refuse", None).await,
            25,
            "{}: table intact",
            t.name
        );
        run(&c, "DROP TABLE IF EXISTS t11_refuse").await;
        c.close().await;
    }
}

#[tokio::test]
async fn t11_read_only_connections_count_but_refuse_writing_filters() {
    if !common_t3::enabled() {
        eprintln!("skipped: set NATIDB_IT=1 to run");
        return;
    }
    for t in all_targets().await {
        let w = fixture(&t, "t11_ro").await;
        let c = t.read_only().connect().await;
        assert_eq!(count(&c, "t11_ro", Some("id <= 3")).await, 3, "{}", t.name);
        let e = c
            .table_count(&object("t11_ro"), Some("id IN (SELECT 1 INTO t11_copy)"))
            .await
            .expect_err(t.name);
        assert_eq!(app_error(e).code, "read_only", "{}", t.name);
        c.close().await;
        run(&w, "DROP TABLE IF EXISTS t11_ro").await;
        w.close().await;
    }
}

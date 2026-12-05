//! Table viewer pages (F1): LIMIT/OFFSET on the metadata pool for every engine. Needs
//! NATIDB_IT=1 for the server engines (SQLite always runs); objects are prefixed `f1_`.

mod common_t3;

use natidb_core::model::*;
use natidb_core::sql::{app_error, SqlClient};
use serde_json::json;

use common_t3::{all_targets, run, run_ok, Target};

fn quote(e: Engine, name: &str) -> String {
    match e {
        Engine::Mysql | Engine::Mariadb => format!("`{name}`"),
        _ => format!("\"{name}\""),
    }
}

fn object() -> DbObjectRef {
    DbObjectRef {
        database: None,
        schema: None,
        name: "f1_pages".into(),
    }
}

fn request(
    filter: Option<&str>,
    sort: &[(&str, bool)],
    offset: u64,
    limit: u32,
) -> TablePageRequest {
    TablePageRequest {
        object: object(),
        filter: filter.map(String::from),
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

fn ids(p: &TablePage) -> Vec<i64> {
    p.rows.iter().map(|r| r[0].as_i64().unwrap()).collect()
}

/// 25 rows inserted newest first, so only an ORDER BY can make them come back ascending.
async fn fixture(t: &Target) -> SqlClient {
    let c = t.connect().await;
    let e = t.engine();
    run(&c, "DROP TABLE IF EXISTS f1_pages").await;
    run_ok(
        &c,
        &format!(
            "CREATE TABLE f1_pages (id INTEGER PRIMARY KEY, name VARCHAR(20), grp INTEGER, {} INTEGER)",
            quote(e, "a b")
        ),
    )
    .await;
    let values: Vec<String> = (1..=25)
        .rev()
        .map(|i| format!("({i}, 'n{:02}', {}, {})", 26 - i, i % 3, 100 - i))
        .collect();
    run_ok(
        &c,
        &format!("INSERT INTO f1_pages VALUES {}", values.join(", ")),
    )
    .await;
    c
}

async fn cleanup(c: &SqlClient) {
    run(c, "DROP TABLE IF EXISTS f1_pages").await;
    c.close().await;
}

#[tokio::test]
async fn f1_table_page_paging_filter_sort_and_guards_on_every_engine() {
    it_only!();
    for t in all_targets().await {
        let c = fixture(&t).await;
        let name = t.name;

        // Paging follows the primary key and has_more is exact.
        let p1 = c.table_page(&request(None, &[], 0, 10)).await.unwrap();
        assert_eq!(ids(&p1), (1..=10).collect::<Vec<_>>(), "{name}");
        assert!(p1.has_more, "{name}");
        assert!(!p1.truncated);
        let names: Vec<&str> = p1.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["id", "name", "grp", "a b"], "{name}");
        let p2 = c.table_page(&request(None, &[], 10, 10)).await.unwrap();
        assert_eq!(ids(&p2), (11..=20).collect::<Vec<_>>(), "{name}");
        assert!(p2.has_more, "{name}");
        let p3 = c.table_page(&request(None, &[], 20, 10)).await.unwrap();
        assert_eq!(ids(&p3), (21..=25).collect::<Vec<_>>(), "{name}");
        assert!(!p3.has_more, "{name}");
        // Exactly one full last page: no phantom "more".
        let exact = c.table_page(&request(None, &[], 20, 5)).await.unwrap();
        assert_eq!(exact.rows.len(), 5);
        assert!(!exact.has_more, "{name}");
        // Past the end: empty, but the columns are still known.
        let past = c.table_page(&request(None, &[], 100, 10)).await.unwrap();
        assert!(past.rows.is_empty() && !past.has_more, "{name}");
        assert_eq!(past.columns.len(), 4, "{name}");

        // Filter (a trailing comment must not break the page) and sort.
        let f = c
            .table_page(&request(Some("grp = 1 -- only group one"), &[], 0, 100))
            .await
            .unwrap();
        assert_eq!(ids(&f), vec![1, 4, 7, 10, 13, 16, 19, 22, 25], "{name}");
        let s = c
            .table_page(&request(None, &[("name", false)], 0, 3))
            .await
            .unwrap();
        assert_eq!(
            ids(&s),
            vec![25, 24, 23],
            "{name}: name ascending is id descending"
        );
        let s2 = c
            .table_page(&request(None, &[("grp", false), ("id", true)], 0, 4))
            .await
            .unwrap();
        assert_eq!(ids(&s2), vec![24, 21, 18, 15], "{name}");
        let quoted = c
            .table_page(&request(None, &[("a b", true)], 0, 2))
            .await
            .unwrap();
        assert_eq!(ids(&quoted), vec![1, 2], "{name}: quoted column name");
        assert_eq!(p1.rows[0][1], json!("n25"), "{name}");

        // A statement terminator outside quotes and comments is refused; inside it is data.
        for bad in [
            "id = 1; DROP TABLE f1_pages",
            "id = 1;",
            "id = 1) OR (id = 2",
            "name = 'open",
        ] {
            let e = c
                .table_page(&request(Some(bad), &[], 0, 10))
                .await
                .expect_err(&format!("{name}: {bad}"));
            assert_eq!(app_error(e).code, "invalid", "{name}: {bad}");
        }
        let quoted_semicolon = c
            .table_page(&request(Some("name = 'a;b' OR id = 3"), &[], 0, 10))
            .await
            .unwrap();
        assert_eq!(ids(&quoted_semicolon), vec![3], "{name}");
        assert_eq!(
            ids(&c.table_page(&request(None, &[], 0, 1)).await.unwrap()),
            vec![1]
        );

        // The page does not depend on the editor connection: it works while a cursor is parked.
        let held = run_ok(&c, "SELECT * FROM f1_pages ORDER BY id").await;
        assert!(matches!(held[0], StatementResult::Rows { .. }));
        let during = c.table_page(&request(None, &[], 0, 5)).await.unwrap();
        assert_eq!(during.rows.len(), 5, "{name}");

        cleanup(&c).await;
    }
    read_only_connections_page_but_refuse_writing_filters().await;
}

/// Runs inside the main scenario: both share one table, so they must not run in parallel.
async fn read_only_connections_page_but_refuse_writing_filters() {
    for t in all_targets().await {
        let w = fixture(&t).await;
        let c = t.read_only().connect().await;
        let p = c
            .table_page(&request(Some("id <= 3"), &[], 0, 10))
            .await
            .unwrap();
        assert_eq!(ids(&p), vec![1, 2, 3], "{}", t.name);
        let e = c
            .table_page(&request(Some("id IN (SELECT 1 INTO f1_copy)"), &[], 0, 10))
            .await
            .expect_err(t.name);
        assert_eq!(app_error(e).code, "read_only", "{}", t.name);
        c.close().await;
        cleanup(&w).await;
    }
}

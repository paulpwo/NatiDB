//! Round 2 (R2-7): table_page converts and truncates row by row, so a page of huge values never
//! sits in memory in full. Kept alone in this file so the process RSS belongs to one test.

mod common_t3;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use natidb_core::model::*;

use common_t3::{run, run_ok, sqlite_target};

fn rss_kib() -> u64 {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .unwrap_or(0)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn r2_7_table_page_with_huge_values_truncates_and_stays_small() {
    let t = sqlite_target().await;
    let c = t.connect().await;
    run(&c, "DROP TABLE IF EXISTS r2_big").await;
    run_ok(
        &c,
        "CREATE TABLE r2_big (id INTEGER PRIMARY KEY, body TEXT)",
    )
    .await;
    // 150 rows of 1 MiB each (hex of a half-MiB zero blob).
    run_ok(
        &c,
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 150) \
         INSERT INTO r2_big SELECT i, hex(zeroblob(524288)) FROM n",
    )
    .await;

    let base = rss_kib();
    let peak = Arc::new(AtomicU64::new(base));
    let stop = Arc::new(AtomicBool::new(false));
    let sampler = {
        let (peak, stop) = (peak.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                peak.fetch_max(rss_kib(), Ordering::Relaxed);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        })
    };
    let page = c
        .table_page(&TablePageRequest {
            object: DbObjectRef {
                database: None,
                schema: None,
                name: "r2_big".into(),
            },
            filter: None,
            sort: Vec::new(),
            offset: 0,
            limit: 150,
        })
        .await
        .unwrap();
    stop.store(true, Ordering::Relaxed);
    sampler.join().unwrap();

    assert_eq!(page.rows.len(), 150);
    assert!(!page.has_more);
    assert!(page.truncated, "values above 64 KiB must be cut");
    for r in &page.rows {
        let body = r[1].as_str().unwrap();
        assert!(body.len() <= 64 * 1024, "cell kept {} bytes", body.len());
    }
    let grew_mib = (peak.load(Ordering::Relaxed).saturating_sub(base)) / 1024;
    assert!(
        grew_mib < 60,
        "RSS grew {grew_mib} MiB while paging 150 MiB of raw values"
    );
    c.close().await;
}

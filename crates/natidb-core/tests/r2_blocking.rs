//! Round 2 (R2-4): file I/O reached from async code (the connection store in the edit path,
//! Redis PEM files, the SSH private key) runs on the blocking pool. A FIFO makes the read block
//! until a writer shows up, so a blocked runtime thread shows as one long gap between ticks.
#![cfg(unix)]

mod common;
mod common_t3;
mod common_t7;

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use natidb_core::model::*;

use common::{mysql_config, test_core};

/// Replaces `path` by a FIFO whose writer arrives after `delay` and writes `content`.
fn slow_fifo(path: &Path, content: Vec<u8>, delay: Duration) {
    let _ = std::fs::remove_file(path);
    let ok = std::process::Command::new("mkfifo")
        .arg(path)
        .status()
        .unwrap()
        .success();
    assert!(ok, "mkfifo failed");
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        // Opening for write blocks until the reader opened its end.
        let _ = std::fs::write(&path, content);
    });
}

/// Longest gap (ms) between two 10 ms ticks while `work` runs.
async fn max_tick_gap_ms<F: std::future::Future>(work: F) -> (F::Output, u64) {
    let start = Instant::now();
    let gap = Arc::new(AtomicU64::new(0));
    let last_tick = Arc::new(AtomicU64::new(0));
    let (g, l) = (gap.clone(), last_tick.clone());
    let ticker = tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(10)).await;
            let now = start.elapsed().as_millis() as u64;
            g.fetch_max(now - l.load(Ordering::Relaxed), Ordering::Relaxed);
            l.store(now, Ordering::Relaxed);
        }
    });
    let out = work.await;
    // A runtime that never got to tick while `work` ran shows up as the time since the last tick.
    let tail = start.elapsed().as_millis() as u64 - last_tick.load(Ordering::Relaxed);
    ticker.abort();
    (out, gap.load(Ordering::Relaxed).max(tail))
}

#[tokio::test(flavor = "current_thread")]
async fn r2_4_prepare_edits_reads_the_store_off_the_runtime_thread() {
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let db = tmp.path().join("r2.db");
    std::fs::File::create(&db).unwrap();
    let mut c = mysql_config("r2");
    c.engine = Engine::Sqlite;
    c.sqlite_path = Some(db.to_string_lossy().to_string());
    c.host = String::new();
    c.port = 0;
    c.database = None;
    let saved = core
        .save_connection(c, SecretsInput::default())
        .await
        .unwrap();
    let info = core.connect(&saved.id).await.unwrap();

    let file = core.paths.connections_file();
    let original = std::fs::read(&file).unwrap();
    slow_fifo(&file, original, Duration::from_millis(800));
    let object = DbObjectRef {
        database: None,
        schema: None,
        name: "nothing".into(),
    };
    let (_, gap) =
        max_tick_gap_ms(core.preview_table_edits(&info.session_id, object, TableEdits::default()))
            .await;
    assert!(gap < 300, "the runtime thread was blocked for {gap} ms");
}

#[tokio::test(flavor = "current_thread")]
async fn r2_4_redis_pem_files_are_read_off_the_runtime_thread() {
    let tmp = tempfile::tempdir().unwrap();
    let ca = tmp.path().join("ca.pem");
    // The stall is much longer than the threshold: a PEM read on the runtime thread shows up as
    // >= 1500 ms, while unrelated one-off TLS setup on slow CI runners (seen at ~400 ms) does not fail.
    slow_fifo(
        &ca,
        b"not a certificate".to_vec(),
        Duration::from_millis(1500),
    );
    let mut cfg = common_t7::base("r2-redis", Engine::Redis, "127.0.0.1", 1);
    cfg.tls.mode = TlsMode::Require;
    cfg.tls.ca_cert_path = Some(ca.to_string_lossy().to_string());
    let ep = Endpoint {
        host: "127.0.0.1".into(),
        port: 1,
    };
    let (res, gap) = max_tick_gap_ms(natidb_core::redis::RedisClient::connect(
        &cfg,
        &ResolvedSecrets::default(),
        &ep,
    ))
    .await;
    assert!(res.is_err());
    assert!(gap < 1000, "the runtime thread was blocked for {gap} ms");
}

#[tokio::test(flavor = "current_thread")]
async fn r2_4_ssh_key_is_loaded_off_the_runtime_thread() {
    it_only!();
    let tmp = tempfile::tempdir().unwrap();
    let key = tmp.path().join("key");
    slow_fifo(&key, b"not a key".to_vec(), Duration::from_millis(1500));
    let ssh = SshConfig {
        host: "127.0.0.1".into(),
        port: common_t7::BASTION_PORT,
        username: "natidb".into(),
        auth: SshAuth::KeyFile {
            path: key.to_string_lossy().to_string(),
        },
    };
    let hosts = natidb_core::tunnel::KnownHosts::new(tmp.path().join("known_hosts.json"));
    let target = Endpoint {
        host: "redis".into(),
        port: 6379,
    };
    let (res, gap) = max_tick_gap_ms(natidb_core::tunnel::Tunnel::open_with_agent(
        &ssh,
        &ResolvedSecrets::default(),
        &target,
        &hosts,
        None,
    ))
    .await;
    assert!(res.is_err());
    assert!(gap < 300, "the runtime thread was blocked for {gap} ms");
}

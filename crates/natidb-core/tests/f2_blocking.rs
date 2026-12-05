//! JD-W4: keychain and store I/O must not block the async runtime threads.

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use natidb_core::error::CoreResult;
use natidb_core::model::{SecretsInput, SecretsPresence};
use natidb_core::secrets::{MemoryBackend, SecretBackend, SecretStore};

use common::{mysql_config, test_core};

/// Memory backend with an artificial delay on every call, like a locked keychain prompt.
struct Slow(MemoryBackend);

impl SecretBackend for Slow {
    fn get(&self, a: &str) -> CoreResult<Option<String>> {
        std::thread::sleep(Duration::from_millis(150));
        self.0.get(a)
    }
    fn set(&self, a: &str, v: &str) -> CoreResult<()> {
        std::thread::sleep(Duration::from_millis(150));
        self.0.set(a, v)
    }
    fn delete(&self, a: &str) -> CoreResult<()> {
        std::thread::sleep(Duration::from_millis(150));
        self.0.delete(a)
    }
}

/// Counts 10 ms ticks while `work` runs; a blocked runtime thread shows as few ticks.
async fn ticks_during<F: std::future::Future>(work: F) -> (F::Output, usize) {
    let ticks = Arc::new(AtomicUsize::new(0));
    let t = ticks.clone();
    let ticker = tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(10)).await;
            t.fetch_add(1, Ordering::Relaxed);
        }
    });
    let out = work.await;
    ticker.abort();
    (out, ticks.load(Ordering::Relaxed))
}

#[tokio::test(flavor = "current_thread")]
async fn slow_keychain_does_not_block_the_runtime() {
    let tmp = tempfile::tempdir().unwrap();
    let mut core = test_core(tmp.path());
    core.secrets = SecretStore::with_backend(Arc::new(Slow(MemoryBackend::default())));

    let saved = core
        .save_connection(
            mysql_config("slow"),
            SecretsInput {
                password: Some("pw".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let id = saved.id.clone();
    let (presence, ticks) = ticks_during(core.secrets_presence(&id)).await;
    assert_eq!(
        presence.unwrap(),
        SecretsPresence {
            password: true,
            ssh_password: false,
            ssh_key_passphrase: false
        }
    );
    // 3 reads x 150 ms = 450 ms: a free runtime ticks ~40 times, a blocked one 0-1.
    assert!(ticks >= 10, "runtime was blocked: only {ticks} ticks");

    let (_, ticks) = ticks_during(core.delete_connection(&id)).await;
    assert!(ticks >= 10, "delete blocked the runtime: {ticks} ticks");
}

#[tokio::test(flavor = "current_thread")]
async fn connect_still_resolves_secrets_and_store() {
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    // sqlite connect needs no server: proves store.get + secrets.resolve still work end to end.
    let db = tmp.path().join("f2.db");
    std::fs::File::create(&db).unwrap();
    let mut c = mysql_config("sq");
    c.engine = natidb_core::model::Engine::Sqlite;
    c.sqlite_path = Some(db.to_string_lossy().to_string());
    c.host = String::new();
    c.port = 0;
    c.database = None;
    let saved = core
        .save_connection(c, SecretsInput::default())
        .await
        .unwrap();
    let info = core.connect(&saved.id).await.unwrap();
    assert_eq!(info.connection_id, saved.id);
    core.disconnect(&info.session_id).await.unwrap();
}

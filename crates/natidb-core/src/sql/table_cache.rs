//! Per-session cache of what `prepare_edits` needs about a table (its `TableInfo` and, on MySQL,
//! its storage engine), so previewing and applying edits do not re-describe the table.
//!
//! The cache lives inside `SqlClient`, so it is dropped with the session. It is refreshed
//! whenever `describe_table` runs and cleared when an apply fails or a script runs anything but
//! plain reads (DDL changes what the cache describes). A generation counter bumps on every
//! invalidation, so a load that started before one never stores its (possibly stale) result.

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use crate::error::CoreResult;
use crate::model::{DbObjectRef, TableInfo};

struct Entry {
    info: TableInfo,
    /// `None` = not read yet; `Some(None)` = read, the server reported no engine.
    engine: Option<Option<String>>,
}

#[derive(Default)]
pub(crate) struct TableCache {
    entries: Mutex<HashMap<String, Entry>>,
    /// Bumped by every invalidation; see `store_if_current`.
    generation: AtomicU64,
    /// The connection's configured database: what a MySQL name without one resolves to.
    default_db: Option<String>,
}

impl TableCache {
    pub fn new(default_db: Option<String>) -> Self {
        Self {
            default_db,
            ..Self::default()
        }
    }

    /// A reference without a database is keyed by the configured one, so it never aliases
    /// another database's table of the same name.
    fn key(&self, o: &DbObjectRef) -> String {
        format!(
            "{}\u{1}{}\u{1}{}",
            o.database
                .as_deref()
                .or(self.default_db.as_deref())
                .unwrap_or(""),
            o.schema.as_deref().unwrap_or(""),
            o.name
        )
    }

    /// The current generation; take it before reading from the server.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Stores a fresh description unconditionally (production code uses `store_if_current`).
    #[cfg(test)]
    pub fn store(&self, object: &DbObjectRef, info: TableInfo) {
        self.entries
            .lock()
            .expect("table cache lock")
            .insert(self.key(object), Entry { info, engine: None });
    }

    /// Stores only when nothing was invalidated since `generation` was taken. Returns whether it did.
    pub fn store_if_current(&self, generation: u64, object: &DbObjectRef, info: TableInfo) -> bool {
        let mut map = self.entries.lock().expect("table cache lock");
        if self.generation() != generation {
            return false;
        }
        map.insert(self.key(object), Entry { info, engine: None });
        true
    }

    pub fn info(&self, object: &DbObjectRef) -> Option<TableInfo> {
        let map = self.entries.lock().expect("table cache lock");
        map.get(&self.key(object)).map(|e| e.info.clone())
    }

    pub fn invalidate(&self, object: &DbObjectRef) {
        let mut map = self.entries.lock().expect("table cache lock");
        self.generation.fetch_add(1, Ordering::SeqCst);
        map.remove(&self.key(object));
    }

    /// Forgets every table (a statement that is not a plain read may have changed any of them).
    pub fn clear(&self) {
        let mut map = self.entries.lock().expect("table cache lock");
        self.generation.fetch_add(1, Ordering::SeqCst);
        map.clear();
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.lock().expect("table cache lock").len()
    }

    /// The cached description, or `load` and remember it (unless an invalidation happened meanwhile).
    pub async fn info_or_load<F, Fut>(&self, object: &DbObjectRef, load: F) -> CoreResult<TableInfo>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = CoreResult<TableInfo>>,
    {
        if let Some(info) = self.info(object) {
            return Ok(info);
        }
        let generation = self.generation();
        let info = load().await?;
        self.store_if_current(generation, object, info.clone());
        Ok(info)
    }

    /// The cached storage engine, or `load` and remember it (only while the entry exists and
    /// nothing was invalidated during the load).
    pub async fn engine_or_load<F, Fut>(
        &self,
        object: &DbObjectRef,
        load: F,
    ) -> CoreResult<Option<String>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = CoreResult<Option<String>>>,
    {
        let cached = {
            let map = self.entries.lock().expect("table cache lock");
            map.get(&self.key(object)).and_then(|e| e.engine.clone())
        };
        if let Some(engine) = cached {
            return Ok(engine);
        }
        let generation = self.generation();
        let engine = load().await?;
        let mut map = self.entries.lock().expect("table cache lock");
        if self.generation() == generation {
            if let Some(e) = map.get_mut(&self.key(object)) {
                e.engine = Some(engine.clone());
            }
        }
        Ok(engine)
    }
}

/// Whether a statement only reads (SELECT, SHOW, EXPLAIN, DESCRIBE): anything else, DDL included,
/// may change what a cached table description says. An empty statement counts as not a read.
pub(crate) fn is_plain_read(sql: &str) -> bool {
    let mut rest = sql.trim_start();
    loop {
        if let Some(r) = rest.strip_prefix("--") {
            rest = r.split_once('\n').map_or("", |(_, tail)| tail).trim_start();
        } else if let Some(r) = rest.strip_prefix("/*") {
            rest = r.split_once("*/").map_or("", |(_, tail)| tail).trim_start();
        } else {
            break;
        }
    }
    let word: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_lowercase();
    matches!(
        word.as_str(),
        "select" | "show" | "explain" | "describe" | "desc"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::CoreError;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn obj(name: &str) -> DbObjectRef {
        DbObjectRef {
            database: Some("shop".into()),
            schema: None,
            name: name.into(),
        }
    }

    fn info(name: &str) -> TableInfo {
        TableInfo {
            object: obj(name),
            columns: vec![],
            indexes: vec![],
            row_estimate: None,
            ddl: None,
        }
    }

    #[tokio::test]
    async fn loads_once_then_serves_from_cache() {
        let cache = TableCache::default();
        let calls = AtomicUsize::new(0);
        for _ in 0..3 {
            let got = cache
                .info_or_load(&obj("a"), || async {
                    calls.fetch_add(1, Ordering::SeqCst);
                    Ok(info("a"))
                })
                .await
                .unwrap();
            assert_eq!(got.object.name, "a");
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn entries_are_per_object() {
        let cache = TableCache::default();
        cache.store(&obj("a"), info("a"));
        assert!(cache.info(&obj("a")).is_some());
        assert!(cache.info(&obj("b")).is_none());
        let other_db = DbObjectRef {
            database: Some("other".into()),
            ..obj("a")
        };
        assert!(cache.info(&other_db).is_none());
    }

    #[tokio::test]
    async fn a_failed_load_is_not_cached() {
        let cache = TableCache::default();
        let r = cache
            .info_or_load(&obj("a"), || async {
                Err(CoreError::Database("boom".into()))
            })
            .await;
        assert!(r.is_err());
        assert_eq!(cache.len(), 0);
    }

    #[tokio::test]
    async fn invalidate_forces_a_reload() {
        let cache = TableCache::default();
        cache.store(&obj("a"), info("a"));
        cache.invalidate(&obj("a"));
        let calls = AtomicUsize::new(0);
        cache
            .info_or_load(&obj("a"), || async {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok(info("a"))
            })
            .await
            .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn engine_is_cached_including_none_and_reset_by_a_refresh() {
        let cache = TableCache::default();
        cache.store(&obj("a"), info("a"));
        let calls = AtomicUsize::new(0);
        for _ in 0..2 {
            let e = cache
                .engine_or_load(&obj("a"), || async {
                    calls.fetch_add(1, Ordering::SeqCst);
                    Ok(Some("MyISAM".to_string()))
                })
                .await
                .unwrap();
            assert_eq!(e.as_deref(), Some("MyISAM"));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        // describe_table ran again: the engine is read again on the next use.
        cache.store(&obj("a"), info("a"));
        cache
            .engine_or_load(&obj("a"), || async {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok(None)
            })
            .await
            .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn clear_drops_every_entry() {
        let cache = TableCache::default();
        cache.store(&obj("a"), info("a"));
        cache.store(&obj("b"), info("b"));
        cache.clear();
        assert_eq!(cache.len(), 0);
    }

    #[tokio::test]
    async fn a_load_that_started_before_an_invalidate_does_not_store() {
        let cache = TableCache::default();
        let got = cache
            .info_or_load(&obj("a"), || async {
                // DDL ran while the description was being read.
                cache.clear();
                Ok(info("a"))
            })
            .await
            .unwrap();
        assert_eq!(got.object.name, "a");
        assert!(cache.info(&obj("a")).is_none());
        let before = cache.generation();
        cache.invalidate(&obj("zzz"));
        assert!(cache.generation() != before);
        assert!(!cache.store_if_current(before, &obj("a"), info("a")));
        assert!(cache.info(&obj("a")).is_none());
    }

    #[tokio::test]
    async fn an_engine_read_before_an_invalidate_is_not_stored() {
        let cache = TableCache::default();
        cache.store(&obj("a"), info("a"));
        cache
            .engine_or_load(&obj("a"), || async {
                cache.clear();
                cache.store(&obj("a"), info("a"));
                Ok(Some("MyISAM".to_string()))
            })
            .await
            .unwrap();
        let calls = AtomicUsize::new(0);
        cache
            .engine_or_load(&obj("a"), || async {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok(None)
            })
            .await
            .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_missing_database_is_keyed_by_the_configured_one() {
        let cache = TableCache::new(Some("one".into()));
        let bare = DbObjectRef {
            database: None,
            ..obj("a")
        };
        cache.store(&bare, info("a"));
        let one = DbObjectRef {
            database: Some("one".into()),
            ..obj("a")
        };
        let two = DbObjectRef {
            database: Some("two".into()),
            ..obj("a")
        };
        assert!(cache.info(&one).is_some());
        assert!(cache.info(&two).is_none());
    }

    #[test]
    fn only_plain_reads_keep_the_cache() {
        for sql in [
            "select 1",
            "  SELECT * from t",
            "-- note\nshow tables",
            "/* c */ explain select 1",
            "describe t",
            "DESC t",
        ] {
            assert!(is_plain_read(sql), "{sql}");
        }
        for sql in [
            "alter table t add c int",
            "DROP TABLE t",
            "create table t(a int)",
            "rename table a to b",
            "truncate t",
            "insert into t values (1)",
            "with x as (select 1) delete from t",
            "use other",
            "",
        ] {
            assert!(!is_plain_read(sql), "{sql}");
        }
    }
    mod client {
        use crate::model::DbObjectRef;
        use crate::model::{
            ConnectionConfig, Endpoint, Engine, ResolvedSecrets, TlsConfig, TlsMode,
        };
        use crate::sql::SqlClient;
        async fn sqlite_client(dir: &std::path::Path) -> SqlClient {
            // The driver opens an existing file; it does not create one.
            std::fs::File::create(dir.join("t.db")).unwrap();
            let cfg = ConnectionConfig {
                id: String::new(),
                name: "t".into(),
                engine: Engine::Sqlite,
                color: None,
                folder: None,
                host: String::new(),
                port: 0,
                database: None,
                username: None,
                sqlite_path: Some(dir.join("t.db").to_string_lossy().into_owned()),
                redis_db: None,
                ssh: None,
                tls: TlsConfig {
                    mode: TlsMode::Disable,
                    ca_cert_path: None,
                    client_cert_path: None,
                    client_key_path: None,
                },
                read_only: false,
                created_at: String::new(),
                updated_at: String::new(),
            };
            let ep = Endpoint {
                host: String::new(),
                port: 0,
            };
            SqlClient::connect(&cfg, &ResolvedSecrets::default(), &ep)
                .await
                .unwrap()
        }

        fn table() -> DbObjectRef {
            DbObjectRef {
                database: None,
                schema: None,
                name: "t".into(),
            }
        }

        #[tokio::test]
        async fn ddl_through_the_client_clears_the_table_cache_but_reads_do_not() {
            let dir = tempfile::tempdir().unwrap();
            let client = sqlite_client(dir.path()).await;
            client
                .execute("create table t(id integer primary key, a text)", 10, false)
                .await
                .unwrap();
            client.describe_table(table()).await.unwrap();
            assert!(client.table_cache.info(&table()).is_some());
            client.execute("select * from t", 10, false).await.unwrap();
            assert!(client.table_cache.info(&table()).is_some());
            client
                .execute("alter table t add column b text", 10, false)
                .await
                .unwrap();
            assert!(client.table_cache.info(&table()).is_none());
            let info = client.describe_table(table()).await.unwrap();
            assert!(info.columns.iter().any(|c| c.name == "b"));
        }
    }
}

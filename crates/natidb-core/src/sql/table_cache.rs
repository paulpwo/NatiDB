//! Per-session cache of what `prepare_edits` needs about a table (its `TableInfo` and, on MySQL,
//! its storage engine), so previewing and applying edits do not re-describe the table.
//!
//! The cache lives inside `SqlClient`, so it is dropped with the session. It is refreshed
//! whenever `describe_table` runs and invalidated when an apply fails.

use std::collections::HashMap;
use std::future::Future;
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
}

fn key(o: &DbObjectRef) -> String {
    format!(
        "{}\u{1}{}\u{1}{}",
        o.database.as_deref().unwrap_or(""),
        o.schema.as_deref().unwrap_or(""),
        o.name
    )
}

impl TableCache {
    /// Stores a fresh description; the engine is read again on next use.
    pub fn store(&self, object: &DbObjectRef, info: TableInfo) {
        self.entries
            .lock()
            .expect("table cache lock")
            .insert(key(object), Entry { info, engine: None });
    }

    pub fn info(&self, object: &DbObjectRef) -> Option<TableInfo> {
        let map = self.entries.lock().expect("table cache lock");
        map.get(&key(object)).map(|e| e.info.clone())
    }

    pub fn invalidate(&self, object: &DbObjectRef) {
        self.entries
            .lock()
            .expect("table cache lock")
            .remove(&key(object));
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.lock().expect("table cache lock").len()
    }

    /// The cached description, or `load` and remember it.
    pub async fn info_or_load<F, Fut>(&self, object: &DbObjectRef, load: F) -> CoreResult<TableInfo>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = CoreResult<TableInfo>>,
    {
        if let Some(info) = self.info(object) {
            return Ok(info);
        }
        let info = load().await?;
        self.store(object, info.clone());
        Ok(info)
    }

    /// The cached storage engine, or `load` and remember it (only while the entry exists).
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
            map.get(&key(object)).and_then(|e| e.engine.clone())
        };
        if let Some(engine) = cached {
            return Ok(engine);
        }
        let engine = load().await?;
        if let Some(e) = self
            .entries
            .lock()
            .expect("table cache lock")
            .get_mut(&key(object))
        {
            e.engine = Some(engine.clone());
        }
        Ok(engine)
    }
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
}

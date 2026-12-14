//! SQL engines (T3): sqlx MySQL/Postgres/SQLite behind one client, paged cursors, cancel, metadata.
//!
//! Connection model (DBeaver semantics): one dedicated editor connection per session, owned by a
//! task (see `driver`), plus a tiny separate pool (max 2) for the navigator so metadata never
//! waits for a running query.

mod context;
mod driver;
pub mod edit;
pub(crate) mod guard;
mod meta_rows;
mod mysql;
mod postgres;
pub mod split;
mod sqlite;
mod table_cache;
mod table_page;
pub mod value;

use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sqlx::{MySqlPool, PgPool, SqlitePool};
use tokio::sync::{mpsc, oneshot};

pub use self::guard::READ_ONLY_PREFIX;

use self::driver::{actor_main, Cmd, Reopen, SharedCursor};
use self::split::{split_statements, Dialect};
use crate::error::{AppError, CoreError, CoreResult};
use crate::model::{
    CompletionSchema, ConnectionConfig, DbObject, DbObjectRef, Endpoint, Engine, ObjectKind, Page,
    ResolvedSecrets, StatementResult, TableInfo, TablePage, TablePageRequest,
};
use crate::Core;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Metadata pool plus what cancel needs for each engine.
pub(crate) enum Meta {
    Mysql {
        pool: MySqlPool,
        /// Replaced when the editor connection is reopened.
        thread_id: Mutex<String>,
    },
    Postgres {
        pool: PgPool,
        /// Replaced when the editor connection is reopened.
        pid: AtomicI32,
        /// How long an abandoned cursor inside a transaction may be read to its end (ms).
        drain_limit_ms: AtomicU64,
    },
    Sqlite {
        pool: SqlitePool,
        handle: Arc<sqlite::InterruptHandle>,
    },
}

impl Meta {
    /// KILL QUERY / pg_cancel_backend / sqlite3_interrupt on the editor connection.
    async fn cancel(&self) -> CoreResult<()> {
        match self {
            Meta::Mysql { pool, thread_id } => {
                let id = thread_id.lock().expect("thread id lock").clone();
                mysql::cancel(pool, &id).await
            }
            Meta::Postgres { pool, pid, .. } => {
                postgres::cancel(pool, pid.load(Ordering::Relaxed)).await
            }
            Meta::Sqlite { handle, .. } => {
                handle.interrupt();
                Ok(())
            }
        }
    }

    /// Used before dropping a half-read stream so the server stops sending.
    async fn stop_streaming(&self) {
        if !matches!(self, Meta::Sqlite { .. }) {
            let _ = self.cancel().await;
        }
    }

    /// How long an abandoned cursor inside a transaction may be drained (Postgres only).
    fn tx_drain_limit(&self) -> Duration {
        match self {
            Meta::Postgres { drain_limit_ms, .. } => {
                Duration::from_millis(drain_limit_ms.load(Ordering::Relaxed))
            }
            _ => driver::TX_DRAIN_LIMIT,
        }
    }

    fn before_close(&self) {
        if let Meta::Sqlite { handle, .. } = self {
            handle.clear();
        }
    }

    async fn close_pool(&self) {
        match self {
            Meta::Mysql { pool, .. } => pool.close().await,
            Meta::Postgres { pool, .. } => pool.close().await,
            Meta::Sqlite { pool, .. } => pool.close().await,
        }
    }
}

/// One client per session: the editor task, the metadata pool and the open-cursor registry.
pub struct SqlClient {
    pub engine: Engine,
    version: String,
    default_db: Option<String>,
    read_only: bool,
    tx: mpsc::Sender<Cmd>,
    meta: Arc<Meta>,
    cursor: SharedCursor,
    /// What table edits need to know about a table; see `table_cache`.
    table_cache: table_cache::TableCache,
}

fn closed() -> CoreError {
    CoreError::Database("the connection is closed".into())
}

impl SqlClient {
    /// Seam used by `session::connect_engine`. `endpoint` is where to dial (tunnel or direct).
    pub async fn connect(
        config: &ConnectionConfig,
        secrets: &ResolvedSecrets,
        endpoint: &Endpoint,
    ) -> CoreResult<SqlClient> {
        let what = match config.engine {
            Engine::Sqlite => format!(
                "could not open {}",
                config.sqlite_path.as_deref().unwrap_or("")
            ),
            _ => format!("could not connect to {}:{}", endpoint.host, endpoint.port),
        };
        let attempt = tokio::time::timeout(CONNECT_TIMEOUT, Self::open(config, secrets, endpoint));
        match attempt.await {
            Ok(Ok(client)) => Ok(client),
            Ok(Err(CoreError::Invalid(m))) => Err(CoreError::Invalid(m)),
            Ok(Err(e)) => Err(CoreError::Database(format!("{what}: {}", strip_prefix(&e)))),
            Err(_) => Err(CoreError::Database(format!("{what}: timed out after 10 s"))),
        }
    }

    async fn open(
        config: &ConnectionConfig,
        secrets: &ResolvedSecrets,
        ep: &Endpoint,
    ) -> CoreResult<SqlClient> {
        let (tx, rx) = mpsc::channel(8);
        let cursor: SharedCursor = Arc::new(Mutex::new(None));
        let default_db = config.database.clone().filter(|d| !d.is_empty());
        let (meta, version) = match config.engine {
            Engine::Mysql | Engine::Mariadb => {
                let opts = mysql::options(config, secrets, ep);
                let read_only = config.read_only;
                let (conn, pool, thread_id, version) =
                    mysql::connect(opts.clone(), read_only).await?;
                let meta = Arc::new(Meta::Mysql {
                    pool,
                    thread_id: Mutex::new(thread_id),
                });
                let reopen: Reopen<sqlx::MySql> = {
                    let meta = meta.clone();
                    Box::new(move || {
                        let (opts, meta) = (opts.clone(), meta.clone());
                        Box::pin(async move {
                            let (conn, id) = mysql::open_editor(&opts, read_only).await?;
                            if let Meta::Mysql { thread_id, .. } = meta.as_ref() {
                                *thread_id.lock().expect("thread id lock") = id;
                            }
                            Ok(conn)
                        })
                    })
                };
                tokio::spawn(actor_main::<sqlx::MySql>(
                    conn,
                    rx,
                    meta.clone(),
                    cursor.clone(),
                    Some(reopen),
                ));
                (meta, version)
            }
            Engine::Postgres => {
                let opts = postgres::options(config, secrets, ep, config.read_only);
                let (conn, pool, pid, version) = postgres::connect(opts.clone()).await?;
                let meta = Arc::new(Meta::Postgres {
                    pool,
                    pid: AtomicI32::new(pid),
                    drain_limit_ms: AtomicU64::new(driver::TX_DRAIN_LIMIT.as_millis() as u64),
                });
                let reopen: Reopen<sqlx::Postgres> = {
                    let meta = meta.clone();
                    Box::new(move || {
                        let (opts, meta) = (opts.clone(), meta.clone());
                        Box::pin(async move {
                            let (conn, pid) = postgres::open_editor(&opts).await?;
                            if let Meta::Postgres { pid: slot, .. } = meta.as_ref() {
                                slot.store(pid, Ordering::Relaxed);
                            }
                            Ok(conn)
                        })
                    })
                };
                tokio::spawn(actor_main::<sqlx::Postgres>(
                    conn,
                    rx,
                    meta.clone(),
                    cursor.clone(),
                    Some(reopen),
                ));
                (meta, version)
            }
            Engine::Sqlite => {
                let opts = sqlite::options(config)?;
                let (conn, pool, handle, version) = sqlite::connect(opts).await?;
                let meta = Arc::new(Meta::Sqlite { pool, handle });
                tokio::spawn(actor_main::<sqlx::Sqlite>(
                    conn,
                    rx,
                    meta.clone(),
                    cursor.clone(),
                    None,
                ));
                (meta, version)
            }
            Engine::Redis => return Err(CoreError::Invalid("Redis is not a SQL engine".into())),
        };
        Ok(SqlClient {
            engine: config.engine,
            version,
            default_db: default_db.clone(),
            read_only: config.read_only,
            tx,
            meta,
            cursor,
            table_cache: table_cache::TableCache::new(default_db),
        })
    }

    pub fn server_version(&self) -> &str {
        &self.version
    }

    /// Test knob: how long a Postgres cursor abandoned inside a transaction is drained before
    /// the server is told to cancel it (default 10 s). No effect on other engines.
    #[doc(hidden)]
    pub fn set_tx_drain_limit(&self, limit: Duration) {
        if let Meta::Postgres { drain_limit_ms, .. } = self.meta.as_ref() {
            drain_limit_ms.store(limit.as_millis() as u64, Ordering::Relaxed);
        }
    }

    /// Whether this client holds the open cursor `query_id`.
    pub fn owns_query(&self, query_id: &str) -> bool {
        self.cursor.lock().expect("cursor lock").as_deref() == Some(query_id)
    }

    fn dialect(&self) -> Dialect {
        match self.engine {
            Engine::Postgres => Dialect::Postgres,
            Engine::Sqlite => Dialect::Sqlite,
            _ => Dialect::Mysql,
        }
    }

    /// Splits `sql` into statements and runs them in order on the editor connection.
    /// A read-only connection first checks every statement against the allow-list, so a script
    /// that tries to switch the server-side setting off never runs any of its statements.
    pub async fn execute(
        &self,
        sql: &str,
        page_size: u32,
        continue_on_error: bool,
    ) -> CoreResult<Vec<StatementResult>> {
        self.execute_in(sql, page_size, continue_on_error, None)
            .await
    }

    /// Like `execute`, in `database` (MySQL/MariaDB database, Postgres schema). The editor
    /// connection is switched first when its current context differs; SQLite ignores it.
    pub async fn execute_in(
        &self,
        sql: &str,
        page_size: u32,
        continue_on_error: bool,
        database: Option<&str>,
    ) -> CoreResult<Vec<StatementResult>> {
        if self.read_only {
            let texts: Vec<String> = split_statements(sql, self.dialect())
                .into_iter()
                .map(|s| s.text)
                .collect();
            // Refused before anything runs, as one failed statement (like any server error).
            if let Err((sql, message)) = guard::check_read_only(&texts, self.dialect()) {
                return Ok(vec![StatementResult::Error { sql, message }]);
            }
        }
        // Anything but plain reads may be DDL: what the table cache describes can now be stale.
        // Cleared before and after, so a description read while the script ran is not kept either.
        let mutates = split_statements(sql, self.dialect())
            .iter()
            .any(|s| !table_cache::is_plain_read(&s.text));
        if mutates {
            self.table_cache.clear();
        }
        let (reply, rx) = oneshot::channel();
        let cmd = Cmd::Execute {
            sql: sql.to_string(),
            page_size,
            continue_on_error,
            database: database.map(str::to_string),
            default_db: self.default_db.clone(),
            reply,
        };
        self.tx.send(cmd).await.map_err(|_| closed())?;
        let results = rx.await.map_err(|_| closed())?;
        if mutates {
            self.table_cache.clear();
        }
        results
    }

    pub async fn fetch_page(&self, query_id: &str, page_size: u32) -> CoreResult<Page> {
        let (reply, rx) = oneshot::channel();
        let cmd = Cmd::Fetch {
            query_id: query_id.to_string(),
            page_size,
            reply,
        };
        self.tx.send(cmd).await.map_err(|_| closed())?;
        rx.await.map_err(|_| closed())?
    }

    pub async fn close_query(&self, query_id: &str) -> CoreResult<()> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Cmd::Close {
                query_id: query_id.to_string(),
                reply,
            })
            .await
            .map_err(|_| closed())?;
        rx.await.map_err(|_| closed())?
    }

    /// Cancels the running statement without going through the editor queue.
    pub async fn cancel(&self) -> CoreResult<()> {
        self.meta.cancel().await
    }

    pub async fn list_objects(
        &self,
        parent: Option<DbObjectRef>,
        kind_filter: Option<ObjectKind>,
    ) -> CoreResult<Vec<DbObject>> {
        match self.meta.as_ref() {
            Meta::Mysql { pool, .. } => mysql::list_objects(pool, parent, kind_filter).await,
            Meta::Postgres { pool, .. } => postgres::list_objects(pool, parent, kind_filter).await,
            Meta::Sqlite { pool, .. } => sqlite::list_objects(pool, parent, kind_filter).await,
        }
    }

    /// Reads the table from the server and refreshes the edit cache with the result.
    pub async fn describe_table(&self, object: DbObjectRef) -> CoreResult<TableInfo> {
        let generation = self.table_cache.generation();
        let info = self.describe_table_uncached(object.clone()).await?;
        self.table_cache
            .store_if_current(generation, &object, info.clone());
        Ok(info)
    }

    async fn describe_table_uncached(&self, object: DbObjectRef) -> CoreResult<TableInfo> {
        match self.meta.as_ref() {
            Meta::Mysql { pool, .. } => {
                let mariadb = self.engine == Engine::Mariadb || self.version.contains("MariaDB");
                mysql::describe_table(pool, object, self.default_db.as_deref(), mariadb).await
            }
            Meta::Postgres { pool, .. } => postgres::describe_table(pool, object).await,
            Meta::Sqlite { pool, .. } => sqlite::describe_table(pool, object).await,
        }
    }

    pub async fn completion_schema(
        &self,
        database: Option<String>,
    ) -> CoreResult<CompletionSchema> {
        match self.meta.as_ref() {
            Meta::Mysql { pool, .. } => {
                mysql::completion_schema(pool, database, self.default_db.as_deref()).await
            }
            Meta::Postgres { pool, .. } => postgres::completion_schema(pool, database).await,
            Meta::Sqlite { pool, .. } => sqlite::completion_schema(pool).await,
        }
    }

    /// Closes the editor connection and the metadata pool.
    pub async fn close(&self) {
        let (reply, rx) = oneshot::channel();
        if self.tx.send(Cmd::Shutdown { reply }).await.is_ok() {
            let _ = tokio::time::timeout(Duration::from_secs(2), rx).await;
        }
        self.meta.close_pool().await;
    }
}

/// The `read_only` error for a script a read-only connection refused to run (see
/// `SqlClient::execute`), so the UI can tell a guard refusal from a server error.
pub fn read_only_refusal(results: &[StatementResult]) -> Option<AppError> {
    results.iter().find_map(|r| match r {
        StatementResult::Error { message, .. } if message.starts_with(READ_ONLY_PREFIX) => {
            Some(AppError {
                code: "read_only".into(),
                message: message.clone(),
            })
        }
        _ => None,
    })
}

/// Maps a core error to the error the UI sees; read-only refusals get their own code.
pub fn app_error(e: CoreError) -> AppError {
    match e {
        CoreError::Invalid(m) if m.starts_with(READ_ONLY_PREFIX) => AppError {
            code: "read_only".into(),
            message: m,
        },
        other => AppError::from(other),
    }
}

/// Drops the "database error: " label so the message reads as one sentence.
fn strip_prefix(e: &CoreError) -> String {
    match e {
        CoreError::Database(m) => m.clone(),
        other => other.to_string(),
    }
}

impl Core {
    /// Splits a script into statements and runs them; stops at the first error unless asked not to.
    pub async fn execute(
        &self,
        session_id: &str,
        sql: &str,
        page_size: u32,
        continue_on_error: bool,
    ) -> CoreResult<Vec<StatementResult>> {
        self.execute_in(session_id, sql, page_size, continue_on_error, None)
            .await
    }

    /// `execute` in a database (MySQL/MariaDB) or schema (Postgres); see `SqlClient::execute_in`.
    pub async fn execute_in(
        &self,
        session_id: &str,
        sql: &str,
        page_size: u32,
        continue_on_error: bool,
        database: Option<String>,
    ) -> CoreResult<Vec<StatementResult>> {
        let client = self.sessions.sql(session_id)?;
        let connection_id = self
            .sessions
            .list()
            .into_iter()
            .find(|s| s.session_id == session_id)
            .map(|s| s.connection_id);
        let results = client
            .execute_in(sql, page_size, continue_on_error, database.as_deref())
            .await?;
        if let Some(id) = connection_id {
            // A leading result without SQL is the "connection was reopened" notice.
            let real = match results.first() {
                Some(StatementResult::Error { sql, .. }) if sql.is_empty() => &results[1..],
                _ => &results[..],
            };
            self.record_history(id, real);
        }
        Ok(results)
    }

    /// One LIMIT/OFFSET page of a table on the metadata pool (see `table_page`).
    pub async fn table_page(
        &self,
        session_id: &str,
        request: TablePageRequest,
    ) -> CoreResult<TablePage> {
        self.sessions.sql(session_id)?.table_page(&request).await
    }

    /// Row count of a table (optionally filtered) on the metadata pool; see `table_count`.
    pub async fn table_count(
        &self,
        session_id: &str,
        object: DbObjectRef,
        filter: Option<String>,
    ) -> CoreResult<u64> {
        self.sessions
            .sql(session_id)?
            .table_count(&object, filter.as_deref())
            .await
    }

    pub async fn fetch_page(&self, query_id: &str, page_size: u32) -> CoreResult<Page> {
        self.sessions
            .sql_for_query(query_id)?
            .fetch_page(query_id, page_size)
            .await
    }

    pub async fn close_query(&self, query_id: &str) -> CoreResult<()> {
        self.sessions
            .sql_for_query(query_id)?
            .close_query(query_id)
            .await
    }

    /// KILL QUERY / pg_cancel_backend / sqlite interrupt.
    pub async fn cancel(&self, session_id: &str) -> CoreResult<()> {
        self.sessions.sql(session_id)?.cancel().await
    }

    pub async fn list_objects(
        &self,
        session_id: &str,
        parent: Option<DbObjectRef>,
        kind_filter: Option<ObjectKind>,
    ) -> CoreResult<Vec<DbObject>> {
        self.sessions
            .sql(session_id)?
            .list_objects(parent, kind_filter)
            .await
    }

    pub async fn describe_table(
        &self,
        session_id: &str,
        object: DbObjectRef,
    ) -> CoreResult<TableInfo> {
        self.sessions.sql(session_id)?.describe_table(object).await
    }

    pub async fn completion_schema(
        &self,
        session_id: &str,
        database: Option<String>,
    ) -> CoreResult<CompletionSchema> {
        self.sessions
            .sql(session_id)?
            .completion_schema(database)
            .await
    }
}

//! The editor connection: one task owns the dedicated connection, so SET, USE, temp tables and
//! transactions persist across executions. The open result cursor lives in that task too, fed
//! by the driver's stream, so a result is never buffered beyond the page being returned.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::future::BoxFuture;
use futures::stream::BoxStream;
use futures::TryStreamExt;
use sqlx::{Column as _, Database, Either, Executor, Row, SqlSafeStr, Statement, TypeInfo};
use tokio::sync::{mpsc, oneshot};

use super::context::{is_tx_exit, may_change_context, reset_statement, switch_statement};
use super::guard::{tx_effect, TxEffect};
use super::split::{split_statements, Dialect};
use super::value::{CellKind, MAX_CELL_BYTES};
use super::Meta;
use crate::error::{CoreError, CoreResult};
use crate::model::{Cell, Column, Page, StatementResult};

/// What each engine adds to the shared driver code.
pub(crate) trait SqlDb: Database {
    const DIALECT: Dialect;
    /// Postgres: an error or a cancel inside an explicit transaction aborts the whole transaction.
    const TX_ABORTS_ON_ERROR: bool;
    fn rows_affected(result: &Self::QueryResult) -> u64;
    fn classify(type_name: &str) -> CellKind;
    /// Converts one column of a row; returns the cell and whether it was truncated.
    fn cell(row: &Self::Row, idx: usize, kind: CellKind) -> Result<(Cell, bool), sqlx::Error>;
}

pub(crate) fn db_err(e: impl std::fmt::Display) -> CoreError {
    CoreError::Database(e.to_string())
}

pub(crate) type SharedCursor = Arc<Mutex<Option<String>>>;

/// Opens a fresh editor connection (and re-registers its cancel id), used after the old one died.
pub(crate) type Reopen<DB> =
    Box<dyn Fn() -> BoxFuture<'static, CoreResult<<DB as Database>::Connection>> + Send + Sync>;

/// How long the editor connection may sit idle before it is pinged ahead of the next statement.
const PING_AFTER_IDLE: Duration = Duration::from_secs(2);

/// Longest an abandoned Postgres cursor inside a transaction is read to its end before the
/// server is told to cancel it (which aborts the transaction).
pub(crate) const TX_DRAIN_LIMIT: Duration = Duration::from_secs(10);

const TX_ABORT_NOTICE: &str = "The open transaction was aborted: the result of the previous \
query was too large to read to its end in time, so the server was told to cancel it. The changes \
made in that transaction were not saved; run ROLLBACK and repeat them.";

const RESET_NOTICE: &str = "The connection to the server was lost and has been reopened. \
Session state (variables, temp tables, open transaction) was reset.";

/// What the editor task knows about its connection between commands.
struct ConnState {
    /// An explicit transaction (BEGIN / START TRANSACTION) is open.
    in_tx: bool,
    /// The last I/O failure says the connection is gone; reopen it before the next statement.
    dead: bool,
    last_used: Instant,
    /// Set when an abandoned cursor had to be cancelled inside a Postgres transaction; reported
    /// at the head of the next execution so the lost work is never silent.
    abort_notice: Option<String>,
    /// Database (MySQL/MariaDB) or schema (Postgres) the last run pointed the connection at;
    /// None when unknown, so the next bound run sends the switch again.
    database: Option<String>,
    /// The remembered context was set inside the open transaction, so a ROLLBACK undoes it.
    ctx_in_tx: bool,
    /// Postgres: the open transaction hit an error and only ROLLBACK/ABORT/COMMIT can run.
    tx_aborted: bool,
}

impl ConnState {
    fn new() -> Self {
        ConnState {
            in_tx: false,
            dead: false,
            last_used: Instant::now(),
            abort_notice: None,
            database: None,
            ctx_in_tx: false,
            tx_aborted: false,
        }
    }
}

/// Errors after which the connection itself is unusable (as opposed to a failed statement).
fn is_dead(e: &sqlx::Error) -> bool {
    match e {
        sqlx::Error::Io(_)
        | sqlx::Error::Tls(_)
        | sqlx::Error::Protocol(_)
        | sqlx::Error::PoolClosed
        | sqlx::Error::WorkerCrashed => true,
        sqlx::Error::Database(d) => d.code().is_some_and(|c| {
            // Postgres: connection exceptions and admin shutdown/crash; MySQL: killed / gone away.
            c.starts_with("08")
                || matches!(
                    &*c,
                    "57P01" | "57P02" | "57P03" | "1927" | "2006" | "2013" | "1053"
                )
        }),
        _ => false,
    }
}

pub(crate) enum Cmd {
    Execute {
        sql: String,
        page_size: u32,
        continue_on_error: bool,
        /// Database or schema to run in; switched on the editor connection when it differs.
        database: Option<String>,
        /// The connection's configured database, where an unbound script returns to (MySQL).
        default_db: Option<String>,
        reply: oneshot::Sender<CoreResult<Vec<StatementResult>>>,
    },
    Fetch {
        query_id: String,
        page_size: u32,
        reply: oneshot::Sender<CoreResult<Page>>,
    },
    Close {
        query_id: String,
        reply: oneshot::Sender<CoreResult<()>>,
    },
    Shutdown {
        reply: oneshot::Sender<()>,
    },
}

enum Pulled<DB: SqlDb> {
    Row(DB::Row),
    End(u64),
}

type RowStream<'c, DB> = BoxStream<
    'c,
    Result<Either<<DB as Database>::QueryResult, <DB as Database>::Row>, sqlx::Error>,
>;

/// A live statement stream plus the one row of look-ahead that makes `done` exact.
struct Cursor<'c, DB: SqlDb> {
    stream: RowStream<'c, DB>,
    kinds: Vec<CellKind>,
    peeked: Option<DB::Row>,
    exhausted: bool,
    query_id: String,
}

impl<'c, DB: SqlDb> Cursor<'c, DB> {
    fn new(stream: RowStream<'c, DB>) -> Self {
        Cursor {
            stream,
            kinds: Vec::new(),
            peeked: None,
            exhausted: false,
            query_id: uuid::Uuid::new_v4().to_string(),
        }
    }

    async fn pull(&mut self) -> Result<Pulled<DB>, sqlx::Error> {
        match self.stream.try_next().await {
            Ok(Some(Either::Right(row))) => Ok(Pulled::Row(row)),
            Ok(Some(Either::Left(result))) => {
                self.exhausted = true;
                // Dropping a stream before it yields None leaves some drivers waiting for the
                // statement's tail, which would block the next statement: run it to the end.
                while let Ok(Some(_)) = self.stream.try_next().await {}
                Ok(Pulled::End(DB::rows_affected(&result)))
            }
            Ok(None) => {
                self.exhausted = true;
                Ok(Pulled::End(0))
            }
            Err(e) => {
                self.exhausted = true;
                Err(e)
            }
        }
    }

    /// Reads up to `n` rows, then peeks one more so `done` is true on the real last page.
    async fn next_page(&mut self, n: usize) -> Result<Page, sqlx::Error> {
        let mut rows = Vec::with_capacity(n.min(1024));
        let mut truncated = false;
        while rows.len() < n {
            let row = match self.peeked.take() {
                Some(r) => r,
                None if self.exhausted => break,
                None => match self.pull().await? {
                    Pulled::Row(r) => r,
                    Pulled::End(_) => break,
                },
            };
            let mut cells = Vec::with_capacity(self.kinds.len());
            for (idx, kind) in self.kinds.iter().enumerate() {
                let (cell, cut) = DB::cell(&row, idx, *kind)?;
                truncated |= cut;
                cells.push(cell);
            }
            rows.push(cells);
        }
        if !self.exhausted && self.peeked.is_none() {
            if let Pulled::Row(r) = self.pull().await? {
                self.peeked = Some(r);
            }
        }
        Ok(Page {
            rows,
            done: self.exhausted && self.peeked.is_none(),
            truncated,
        })
    }
}

enum Opened<'c, DB: SqlDb> {
    Failed {
        message: String,
        dead: bool,
    },
    /// Finished without rows; whether it was a row-returning statement is still unknown.
    Empty {
        affected: u64,
    },
    Rows {
        columns: Vec<Column>,
        first_page: Page,
        cursor: Cursor<'c, DB>,
    },
}

/// Starts a statement and reads its first page.
async fn open_statement<'c, DB>(
    conn: &'c mut DB::Connection,
    sql: &str,
    page: usize,
) -> Opened<'c, DB>
where
    DB: SqlDb,
    for<'e> &'e mut DB::Connection: Executor<'e, Database = DB>,
{
    let stream = sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string())).fetch_many(conn);
    let mut cursor = Cursor::<DB>::new(stream);
    let first = match cursor.pull().await {
        Err(e) => return failed(e),
        Ok(Pulled::End(affected)) => return Opened::Empty { affected },
        Ok(Pulled::Row(row)) => row,
    };
    let columns = columns_of::<DB>(&first);
    cursor.kinds = columns.iter().map(|c| DB::classify(&c.type_name)).collect();
    cursor.peeked = Some(first);
    match cursor.next_page(page).await {
        Ok(first_page) => Opened::Rows {
            columns,
            first_page,
            cursor,
        },
        Err(e) => failed(e),
    }
}

fn failed<'c, DB: SqlDb>(e: sqlx::Error) -> Opened<'c, DB> {
    Opened::Failed {
        dead: is_dead(&e),
        message: e.to_string(),
    }
}

/// Column names and type names of a result row.
pub(crate) fn columns_of<DB: SqlDb>(row: &DB::Row) -> Vec<Column> {
    row.columns()
        .iter()
        .map(|c| Column {
            name: c.name().to_string(),
            type_name: c.type_info().name().to_string(),
        })
        .collect()
}

/// Column list of a statement that returned no rows, to tell an empty SELECT from an UPDATE.
pub(crate) async fn describe_columns<DB>(
    conn: &mut DB::Connection,
    sql: &str,
) -> Option<Vec<Column>>
where
    DB: SqlDb,
    for<'e> &'e mut DB::Connection: Executor<'e, Database = DB>,
{
    let stmt = (&mut *conn)
        .prepare(sqlx::AssertSqlSafe(sql.to_string()).into_sql_str())
        .await
        .ok()?;
    let cols = stmt.columns();
    if cols.is_empty() {
        return None;
    }
    Some(
        cols.iter()
            .map(|c| Column {
                name: c.name().to_string(),
                type_name: c.type_info().name().to_string(),
            })
            .collect(),
    )
}

/// Runs a one-value query on the editor connection (used at connect time).
pub(crate) async fn scalar<DB>(conn: &mut DB::Connection, sql: &str) -> CoreResult<String>
where
    DB: SqlDb,
    for<'e> &'e mut DB::Connection: Executor<'e, Database = DB>,
{
    let row = sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string()))
        .fetch_one(&mut *conn)
        .await
        .map_err(db_err)?;
    let (cell, _) = DB::cell(&row, 0, CellKind::Text).map_err(db_err)?;
    Ok(match cell {
        Cell::String(s) => s,
        other => other.to_string(),
    })
}

/// Stops a cursor that still has rows on the wire. The server is told to stop first, otherwise
/// the next statement would first have to drain the whole remaining result.
///
/// After the kill the stream is read to its end (the server answers with the "interrupted"
/// error). Dropping it earlier leaves that error on the wire, and it would surface as the
/// failure of the next statement on this connection.
///
/// Exception: on Postgres a cancel inside an explicit transaction aborts the transaction, and a
/// later COMMIT would silently roll back the user's work. There the remaining rows are read and
/// discarded instead, for at most `Meta::tx_drain_limit`. A result that is still not finished by
/// then is cancelled after all and the abort is reported through `st.abort_notice`.
async fn abandon<DB: SqlDb>(mut cursor: Cursor<'_, DB>, meta: &Meta, st: &mut ConnState) {
    if !cursor.exhausted {
        if DB::TX_ABORTS_ON_ERROR && st.in_tx {
            let drain = async { while let Ok(Some(_)) = cursor.stream.try_next().await {} };
            if tokio::time::timeout(meta.tx_drain_limit(), drain)
                .await
                .is_err()
            {
                meta.stop_streaming().await;
                let drain = async { while let Ok(Some(_)) = cursor.stream.try_next().await {} };
                let _ = tokio::time::timeout(Duration::from_secs(5), drain).await;
                st.abort_notice = Some(TX_ABORT_NOTICE.to_string());
            }
        } else {
            meta.stop_streaming().await;
            if !matches!(meta, Meta::Sqlite { .. }) {
                let drain = async { while let Ok(Some(_)) = cursor.stream.try_next().await {} };
                let _ = tokio::time::timeout(Duration::from_secs(5), drain).await;
            }
        }
    }
    drop(cursor);
}

pub(crate) async fn actor_main<DB>(
    mut conn: DB::Connection,
    mut rx: mpsc::Receiver<Cmd>,
    meta: Arc<Meta>,
    shared: SharedCursor,
    reopen: Option<Reopen<DB>>,
) where
    DB: SqlDb,
    DB::Connection: sqlx::Connection,
    for<'e> &'e mut DB::Connection: Executor<'e, Database = DB>,
{
    let mut pending: Option<Cmd> = None;
    let mut st = ConnState::new();
    loop {
        let cmd = match pending.take() {
            Some(c) => c,
            None => match rx.recv().await {
                Some(c) => c,
                None => break,
            },
        };
        match cmd {
            Cmd::Execute {
                sql,
                page_size,
                continue_on_error,
                database,
                default_db,
                reply,
            } => {
                let mut notice = None;
                let aborted = st.abort_notice.take();
                if let Some(reopen) = &reopen {
                    let stale = st.dead
                        || (st.last_used.elapsed() > PING_AFTER_IDLE
                            && sqlx::Connection::ping(&mut conn).await.is_err());
                    if stale {
                        match reopen().await {
                            Ok(fresh) => {
                                let old = std::mem::replace(&mut conn, fresh);
                                let _ = tokio::time::timeout(
                                    Duration::from_secs(1),
                                    sqlx::Connection::close(old),
                                )
                                .await;
                                st = ConnState::new();
                                notice = Some(RESET_NOTICE.to_string());
                            }
                            Err(e) => {
                                st.dead = true;
                                let _ = reply.send(Err(e));
                                continue;
                            }
                        }
                    }
                }
                if let Some(a) = aborted {
                    notice = Some(match notice {
                        Some(reset) => format!("{reset}\n{a}"),
                        None => a,
                    });
                }
                pending = run_script::<DB>(
                    &mut conn,
                    &mut rx,
                    &meta,
                    &shared,
                    &mut st,
                    &sql,
                    page_size,
                    continue_on_error,
                    database.as_deref(),
                    default_db.as_deref(),
                    notice,
                    reply,
                )
                .await;
                st.last_used = Instant::now();
            }
            Cmd::Fetch {
                query_id, reply, ..
            } => {
                let _ = reply.send(Err(CoreError::NotFound(format!("query {query_id}"))));
            }
            Cmd::Close { reply, .. } => {
                let _ = reply.send(Ok(()));
            }
            Cmd::Shutdown { reply } => {
                meta.before_close();
                let _ = sqlx::Connection::close(conn).await;
                let _ = reply.send(());
                return;
            }
        }
    }
    meta.before_close();
}

/// Moves the editor connection to the script's database (or back to the default for a script
/// bound to none) when it differs from what the last run set. Internal: not user SQL, so the
/// read-only guard never sees it. USE and SET neither commit nor cancel a transaction. On
/// failure returns the switch statement and the error.
async fn apply_context<DB>(
    conn: &mut DB::Connection,
    st: &mut ConnState,
    database: Option<&str>,
    default_db: Option<&str>,
) -> Result<(), (String, sqlx::Error)>
where
    DB: SqlDb,
    for<'e> &'e mut DB::Connection: Executor<'e, Database = DB>,
{
    let plan = match database.filter(|d| !d.is_empty()) {
        Some(_) => switch_statement(DB::DIALECT, st.database.as_deref(), database)
            .map(|stmt| (stmt, database.map(str::to_string))),
        None => reset_statement(DB::DIALECT, st.database.as_deref(), default_db),
    };
    let Some((stmt, remembered)) = plan else {
        return Ok(());
    };
    match sqlx::raw_sql(sqlx::AssertSqlSafe(stmt.clone()))
        .execute(&mut *conn)
        .await
    {
        Ok(_) => {
            st.database = remembered;
            st.ctx_in_tx = DB::TX_ABORTS_ON_ERROR && st.in_tx;
            Ok(())
        }
        Err(e) => {
            if is_dead(&e) {
                st.dead = true;
            }
            Err((stmt, e))
        }
    }
}

/// Runs the statements of a script in order. The last row-returning statement keeps its cursor
/// open; the caller's reply is sent before the task starts serving page requests.
/// Returns a command received while a cursor was open, to be handled next.
#[allow(clippy::too_many_arguments)]
async fn run_script<DB>(
    conn: &mut DB::Connection,
    rx: &mut mpsc::Receiver<Cmd>,
    meta: &Meta,
    shared: &SharedCursor,
    st_conn: &mut ConnState,
    sql: &str,
    page_size: u32,
    continue_on_error: bool,
    database: Option<&str>,
    default_db: Option<&str>,
    notice: Option<String>,
    reply: oneshot::Sender<CoreResult<Vec<StatementResult>>>,
) -> Option<Cmd>
where
    DB: SqlDb,
    for<'e> &'e mut DB::Connection: Executor<'e, Database = DB>,
{
    *shared.lock().expect("cursor lock") = None;
    let statements = split_statements(sql, DB::DIALECT);
    let page = page_size.max(1) as usize;
    let last = statements.len().saturating_sub(1);
    let mut results: Vec<StatementResult> = Vec::new();
    // The reset notice rides along as a result without SQL, ahead of the real ones.
    if let Some(message) = notice {
        results.push(StatementResult::Error {
            sql: String::new(),
            message,
        });
    }

    let mut script_moved_context = false;
    for (i, st) in statements.iter().enumerate() {
        let started = Instant::now();
        // Point the connection at the script's database right before the first statement that
        // needs it, so a leading ROLLBACK/COMMIT still runs in an aborted Postgres transaction.
        // Once the script moves the context itself it keeps that context for the whole run.
        if !script_moved_context && !st_conn.tx_aborted && !is_tx_exit(DB::DIALECT, &st.text) {
            if let Err((stmt, e)) = apply_context::<DB>(conn, st_conn, database, default_db).await {
                results.push(StatementResult::Error {
                    sql: stmt,
                    message: e.to_string(),
                });
                let _ = reply.send(Ok(results));
                return None;
            }
        }
        if may_change_context(DB::DIALECT, &st.text) {
            st_conn.database = None;
            script_moved_context = true;
        }
        let was_in_tx = st_conn.in_tx;
        let opened = open_statement::<DB>(&mut *conn, &st.text, page).await;
        let sql_text = st.text.clone();
        if !matches!(opened, Opened::Failed { .. }) {
            match tx_effect(&st.text, DB::DIALECT) {
                TxEffect::Begin => st_conn.in_tx = true,
                TxEffect::End => {
                    st_conn.in_tx = false;
                    st_conn.tx_aborted = false;
                    // A Postgres SET made inside the transaction is undone by ROLLBACK.
                    if DB::TX_ABORTS_ON_ERROR && st_conn.ctx_in_tx {
                        st_conn.database = None;
                    }
                    st_conn.ctx_in_tx = false;
                }
                TxEffect::None => {}
            }
        }

        let empty = match &opened {
            Opened::Empty { affected } => Some(*affected),
            _ => None,
        };
        if let Some(affected) = empty {
            drop(opened);
            let elapsed_ms = started.elapsed().as_millis() as u64;
            match describe_columns::<DB>(&mut *conn, &st.text).await {
                // A SELECT that matched nothing: columns come from the prepared statement.
                Some(columns) => results.push(StatementResult::Rows {
                    query_id: uuid::Uuid::new_v4().to_string(),
                    sql: sql_text,
                    columns,
                    first_page: Page {
                        rows: Vec::new(),
                        done: true,
                        truncated: false,
                    },
                    elapsed_ms,
                }),
                None => results.push(StatementResult::Affected {
                    sql: sql_text,
                    rows_affected: affected,
                    elapsed_ms,
                }),
            }
            continue;
        }

        match opened {
            Opened::Failed { mut message, dead } => {
                if dead {
                    st_conn.dead = true;
                    message.push_str(
                        "\nThe connection to the server was lost; it will be reopened on the \
                         next run (session state will be reset).",
                    );
                } else if DB::TX_ABORTS_ON_ERROR && was_in_tx {
                    st_conn.tx_aborted = true;
                    message.push_str(
                        "\nThe transaction is now aborted; run ROLLBACK before sending more \
                         statements.",
                    );
                }
                results.push(StatementResult::Error {
                    sql: sql_text,
                    message,
                });
                if !continue_on_error {
                    break;
                }
            }
            Opened::Empty { .. } => unreachable!("handled above"),
            Opened::Rows {
                columns,
                first_page,
                cursor,
            } => {
                let elapsed_ms = started.elapsed().as_millis() as u64;
                let query_id = cursor.query_id.clone();
                let keep = i == last && !cursor.exhausted;
                results.push(StatementResult::Rows {
                    query_id: query_id.clone(),
                    sql: sql_text,
                    columns,
                    first_page,
                    elapsed_ms,
                });
                if keep {
                    *shared.lock().expect("cursor lock") = Some(query_id);
                    let _ = reply.send(Ok(results));
                    return serve_cursor::<DB>(cursor, rx, meta, shared, st_conn).await;
                }
                // A later statement needs the connection: only the first page survives.
                abandon(cursor, meta, st_conn).await;
            }
        }
    }
    let _ = reply.send(Ok(results));
    None
}

/// Serves page requests for the open cursor until it is closed or replaced.
async fn serve_cursor<DB: SqlDb>(
    mut cursor: Cursor<'_, DB>,
    rx: &mut mpsc::Receiver<Cmd>,
    meta: &Meta,
    shared: &SharedCursor,
    st: &mut ConnState,
) -> Option<Cmd> {
    let clear = || *shared.lock().expect("cursor lock") = None;
    loop {
        let Some(cmd) = rx.recv().await else {
            clear();
            abandon(cursor, meta, st).await;
            return None;
        };
        match cmd {
            Cmd::Fetch {
                query_id,
                page_size,
                reply,
            } if query_id == cursor.query_id => {
                match cursor.next_page(page_size.max(1) as usize).await {
                    Ok(page) => {
                        st.last_used = Instant::now();
                        let _ = reply.send(Ok(page));
                    }
                    Err(e) => {
                        st.dead |= is_dead(&e);
                        clear();
                        let _ = reply.send(Err(db_err(e)));
                        return None;
                    }
                }
            }
            Cmd::Fetch {
                query_id, reply, ..
            } => {
                let _ = reply.send(Err(CoreError::NotFound(format!("query {query_id}"))));
            }
            Cmd::Close { query_id, reply } => {
                if query_id == cursor.query_id {
                    clear();
                    abandon(cursor, meta, st).await;
                    let _ = reply.send(Ok(()));
                    return None;
                }
                let _ = reply.send(Ok(()));
            }
            other => {
                // A new execution (or shutdown) retires the cursor.
                clear();
                abandon(cursor, meta, st).await;
                return Some(other);
            }
        }
    }
}

/// Keeps `MAX_CELL_BYTES` reachable from this module for the engine impls.
pub(crate) const CELL_LIMIT: usize = MAX_CELL_BYTES;

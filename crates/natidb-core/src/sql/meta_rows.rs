//! Read-only rows for the AI assistant, on the metadata pool.
//!
//! The assistant never uses the editor connection: running there would retire the user's open
//! result cursor, and a failing statement could abort the user's transaction. Each call takes
//! its own pooled connection, wraps the query in a read-only transaction with a server-side
//! timeout, and throws the connection away when it cannot be returned clean.

use std::time::Duration;

use futures::TryStreamExt;
use sqlx::Executor;

use super::driver::{columns_of, db_err, SqlDb};
use super::{Meta, SqlClient};
use crate::error::{CoreError, CoreResult};
use crate::model::Cell;

/// Longest a metadata query may run, on the server and on the client.
const META_QUERY_TIMEOUT: Duration = Duration::from_secs(5);

fn timed_out() -> CoreError {
    CoreError::Database("the query took longer than 5 seconds and was cancelled".into())
}

async fn exec<DB>(conn: &mut DB::Connection, sql: &str) -> CoreResult<()>
where
    DB: SqlDb,
    for<'e> &'e mut DB::Connection: Executor<'e, Database = DB>,
{
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string()))
        .execute(&mut *conn)
        .await
        .map(|_| ())
        .map_err(db_err)
}

/// At most `limit` rows of `sql`, converted like any other cell.
async fn collect<DB>(
    conn: &mut DB::Connection,
    sql: &str,
    limit: usize,
) -> CoreResult<Vec<Vec<Cell>>>
where
    DB: SqlDb,
    for<'e> &'e mut DB::Connection: Executor<'e, Database = DB>,
{
    let mut stream = sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string())).fetch(&mut *conn);
    let mut kinds = Vec::new();
    let mut rows: Vec<Vec<Cell>> = Vec::new();
    while let Some(row) = stream.try_next().await.map_err(db_err)? {
        if rows.is_empty() {
            kinds = columns_of::<DB>(&row)
                .iter()
                .map(|c| DB::classify(&c.type_name))
                .collect();
        }
        if rows.len() >= limit {
            break;
        }
        let mut cells = Vec::with_capacity(kinds.len());
        for (idx, kind) in kinds.iter().enumerate() {
            cells.push(DB::cell(&row, idx, *kind).map_err(db_err)?.0);
        }
        rows.push(cells);
    }
    Ok(rows)
}

impl SqlClient {
    /// Runs an app-built read on the metadata pool, never on the editor connection: Postgres in
    /// `BEGIN READ ONLY` with `SET LOCAL statement_timeout`, MySQL in `START TRANSACTION READ
    /// ONLY` with an execution-time limit, SQLite on the pool. Returns at most `limit` rows.
    ///
    /// The work runs in its own task: a caller that is dropped (Stop, panel closed) must not
    /// skip the ROLLBACK and detach, or the pooled connection keeps its transaction and locks.
    pub async fn read_meta_rows(
        &self,
        sql: &str,
        limit: u32,
        database: Option<&str>,
    ) -> CoreResult<Vec<Vec<Cell>>> {
        let meta = self.meta.clone();
        let sql = sql.to_string();
        let database = database.map(str::to_string);
        tokio::spawn(async move {
            read_meta_rows_inner(&meta, &sql, limit as usize, database.as_deref()).await
        })
        .await
        .map_err(|e| CoreError::Database(format!("metadata read failed: {e}")))?
    }
}

async fn read_meta_rows_inner(
    meta: &Meta,
    sql: &str,
    limit: usize,
    database: Option<&str>,
) -> CoreResult<Vec<Vec<Cell>>> {
    {
        match meta {
            Meta::Postgres { pool, .. } => {
                let mut conn = pool.acquire().await.map_err(db_err)?;
                let run = tokio::time::timeout(META_QUERY_TIMEOUT, async {
                    type Pg = sqlx::Postgres;
                    exec::<Pg>(&mut conn, "BEGIN READ ONLY").await?;
                    let rows = async {
                        exec::<Pg>(&mut conn, "SET LOCAL statement_timeout = '5s'").await?;
                        if let Some(db) = database {
                            let ident = format!("\"{}\"", db.replace('"', "\"\""));
                            exec::<Pg>(&mut conn, &format!("SET LOCAL search_path TO {ident}"))
                                .await?;
                        }
                        collect::<Pg>(&mut conn, sql, limit).await
                    }
                    .await;
                    let clean = exec::<Pg>(&mut conn, "ROLLBACK").await.is_ok();
                    Ok::<_, CoreError>((rows, clean))
                })
                .await;
                match run {
                    Ok(Ok((rows, true))) => rows,
                    Ok(Ok((rows, false))) => {
                        drop(conn.detach());
                        rows
                    }
                    Ok(Err(e)) => {
                        drop(conn.detach());
                        Err(e)
                    }
                    Err(_) => {
                        drop(conn.detach());
                        Err(timed_out())
                    }
                }
            }
            Meta::Mysql { pool, .. } => {
                let mut conn = pool.acquire().await.map_err(db_err)?;
                let run = tokio::time::timeout(META_QUERY_TIMEOUT, async {
                    type My = sqlx::MySql;
                    // MySQL and MariaDB name the limit differently; the other one errors.
                    let _ = exec::<My>(&mut conn, "SET SESSION MAX_EXECUTION_TIME = 5000").await;
                    let _ = exec::<My>(&mut conn, "SET SESSION max_statement_time = 5").await;
                    exec::<My>(&mut conn, "START TRANSACTION READ ONLY").await?;
                    let rows = collect::<My>(&mut conn, sql, limit).await;
                    let _ = exec::<My>(&mut conn, "ROLLBACK").await;
                    rows
                })
                .await;
                // The session variables changed, so the connection is closed, not pooled.
                drop(conn.detach());
                run.map_err(|_| timed_out())?
            }
            Meta::Sqlite { pool, .. } => {
                let mut conn = pool.acquire().await.map_err(db_err)?;
                match tokio::time::timeout(
                    META_QUERY_TIMEOUT,
                    collect::<sqlx::Sqlite>(&mut conn, sql, limit),
                )
                .await
                {
                    Ok(rows) => rows,
                    Err(_) => {
                        drop(conn.detach());
                        Err(timed_out())
                    }
                }
            }
        }
    }
}

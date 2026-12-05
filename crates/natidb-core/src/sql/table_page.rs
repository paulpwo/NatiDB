//! Table viewer pages (S6/S11): `SELECT * ... LIMIT n+1 OFFSET m` on the session's metadata pool.
//!
//! The viewer never parks a cursor on the editor connection, so paging cannot hold table locks
//! (or a snapshot), cannot be broken by another tab's statement and cannot be killed by a
//! cancel. Cells go through the same conversion and 64 KiB truncation as `execute`.

use std::time::Instant;

use futures::TryStreamExt;
use sqlx::{Executor, Pool};

use super::driver::{columns_of, db_err, describe_columns, SqlDb};
use super::edit::{qualified, quote_ident};
use super::guard::{check_filter, filter_writes, READ_ONLY_PREFIX};
use super::{Meta, SqlClient};
use crate::error::{CoreError, CoreResult};
use crate::model::{Cell, Column, DbObjectRef, TablePage, TablePageRequest};

/// Largest page the viewer may ask for; the result is held in memory, so it stays bounded.
const MAX_LIMIT: u32 = 50_000;

struct Fetched {
    columns: Vec<Column>,
    rows: Vec<Vec<Cell>>,
    has_more: bool,
    truncated: bool,
}

/// Runs `sql` on the pool (simple protocol, like the editor) and converts at most `keep` rows.
///
/// Rows are read from the stream one at a time and converted (and cut to 64 KiB per cell) before
/// the next one is pulled, so a page never holds the raw values of more than one row. The query
/// asks for `keep + 1` rows: the extra one is only counted, never converted.
async fn fetch<DB>(pool: &Pool<DB>, sql: &str, keep: usize) -> CoreResult<Fetched>
where
    DB: SqlDb,
    for<'e> &'e mut DB::Connection: Executor<'e, Database = DB>,
{
    let mut stream = sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string())).fetch(pool);
    let mut columns: Vec<Column> = Vec::new();
    let mut kinds = Vec::new();
    let mut rows: Vec<Vec<Cell>> = Vec::with_capacity(keep.min(1024));
    let mut truncated = false;
    let mut seen = 0usize;
    while let Some(row) = stream.try_next().await.map_err(db_err)? {
        if seen == 0 {
            columns = columns_of::<DB>(&row);
            kinds = columns.iter().map(|c| DB::classify(&c.type_name)).collect();
        }
        seen += 1;
        if seen > keep {
            continue;
        }
        let mut cells = Vec::with_capacity(kinds.len());
        for (idx, kind) in kinds.iter().enumerate() {
            let (cell, cut) = DB::cell(&row, idx, *kind).map_err(db_err)?;
            truncated |= cut;
            cells.push(cell);
        }
        rows.push(cells);
    }
    drop(stream);
    if seen == 0 {
        // No rows: the column list comes from the prepared statement.
        let mut conn = pool.acquire().await.map_err(db_err)?;
        columns = describe_columns::<DB>(&mut conn, sql)
            .await
            .unwrap_or_default();
    }
    Ok(Fetched {
        columns,
        rows,
        // The query asked for one row beyond the page: getting it proves there is more.
        has_more: seen > keep,
        truncated,
    })
}

impl SqlClient {
    /// Trims the user's filter and applies the terminator/parenthesis check and the read-only
    /// guard; shared by `table_page` and `table_count` so both refuse exactly the same text.
    fn checked_filter<'a>(&self, filter: Option<&'a str>) -> CoreResult<Option<&'a str>> {
        let dialect = self.dialect();
        let filter = filter.map(str::trim).filter(|f| !f.is_empty());
        if let Some(f) = filter {
            check_filter(f, dialect).map_err(CoreError::Invalid)?;
            if self.read_only && filter_writes(f, dialect) {
                return Err(CoreError::Invalid(format!(
                    "{READ_ONLY_PREFIX} blocked filter `{f}`; only plain conditions are allowed"
                )));
            }
        }
        Ok(filter)
    }

    /// The hidden row identifier that makes an order total on a table without a primary key:
    /// Postgres `ctid` (ordinary tables only; views and the like have none), SQLite `rowid`
    /// (not for WITHOUT ROWID tables or views). MySQL/MariaDB have none.
    async fn row_identifier(&self, object: &DbObjectRef) -> Option<&'static str> {
        match self.meta.as_ref() {
            Meta::Postgres { pool, .. } => {
                let kind: Option<String> = sqlx::query_scalar(
                    "SELECT c.relkind::text FROM pg_class c \
                     JOIN pg_namespace n ON n.oid = c.relnamespace \
                     WHERE n.nspname = COALESCE($1, current_schema()) AND c.relname = $2",
                )
                .bind(object.schema.clone())
                .bind(object.name.clone())
                .fetch_optional(pool)
                .await
                .ok()
                .flatten();
                (kind.as_deref() == Some("r")).then_some("ctid")
            }
            Meta::Sqlite { pool, .. } => {
                let row: Option<(String, Option<String>)> =
                    sqlx::query_as("SELECT type, sql FROM sqlite_master WHERE name = ?1")
                        .bind(object.name.clone())
                        .fetch_optional(pool)
                        .await
                        .ok()
                        .flatten();
                let (kind, sql) = row?;
                let sql = sql.unwrap_or_default().to_ascii_uppercase();
                (kind == "table" && !sql.contains("WITHOUT ROWID") && !sql.contains("VIRTUAL"))
                    .then_some("rowid")
            }
            Meta::Mysql { .. } => None,
        }
    }

    /// `SELECT COUNT(*) FROM <object> [WHERE (<filter>)]` on the metadata pool. Never runs on its
    /// own: the UI asks only when the user presses Last, fetch-all or "calculate total".
    pub async fn table_count(&self, object: &DbObjectRef, filter: Option<&str>) -> CoreResult<u64> {
        let filter = self.checked_filter(filter)?;
        let mut sql = format!(
            "SELECT COUNT(*) AS n FROM {}",
            qualified(self.engine, object)
        );
        if let Some(f) = filter {
            sql.push_str(&format!(" WHERE ({f}\n)"));
        }
        let fetched = match self.meta.as_ref() {
            Meta::Mysql { pool, .. } => fetch::<sqlx::MySql>(pool, &sql, 1).await,
            Meta::Postgres { pool, .. } => fetch::<sqlx::Postgres>(pool, &sql, 1).await,
            Meta::Sqlite { pool, .. } => fetch::<sqlx::Sqlite>(pool, &sql, 1).await,
        }?;
        let cell = fetched.rows.first().and_then(|r| r.first());
        let n = match cell {
            Some(Cell::Number(n)) => n.as_u64(),
            Some(Cell::String(s)) => s.trim().parse().ok(),
            _ => None,
        };
        n.ok_or_else(|| CoreError::Invalid("the row count came back in an unexpected form".into()))
    }

    /// `SELECT * FROM <object> [WHERE (<filter>)] ORDER BY <sort | primary key>` for one page.
    pub async fn table_page(&self, req: &TablePageRequest) -> CoreResult<TablePage> {
        let started = Instant::now();
        let limit = req.limit.clamp(1, MAX_LIMIT);
        let filter = self.checked_filter(req.filter.as_deref())?;

        let mut sql = format!("SELECT * FROM {}", qualified(self.engine, &req.object));
        if let Some(f) = filter {
            // The newline keeps a trailing -- comment in the filter from eating the parenthesis.
            sql.push_str(&format!(" WHERE ({f}\n)"));
        }
        // The order must be total, or LIMIT/OFFSET pages overlap and skip rows: the user's sort,
        // then the primary key, or without one every column position (only identical rows tie).
        let info = self.describe_table(req.object.clone()).await.ok();
        let mut order: Vec<String> = Vec::new();
        let mut used: Vec<&str> = Vec::new();
        // Whether the order below can tell every row apart (primary key or row identifier).
        let mut total_order = false;
        for s in &req.sort {
            if s.column.is_empty() {
                return Err(CoreError::Invalid("a sort column has no name".into()));
            }
            used.push(&s.column);
            order.push(format!(
                "{} {}",
                quote_ident(self.engine, &s.column),
                if s.desc { "DESC" } else { "ASC" }
            ));
        }
        if let Some(info) = &info {
            let pk: Vec<&str> = info
                .columns
                .iter()
                .filter(|c| c.primary_key)
                .map(|c| c.name.as_str())
                .collect();
            if pk.is_empty() {
                // No key: fall back to the engine's row identifier, if the object has one.
                match self.row_identifier(&req.object).await {
                    Some(id) => {
                        order.push(id.into());
                        total_order = true;
                    }
                    None => total_order = false,
                }
            } else {
                for name in pk {
                    if !used.iter().any(|u| u.eq_ignore_ascii_case(name)) {
                        order.push(quote_ident(self.engine, name));
                    }
                }
                total_order = true;
            }
        }
        if !order.is_empty() {
            sql.push_str(&format!(" ORDER BY {}", order.join(", ")));
        }
        sql.push_str(&format!(
            " LIMIT {} OFFSET {}",
            limit as u64 + 1,
            req.offset
        ));

        let keep = limit as usize;
        let fetched = match self.meta.as_ref() {
            Meta::Mysql { pool, .. } => fetch::<sqlx::MySql>(pool, &sql, keep).await,
            Meta::Postgres { pool, .. } => fetch::<sqlx::Postgres>(pool, &sql, keep).await,
            Meta::Sqlite { pool, .. } => fetch::<sqlx::Sqlite>(pool, &sql, keep).await,
        }?;
        Ok(TablePage {
            columns: fetched.columns,
            rows: fetched.rows,
            has_more: fetched.has_more,
            truncated: fetched.truncated,
            elapsed_ms: started.elapsed().as_millis() as u64,
            unstable_order: !total_order,
        })
    }
}

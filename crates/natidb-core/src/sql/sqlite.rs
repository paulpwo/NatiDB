//! SQLite: value decoding, connection setup, interrupt and metadata queries.

use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Connection, Decode, Row, Sqlite, SqlitePool, TypeInfo, ValueRef};

use super::driver::{db_err, SqlDb, CELL_LIMIT};
use super::split::Dialect;
use super::value::{bytes_cell, text_cell, CellKind};
use crate::error::{CoreError, CoreResult};
use crate::model::{
    Cell, ColumnInfo, CompletionSchema, CompletionTable, ConnectionConfig, DbObject, DbObjectRef,
    IndexInfo, ObjectKind, TableInfo,
};

extern "C" {
    // Already linked into every binary that uses sqlx-sqlite (libsqlite3-sys); thread safe by contract.
    fn sqlite3_interrupt(db: *mut c_void);
}

/// Raw handle of the editor connection, used only to interrupt a running statement.
/// Cleared before the connection closes so a late cancel never touches freed memory.
#[derive(Default)]
pub(crate) struct InterruptHandle(Mutex<Option<usize>>);

impl InterruptHandle {
    pub(crate) fn interrupt(&self) -> bool {
        match *self.0.lock().expect("interrupt lock") {
            Some(ptr) => {
                // SAFETY: the pointer stays valid while it is stored here (see clear()), and
                // sqlite3_interrupt may be called from any thread.
                unsafe { sqlite3_interrupt(ptr as *mut c_void) };
                true
            }
            None => false,
        }
    }

    pub(crate) fn clear(&self) {
        *self.0.lock().expect("interrupt lock") = None;
    }
}

impl SqlDb for Sqlite {
    const DIALECT: Dialect = Dialect::Sqlite;
    const TX_ABORTS_ON_ERROR: bool = false;

    fn rows_affected(result: &sqlx::sqlite::SqliteQueryResult) -> u64 {
        result.rows_affected()
    }

    fn classify(_type_name: &str) -> CellKind {
        // SQLite is dynamically typed: the value decides, not the column.
        CellKind::Text
    }

    fn cell(
        row: &sqlx::sqlite::SqliteRow,
        idx: usize,
        _kind: CellKind,
    ) -> Result<(Cell, bool), sqlx::Error> {
        let raw = row.try_get_raw(idx)?;
        if raw.is_null() {
            return Ok((Cell::Null, false));
        }
        let name = raw.type_info().name().to_string();
        let dec = sqlx::Error::Decode;
        Ok(match name.as_str() {
            "INTEGER" => {
                let v = <i64 as Decode<Sqlite>>::decode(raw).map_err(dec)?;
                text_cell(CellKind::Int, v.to_string().as_bytes(), CELL_LIMIT)
            }
            "REAL" => {
                let v = <f64 as Decode<Sqlite>>::decode(raw).map_err(dec)?;
                text_cell(CellKind::Float, v.to_string().as_bytes(), CELL_LIMIT)
            }
            "BLOB" => bytes_cell(
                <&[u8] as Decode<Sqlite>>::decode(raw).map_err(dec)?,
                CELL_LIMIT,
            ),
            // TEXT may hold bytes that are not UTF-8; they are converted lossily downstream.
            _ => text_cell(
                CellKind::Text,
                <&[u8] as Decode<Sqlite>>::decode(raw).map_err(dec)?,
                CELL_LIMIT,
            ),
        })
    }
}

pub(crate) fn options(config: &ConnectionConfig) -> CoreResult<SqliteConnectOptions> {
    let path = config
        .sqlite_path
        .as_deref()
        .filter(|p| !p.is_empty())
        .ok_or_else(|| CoreError::Invalid("SQLite connection has no file path".into()))?;
    Ok(SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(false)
        .read_only(config.read_only))
}

/// Editor connection, metadata pool and the interrupt handle.
pub(crate) async fn connect(
    opts: SqliteConnectOptions,
) -> CoreResult<(
    sqlx::SqliteConnection,
    SqlitePool,
    Arc<InterruptHandle>,
    String,
)> {
    let mut conn = sqlx::SqliteConnection::connect_with(&opts)
        .await
        .map_err(db_err)?;
    let version = super::driver::scalar::<Sqlite>(&mut conn, "SELECT sqlite_version()").await?;
    let handle = Arc::new(InterruptHandle::default());
    let ptr = conn
        .lock_handle()
        .await
        .map_err(db_err)?
        .as_raw_handle()
        .as_ptr() as usize;
    *handle.0.lock().expect("interrupt lock") = Some(ptr);
    let pool = SqlitePoolOptions::new()
        .max_connections(2)
        .idle_timeout(Duration::from_secs(60))
        .acquire_timeout(Duration::from_secs(10))
        .connect_lazy_with(opts);
    Ok((conn, pool, handle, version))
}

fn want(filter: Option<ObjectKind>, kind: ObjectKind) -> bool {
    filter.is_none_or(|f| f == kind)
}

pub(crate) async fn list_objects(
    pool: &SqlitePool,
    parent: Option<DbObjectRef>,
    filter: Option<ObjectKind>,
) -> CoreResult<Vec<DbObject>> {
    if parent.is_none() {
        return Ok(if want(filter, ObjectKind::Database) {
            vec![DbObject {
                kind: ObjectKind::Database,
                name: "main".into(),
                schema: None,
                database: None,
                comment: None,
            }]
        } else {
            Vec::new()
        });
    }
    let rows = sqlx::query(
        "SELECT name, type FROM sqlite_master WHERE type IN ('table','view') \
         AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY name",
    )
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    Ok(rows
        .iter()
        .filter_map(|r| {
            let kind = if r.get::<String, _>(1) == "view" {
                ObjectKind::View
            } else {
                ObjectKind::Table
            };
            want(filter, kind).then(|| DbObject {
                kind,
                name: r.get(0),
                schema: None,
                database: Some("main".into()),
                comment: None,
            })
        })
        .collect())
}

pub(crate) async fn describe_table(
    pool: &SqlitePool,
    object: DbObjectRef,
) -> CoreResult<TableInfo> {
    let head = sqlx::query(
        "SELECT type, sql FROM sqlite_master WHERE name = ? AND type IN ('table','view')",
    )
    .bind(&object.name)
    .fetch_optional(pool)
    .await
    .map_err(db_err)?
    .ok_or_else(|| CoreError::NotFound(format!("table {}", object.name)))?;
    let ddl: Option<String> = head.get(1);

    let cols = sqlx::query(
        "SELECT name, type, \"notnull\", dflt_value, pk FROM pragma_table_xinfo(?) WHERE hidden IN (0, 2, 3) ORDER BY cid",
    )
    .bind(&object.name)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut pk_cols: Vec<(i64, String)> = Vec::new();
    let columns: Vec<ColumnInfo> = cols
        .iter()
        .map(|r| {
            let (name, notnull, pk): (String, i64, i64) = (r.get(0), r.get(2), r.get(4));
            if pk > 0 {
                pk_cols.push((pk, name.clone()));
            }
            ColumnInfo {
                name,
                type_name: r.get::<Option<String>, _>(1).unwrap_or_default(),
                nullable: notnull == 0 && pk == 0,
                default: r.get(3),
                primary_key: pk > 0,
                comment: None,
            }
        })
        .collect();
    pk_cols.sort();

    let idx = sqlx::query(
        "SELECT l.name, l.\"unique\", l.origin, i.name FROM pragma_index_list(?) l \
         JOIN pragma_index_info(l.name) i ORDER BY l.seq, i.seqno",
    )
    .bind(&object.name)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut indexes: Vec<IndexInfo> = Vec::new();
    for r in &idx {
        let name: String = r.get(0);
        let col: Option<String> = r.get(3);
        let col = col.unwrap_or_else(|| "(expression)".into());
        match indexes.last_mut().filter(|i| i.name == name) {
            Some(i) => i.columns.push(col),
            None => indexes.push(IndexInfo {
                unique: r.get::<i64, _>(1) != 0,
                primary: r.get::<String, _>(2) == "pk",
                name,
                columns: vec![col],
            }),
        }
    }
    // A rowid-alias primary key has no index of its own.
    if !pk_cols.is_empty() && !indexes.iter().any(|i| i.primary) {
        indexes.insert(
            0,
            IndexInfo {
                name: "PRIMARY KEY".into(),
                columns: pk_cols.into_iter().map(|p| p.1).collect(),
                unique: true,
                primary: true,
            },
        );
    }

    let has_stats: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'sqlite_stat1')",
    )
    .fetch_one(pool)
    .await
    .map_err(db_err)?;
    let row_estimate = if has_stats {
        let stat: Option<String> =
            sqlx::query_scalar("SELECT stat FROM sqlite_stat1 WHERE tbl = ? LIMIT 1")
                .bind(&object.name)
                .fetch_optional(pool)
                .await
                .map_err(db_err)?;
        stat.and_then(|s| s.split(' ').next().and_then(|n| n.parse().ok()))
    } else {
        None
    };

    Ok(TableInfo {
        object: DbObjectRef {
            database: Some("main".into()),
            ..object
        },
        columns,
        indexes,
        row_estimate,
        ddl,
    })
}

pub(crate) async fn completion_schema(pool: &SqlitePool) -> CoreResult<CompletionSchema> {
    let rows = sqlx::query(
        "SELECT m.name, p.name FROM sqlite_master m, pragma_table_info(m.name) p \
         WHERE m.type IN ('table','view') AND m.name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY m.name, p.cid",
    )
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut tables: Vec<CompletionTable> = Vec::new();
    for r in &rows {
        let (t, c): (String, String) = (r.get(0), r.get(1));
        match tables.last_mut().filter(|x| x.name == t) {
            Some(x) => x.columns.push(c),
            None => tables.push(CompletionTable {
                schema: None,
                name: t,
                columns: vec![c],
            }),
        }
    }
    Ok(CompletionSchema { tables })
}

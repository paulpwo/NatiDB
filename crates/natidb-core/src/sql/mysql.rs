//! MySQL and MariaDB: value decoding, connection setup and metadata queries.

use std::time::Duration;

use sqlx::mysql::{MySqlConnectOptions, MySqlPoolOptions, MySqlSslMode};
use sqlx::{ConnectOptions, Connection, Decode, MySql, MySqlPool, Row, ValueRef};

use super::driver::{db_err, scalar, SqlDb, CELL_LIMIT};
use super::split::Dialect;
use super::value::{bytes_cell, classify_mysql, text_cell, CellKind};
use crate::error::{CoreError, CoreResult};
use crate::model::{
    Cell, ColumnInfo, CompletionSchema, CompletionTable, ConnectionConfig, DbObject, DbObjectRef,
    Endpoint, IndexInfo, ObjectKind, ResolvedSecrets, TableInfo, TlsMode,
};

impl SqlDb for MySql {
    const DIALECT: Dialect = Dialect::Mysql;
    const TX_ABORTS_ON_ERROR: bool = false;

    fn rows_affected(result: &sqlx::mysql::MySqlQueryResult) -> u64 {
        result.rows_affected()
    }

    fn classify(type_name: &str) -> CellKind {
        classify_mysql(type_name)
    }

    fn cell(
        row: &sqlx::mysql::MySqlRow,
        idx: usize,
        kind: CellKind,
    ) -> Result<(Cell, bool), sqlx::Error> {
        let raw = row.try_get_raw(idx)?;
        if raw.is_null() {
            return Ok((Cell::Null, false));
        }
        // Text protocol: every value arrives as the server's own text (or raw bytes).
        let bytes: &[u8] = <&[u8] as Decode<MySql>>::decode(raw).map_err(sqlx::Error::Decode)?;
        Ok(match kind {
            CellKind::Bytes => bytes_cell(bytes, CELL_LIMIT),
            _ => text_cell(kind, bytes, CELL_LIMIT),
        })
    }
}

pub(crate) fn options(
    config: &ConnectionConfig,
    secrets: &ResolvedSecrets,
    ep: &Endpoint,
) -> MySqlConnectOptions {
    let mut o = MySqlConnectOptions::new()
        .host(&ep.host)
        .port(ep.port)
        .ssl_mode(match config.tls.mode {
            TlsMode::Disable => MySqlSslMode::Disabled,
            TlsMode::Prefer => MySqlSslMode::Preferred,
            TlsMode::Require => MySqlSslMode::Required,
            TlsMode::VerifyCa => MySqlSslMode::VerifyCa,
            TlsMode::VerifyFull => MySqlSslMode::VerifyIdentity,
        });
    if let Some(u) = config.username.as_deref().filter(|u| !u.is_empty()) {
        o = o.username(u);
    }
    if let Some(p) = &secrets.password {
        o = o.password(p);
    }
    if let Some(d) = config.database.as_deref().filter(|d| !d.is_empty()) {
        o = o.database(d);
    }
    if let Some(ca) = &config.tls.ca_cert_path {
        o = o.ssl_ca(ca);
    }
    if let Some(c) = &config.tls.client_cert_path {
        o = o.ssl_client_cert(c);
    }
    if let Some(k) = &config.tls.client_key_path {
        o = o.ssl_client_key(k);
    }
    o.disable_statement_logging()
}

/// Opens an editor connection with its session settings; returns it and its server thread id.
pub(crate) async fn open_editor(
    opts: &MySqlConnectOptions,
    read_only: bool,
) -> CoreResult<(sqlx::MySqlConnection, String)> {
    let mut conn = sqlx::MySqlConnection::connect_with(opts)
        .await
        .map_err(db_err)?;
    // A paused cursor must not make the server drop the connection (default 60 s).
    let _ = sqlx::raw_sql("SET SESSION net_write_timeout = 3600")
        .execute(&mut conn)
        .await;
    if read_only {
        sqlx::raw_sql("SET SESSION TRANSACTION READ ONLY")
            .execute(&mut conn)
            .await
            .map_err(db_err)?;
    }
    let thread_id = scalar::<MySql>(&mut conn, "SELECT CONNECTION_ID()").await?;
    Ok((conn, thread_id))
}

/// Editor connection, metadata pool, server thread id and version.
pub(crate) async fn connect(
    opts: MySqlConnectOptions,
    read_only: bool,
) -> CoreResult<(sqlx::MySqlConnection, MySqlPool, String, String)> {
    let (mut conn, thread_id) = open_editor(&opts, read_only).await?;
    let version = scalar::<MySql>(&mut conn, "SELECT VERSION()").await?;
    let pool = MySqlPoolOptions::new()
        .max_connections(2)
        .idle_timeout(Duration::from_secs(60))
        .acquire_timeout(Duration::from_secs(10))
        .after_connect(move |c, _| {
            Box::pin(async move {
                if read_only {
                    sqlx::raw_sql("SET SESSION TRANSACTION READ ONLY")
                        .execute(c)
                        .await?;
                }
                Ok(())
            })
        })
        .connect_lazy_with(opts);
    Ok((conn, pool, thread_id, version))
}

/// Storage engine of a table (information_schema.TABLES.ENGINE), if the table is known.
pub(crate) async fn table_engine(
    pool: &MySqlPool,
    database: Option<&str>,
    table: &str,
) -> CoreResult<Option<String>> {
    let row = sqlx::query(
        "SELECT ENGINE FROM information_schema.TABLES \
         WHERE TABLE_SCHEMA = COALESCE(?, DATABASE()) AND TABLE_NAME = ?",
    )
    .bind(database.filter(|d| !d.is_empty()))
    .bind(table)
    .fetch_optional(pool)
    .await
    .map_err(db_err)?;
    Ok(row.and_then(|r| s(&r, 0)))
}

pub(crate) async fn cancel(pool: &MySqlPool, thread_id: &str) -> CoreResult<()> {
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("KILL QUERY {thread_id}")))
        .execute(pool)
        .await
        .map_err(db_err)?;
    Ok(())
}

fn s(row: &sqlx::mysql::MySqlRow, i: usize) -> Option<String> {
    row.try_get_unchecked::<Option<String>, _>(i).ok().flatten()
}

fn want(filter: Option<ObjectKind>, kind: ObjectKind) -> bool {
    filter.is_none_or(|f| f == kind)
}

pub(crate) async fn list_objects(
    pool: &MySqlPool,
    parent: Option<DbObjectRef>,
    filter: Option<ObjectKind>,
) -> CoreResult<Vec<DbObject>> {
    let Some(parent) = parent else {
        if !want(filter, ObjectKind::Database) {
            return Ok(Vec::new());
        }
        let rows =
            sqlx::query("SELECT SCHEMA_NAME FROM information_schema.SCHEMATA ORDER BY SCHEMA_NAME")
                .fetch_all(pool)
                .await
                .map_err(db_err)?;
        return Ok(rows
            .iter()
            .filter_map(|r| s(r, 0))
            .map(|name| DbObject {
                kind: ObjectKind::Database,
                name,
                schema: None,
                database: None,
                comment: None,
            })
            .collect());
    };
    let db = parent.database.clone().unwrap_or(parent.name.clone());
    let mut out = Vec::new();
    if want(filter, ObjectKind::Table)
        || want(filter, ObjectKind::View)
        || want(filter, ObjectKind::Sequence)
    {
        let rows = sqlx::query(
            "SELECT TABLE_NAME, TABLE_TYPE, TABLE_COMMENT FROM information_schema.TABLES WHERE TABLE_SCHEMA = ? ORDER BY TABLE_NAME",
        )
        .bind(&db)
        .fetch_all(pool)
        .await
        .map_err(db_err)?;
        for r in &rows {
            let (Some(name), Some(ty)) = (s(r, 0), s(r, 1)) else {
                continue;
            };
            let kind = match ty.as_str() {
                "VIEW" | "SYSTEM VIEW" => ObjectKind::View,
                "SEQUENCE" => ObjectKind::Sequence,
                _ => ObjectKind::Table,
            };
            if !want(filter, kind) {
                continue;
            }
            // MySQL reports the literal "VIEW" as the comment of every view.
            let comment =
                s(r, 2).filter(|c| !c.is_empty() && !(kind == ObjectKind::View && c == "VIEW"));
            out.push(DbObject {
                kind,
                name,
                schema: None,
                database: Some(db.clone()),
                comment,
            });
        }
    }
    if want(filter, ObjectKind::Function) || want(filter, ObjectKind::Procedure) {
        let rows = sqlx::query(
            "SELECT ROUTINE_NAME, ROUTINE_TYPE, ROUTINE_COMMENT FROM information_schema.ROUTINES WHERE ROUTINE_SCHEMA = ? ORDER BY ROUTINE_NAME",
        )
        .bind(&db)
        .fetch_all(pool)
        .await
        .map_err(db_err)?;
        for r in &rows {
            let (Some(name), Some(ty)) = (s(r, 0), s(r, 1)) else {
                continue;
            };
            let kind = if ty == "PROCEDURE" {
                ObjectKind::Procedure
            } else {
                ObjectKind::Function
            };
            if want(filter, kind) {
                out.push(DbObject {
                    kind,
                    name,
                    schema: None,
                    database: Some(db.clone()),
                    comment: s(r, 2).filter(|c| !c.is_empty()),
                });
            }
        }
    }
    Ok(out)
}

/// MariaDB renders defaults as SQL ('text', NULL); MySQL gives the bare value.
fn normalize_default(raw: Option<String>, mariadb: bool) -> Option<String> {
    let v = raw?;
    if !mariadb {
        return Some(v);
    }
    if v == "NULL" {
        return None;
    }
    match v.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')) {
        Some(inner) => Some(inner.replace("''", "'")),
        None => Some(v),
    }
}

fn quote_ident(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

pub(crate) async fn describe_table(
    pool: &MySqlPool,
    object: DbObjectRef,
    default_db: Option<&str>,
    mariadb: bool,
) -> CoreResult<TableInfo> {
    let db = object
        .database
        .clone()
        .or_else(|| default_db.map(str::to_string))
        .ok_or_else(|| CoreError::Invalid("no database selected".into()))?;
    let head = sqlx::query(
        "SELECT TABLE_TYPE, CAST(TABLE_ROWS AS CHAR) FROM information_schema.TABLES WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ?",
    )
    .bind(&db)
    .bind(&object.name)
    .fetch_optional(pool)
    .await
    .map_err(db_err)?
    .ok_or_else(|| CoreError::NotFound(format!("table {db}.{}", object.name)))?;
    let is_view = s(&head, 0).is_some_and(|t| t.contains("VIEW"));
    let row_estimate = s(&head, 1).and_then(|v| v.parse::<i64>().ok());

    let cols = sqlx::query(
        "SELECT COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE, COLUMN_DEFAULT, COLUMN_KEY, COLUMN_COMMENT \
         FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ? ORDER BY ORDINAL_POSITION",
    )
    .bind(&db)
    .bind(&object.name)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let columns = cols
        .iter()
        .map(|r| ColumnInfo {
            name: s(r, 0).unwrap_or_default(),
            type_name: s(r, 1).unwrap_or_default(),
            nullable: s(r, 2).is_some_and(|v| v == "YES"),
            default: normalize_default(s(r, 3), mariadb),
            primary_key: s(r, 4).is_some_and(|v| v == "PRI"),
            comment: s(r, 5).filter(|c| !c.is_empty()),
        })
        .collect();

    let idx = sqlx::query(
        "SELECT INDEX_NAME, COLUMN_NAME, CAST(NON_UNIQUE AS CHAR) FROM information_schema.STATISTICS \
         WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ? ORDER BY INDEX_NAME, SEQ_IN_INDEX",
    )
    .bind(&db)
    .bind(&object.name)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut indexes: Vec<IndexInfo> = Vec::new();
    for r in &idx {
        let name = s(r, 0).unwrap_or_default();
        // Functional index parts have no column name.
        let col = s(r, 1).unwrap_or_else(|| "(expression)".into());
        match indexes.last_mut().filter(|i| i.name == name) {
            Some(i) => i.columns.push(col),
            None => indexes.push(IndexInfo {
                primary: name == "PRIMARY",
                unique: s(r, 2).is_some_and(|v| v == "0"),
                name,
                columns: vec![col],
            }),
        }
    }
    indexes.sort_by_key(|i| !i.primary);

    let show = format!(
        "SHOW CREATE {} {}.{}",
        if is_view { "VIEW" } else { "TABLE" },
        quote_ident(&db),
        quote_ident(&object.name)
    );
    let ddl = sqlx::raw_sql(sqlx::AssertSqlSafe(show))
        .fetch_one(pool)
        .await
        .ok()
        .and_then(|r| s(&r, 1));

    Ok(TableInfo {
        object: DbObjectRef {
            database: Some(db),
            ..object
        },
        columns,
        indexes,
        row_estimate,
        ddl,
    })
}

pub(crate) async fn completion_schema(
    pool: &MySqlPool,
    database: Option<String>,
    default_db: Option<&str>,
) -> CoreResult<CompletionSchema> {
    let db = database.or_else(|| default_db.map(str::to_string));
    if db.is_none() {
        return completion_schema_all(pool).await;
    }
    let rows = sqlx::query(
        "SELECT TABLE_NAME, COLUMN_NAME FROM information_schema.COLUMNS \
         WHERE TABLE_SCHEMA = COALESCE(?, DATABASE()) ORDER BY TABLE_NAME, ORDINAL_POSITION",
    )
    .bind(db)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut tables: Vec<CompletionTable> = Vec::new();
    for r in &rows {
        let (Some(t), Some(c)) = (s(r, 0), s(r, 1)) else {
            continue;
        };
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

/// Cap on the columns loaded when no database is selected, so a server with thousands of tables
/// stays cheap; the per-database load has no cap.
const ALL_DATABASES_COLUMN_LIMIT: i64 = 50_000;

/// No database selected and none configured: every non-system database's tables, as
/// "database.table" (like DBeaver), so "interacpedia.ch" still completes.
async fn completion_schema_all(pool: &MySqlPool) -> CoreResult<CompletionSchema> {
    let rows = sqlx::query(
        "SELECT TABLE_SCHEMA, TABLE_NAME, COLUMN_NAME FROM information_schema.COLUMNS \
         WHERE TABLE_SCHEMA NOT IN ('mysql', 'sys', 'performance_schema', 'information_schema') \
         ORDER BY TABLE_SCHEMA, TABLE_NAME, ORDINAL_POSITION LIMIT ?",
    )
    .bind(ALL_DATABASES_COLUMN_LIMIT)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut tables: Vec<CompletionTable> = Vec::new();
    for r in &rows {
        let (Some(sch), Some(t), Some(c)) = (s(r, 0), s(r, 1), s(r, 2)) else {
            continue;
        };
        match tables
            .last_mut()
            .filter(|x| x.name == t && x.schema.as_deref() == Some(sch.as_str()))
        {
            Some(x) => x.columns.push(c),
            None => tables.push(CompletionTable {
                schema: Some(sch),
                name: t,
                columns: vec![c],
            }),
        }
    }
    Ok(CompletionSchema { tables })
}

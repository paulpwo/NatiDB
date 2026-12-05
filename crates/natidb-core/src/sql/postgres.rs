//! PostgreSQL: value decoding, connection setup and metadata queries.

use std::net::IpAddr;
use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions, PgSslMode};
use sqlx::{ConnectOptions, Connection, PgPool, Postgres, Row, ValueRef};

use super::driver::{db_err, scalar, SqlDb, CELL_LIMIT};
use super::split::Dialect;
use super::value::{classify_pg, pg_bytea_cell, text_cell, CellKind};
use crate::error::{CoreError, CoreResult};
use crate::model::{
    Cell, ColumnInfo, CompletionSchema, CompletionTable, ConnectionConfig, DbObject, DbObjectRef,
    Endpoint, IndexInfo, ObjectKind, ResolvedSecrets, TableInfo, TlsMode,
};

impl SqlDb for Postgres {
    const DIALECT: Dialect = Dialect::Postgres;
    const TX_ABORTS_ON_ERROR: bool = true;

    fn rows_affected(result: &sqlx::postgres::PgQueryResult) -> u64 {
        result.rows_affected()
    }

    fn classify(type_name: &str) -> CellKind {
        classify_pg(type_name)
    }

    fn cell(
        row: &sqlx::postgres::PgRow,
        idx: usize,
        kind: CellKind,
    ) -> Result<(Cell, bool), sqlx::Error> {
        let raw = row.try_get_raw(idx)?;
        if raw.is_null() {
            return Ok((Cell::Null, false));
        }
        // Simple query protocol: Postgres sends its own text rendering of every type.
        let bytes = raw.as_bytes().map_err(sqlx::Error::Decode)?;
        Ok(match kind {
            CellKind::Bytes => pg_bytea_cell(&String::from_utf8_lossy(bytes), CELL_LIMIT),
            _ => text_cell(kind, bytes, CELL_LIMIT),
        })
    }
}

pub(crate) fn options(
    config: &ConnectionConfig,
    secrets: &ResolvedSecrets,
    ep: &Endpoint,
    read_only: bool,
) -> PgConnectOptions {
    // Certificates are checked against the configured host; the tunnel (if any) only decides
    // where the socket goes.
    let (host, hostaddr) = if !config.host.is_empty() && config.host != ep.host {
        (config.host.as_str(), ep.host.parse::<IpAddr>().ok())
    } else {
        (ep.host.as_str(), None)
    };
    let mut o = PgConnectOptions::new()
        .host(host)
        .port(ep.port)
        .application_name("NatiDB")
        .ssl_mode(match config.tls.mode {
            TlsMode::Disable => PgSslMode::Disable,
            TlsMode::Prefer => PgSslMode::Prefer,
            TlsMode::Require => PgSslMode::Require,
            TlsMode::VerifyCa => PgSslMode::VerifyCa,
            TlsMode::VerifyFull => PgSslMode::VerifyFull,
        });
    if let Some(a) = hostaddr {
        o = o.hostaddr(a);
    }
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
        o = o.ssl_root_cert(ca);
    }
    if let Some(c) = &config.tls.client_cert_path {
        o = o.ssl_client_cert(c);
    }
    if let Some(k) = &config.tls.client_key_path {
        o = o.ssl_client_key(k);
    }
    if read_only {
        o = o.options([("default_transaction_read_only", "on")]);
    }
    o.disable_statement_logging()
}

/// Opens an editor connection; returns it and its backend pid.
pub(crate) async fn open_editor(opts: &PgConnectOptions) -> CoreResult<(sqlx::PgConnection, i32)> {
    let mut conn = sqlx::PgConnection::connect_with(opts)
        .await
        .map_err(db_err)?;
    let pid: i32 = scalar::<Postgres>(&mut conn, "SELECT pg_backend_pid()")
        .await?
        .parse()
        .map_err(db_err)?;
    Ok((conn, pid))
}

/// Editor connection, metadata pool, backend pid and version.
pub(crate) async fn connect(
    opts: PgConnectOptions,
) -> CoreResult<(sqlx::PgConnection, PgPool, i32, String)> {
    let (mut conn, pid) = open_editor(&opts).await?;
    let version = scalar::<Postgres>(&mut conn, "SHOW server_version").await?;
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .idle_timeout(Duration::from_secs(60))
        .acquire_timeout(Duration::from_secs(10))
        .connect_lazy_with(opts);
    Ok((conn, pool, pid, version))
}

pub(crate) async fn cancel(pool: &PgPool, pid: i32) -> CoreResult<()> {
    sqlx::query("SELECT pg_cancel_backend($1)")
        .bind(pid)
        .execute(pool)
        .await
        .map_err(db_err)?;
    Ok(())
}

fn want(filter: Option<ObjectKind>, kind: ObjectKind) -> bool {
    filter.is_none_or(|f| f == kind)
}

fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub(crate) async fn list_objects(
    pool: &PgPool,
    parent: Option<DbObjectRef>,
    filter: Option<ObjectKind>,
) -> CoreResult<Vec<DbObject>> {
    let Some(parent) = parent else {
        if !want(filter, ObjectKind::Database) {
            return Ok(Vec::new());
        }
        let rows = sqlx::query("SELECT datname::text FROM pg_database WHERE datallowconn AND NOT datistemplate ORDER BY datname")
            .fetch_all(pool)
            .await
            .map_err(db_err)?;
        return Ok(rows
            .iter()
            .map(|r| DbObject {
                kind: ObjectKind::Database,
                name: r.get(0),
                schema: None,
                database: None,
                comment: None,
            })
            .collect());
    };
    let current: String = sqlx::query_scalar("SELECT current_database()::text")
        .fetch_one(pool)
        .await
        .map_err(db_err)?;
    let db = parent
        .database
        .clone()
        .unwrap_or_else(|| parent.name.clone());
    if db != current {
        return Err(CoreError::Invalid(format!(
            "only the connected database ({current}) can be browsed; connect to {db} to open it"
        )));
    }
    let Some(schema) = parent.schema else {
        if !want(filter, ObjectKind::Schema) {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            "SELECT nspname::text, obj_description(oid, 'pg_namespace') FROM pg_namespace \
             WHERE nspname NOT LIKE 'pg\\_toast%' AND nspname NOT LIKE 'pg\\_temp\\_%' \
             ORDER BY (nspname = 'public') DESC, nspname",
        )
        .fetch_all(pool)
        .await
        .map_err(db_err)?;
        return Ok(rows
            .iter()
            .map(|r| DbObject {
                kind: ObjectKind::Schema,
                name: r.get(0),
                schema: None,
                database: Some(db.clone()),
                comment: r.get(1),
            })
            .collect());
    };
    let mut out = Vec::new();
    let relations = [
        ObjectKind::Table,
        ObjectKind::View,
        ObjectKind::MaterializedView,
        ObjectKind::Sequence,
    ];
    if relations.iter().any(|k| want(filter, *k)) {
        let rows = sqlx::query(
            "SELECT c.relname::text, c.relkind::text, obj_description(c.oid, 'pg_class') \
             FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname = $1 AND c.relkind IN ('r','p','f','v','m','S') ORDER BY c.relname",
        )
        .bind(&schema)
        .fetch_all(pool)
        .await
        .map_err(db_err)?;
        for r in &rows {
            let kind = match r.get::<String, _>(1).as_str() {
                "v" => ObjectKind::View,
                "m" => ObjectKind::MaterializedView,
                "S" => ObjectKind::Sequence,
                _ => ObjectKind::Table,
            };
            if want(filter, kind) {
                out.push(DbObject {
                    kind,
                    name: r.get(0),
                    schema: Some(schema.clone()),
                    database: Some(db.clone()),
                    comment: r.get(2),
                });
            }
        }
    }
    if want(filter, ObjectKind::Function) || want(filter, ObjectKind::Procedure) {
        // Overloads collapse into one entry per name.
        let rows = sqlx::query(
            "SELECT DISTINCT ON (p.proname, p.prokind) p.proname::text, p.prokind::text, obj_description(p.oid, 'pg_proc') \
             FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace \
             WHERE n.nspname = $1 AND p.prokind IN ('f','p','w') ORDER BY p.proname, p.prokind",
        )
        .bind(&schema)
        .fetch_all(pool)
        .await
        .map_err(db_err)?;
        for r in &rows {
            let kind = if r.get::<String, _>(1) == "p" {
                ObjectKind::Procedure
            } else {
                ObjectKind::Function
            };
            if want(filter, kind) {
                out.push(DbObject {
                    kind,
                    name: r.get(0),
                    schema: Some(schema.clone()),
                    database: Some(db.clone()),
                    comment: r.get(2),
                });
            }
        }
    }
    Ok(out)
}

pub(crate) async fn describe_table(pool: &PgPool, object: DbObjectRef) -> CoreResult<TableInfo> {
    let head = sqlx::query(
        "SELECT c.oid::bigint, c.relkind::text, c.reltuples::float8, n.nspname::text \
         FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = COALESCE($1::text, current_schema()) AND c.relname = $2 \
         AND c.relkind IN ('r','p','f','v','m')",
    )
    .bind(object.schema.as_deref())
    .bind(&object.name)
    .fetch_optional(pool)
    .await
    .map_err(db_err)?
    .ok_or_else(|| CoreError::NotFound(format!("table {}", object.name)))?;
    let oid: i64 = head.get(0);
    let relkind: String = head.get(1);
    let reltuples: f64 = head.get(2);
    let schema: String = head.get(3);

    let cols = sqlx::query(
        "SELECT a.attname::text, format_type(a.atttypid, a.atttypmod), NOT a.attnotnull, \
                pg_get_expr(d.adbin, d.adrelid), \
                EXISTS (SELECT 1 FROM pg_index i WHERE i.indrelid = a.attrelid AND i.indisprimary AND a.attnum = ANY(i.indkey)), \
                col_description(a.attrelid, a.attnum) \
         FROM pg_attribute a LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum \
         WHERE a.attrelid = ($1::bigint)::oid AND a.attnum > 0 AND NOT a.attisdropped ORDER BY a.attnum",
    )
    .bind(oid)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let columns: Vec<ColumnInfo> = cols
        .iter()
        .map(|r| ColumnInfo {
            name: r.get(0),
            type_name: r.get(1),
            nullable: r.get(2),
            default: r.get(3),
            primary_key: r.get(4),
            comment: r.get(5),
        })
        .collect();

    let idx = sqlx::query(
        "SELECT ic.relname::text, ix.indisunique, ix.indisprimary, \
                array_to_string(ARRAY(SELECT pg_get_indexdef(ix.indexrelid, k + 1, true) \
                                      FROM generate_subscripts(ix.indkey, 1) AS k ORDER BY k), chr(31)), \
                pg_get_indexdef(ix.indexrelid), \
                EXISTS (SELECT 1 FROM pg_constraint c WHERE c.conindid = ix.indexrelid) \
         FROM pg_index ix JOIN pg_class ic ON ic.oid = ix.indexrelid \
         WHERE ix.indrelid = ($1::bigint)::oid ORDER BY ix.indisprimary DESC, ic.relname",
    )
    .bind(oid)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut indexes = Vec::new();
    let mut index_ddl = Vec::new();
    for r in &idx {
        let cols: String = r.get(3);
        indexes.push(IndexInfo {
            name: r.get(0),
            columns: cols.split('\u{1f}').map(str::to_string).collect(),
            unique: r.get(1),
            primary: r.get(2),
        });
        if !r.get::<bool, _>(5) {
            index_ddl.push(r.get::<String, _>(4));
        }
    }

    let qualified = format!("{}.{}", quote_ident(&schema), quote_ident(&object.name));
    let ddl = match relkind.as_str() {
        "v" | "m" => {
            let def: Option<String> =
                sqlx::query_scalar("SELECT pg_get_viewdef(($1::bigint)::oid, true)")
                    .bind(oid)
                    .fetch_one(pool)
                    .await
                    .map_err(db_err)?;
            let kw = if relkind == "m" {
                "CREATE MATERIALIZED VIEW"
            } else {
                "CREATE VIEW"
            };
            def.map(|d| format!("{kw} {qualified} AS\n{}", d.trim_end_matches(';')))
        }
        _ => {
            let cons = sqlx::query(
                "SELECT conname::text, pg_get_constraintdef(oid) FROM pg_constraint \
                 WHERE conrelid = ($1::bigint)::oid AND contype IN ('p','u','c','f') ORDER BY contype DESC, conname",
            )
            .bind(oid)
            .fetch_all(pool)
            .await
            .map_err(db_err)?;
            let mut lines: Vec<String> = columns
                .iter()
                .map(|c| {
                    let mut l = format!("  {} {}", quote_ident(&c.name), c.type_name);
                    if let Some(d) = &c.default {
                        l.push_str(&format!(" DEFAULT {d}"));
                    }
                    if !c.nullable {
                        l.push_str(" NOT NULL");
                    }
                    l
                })
                .collect();
            for r in &cons {
                lines.push(format!(
                    "  CONSTRAINT {} {}",
                    quote_ident(&r.get::<String, _>(0)),
                    r.get::<String, _>(1)
                ));
            }
            let mut ddl = format!("CREATE TABLE {qualified} (\n{}\n);", lines.join(",\n"));
            for i in &index_ddl {
                ddl.push_str(&format!("\n{i};"));
            }
            Some(ddl)
        }
    };

    Ok(TableInfo {
        object: DbObjectRef {
            schema: Some(schema),
            ..object
        },
        columns,
        indexes,
        row_estimate: (reltuples >= 0.0 && relkind != "v").then_some(reltuples as i64),
        ddl,
    })
}

pub(crate) async fn completion_schema(
    pool: &PgPool,
    schema: Option<String>,
) -> CoreResult<CompletionSchema> {
    let rows = sqlx::query(
        "SELECT n.nspname::text, c.relname::text, a.attname::text \
         FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
         JOIN pg_attribute a ON a.attrelid = c.oid \
         WHERE c.relkind IN ('r','p','v','m','f') AND a.attnum > 0 AND NOT a.attisdropped \
         AND (n.nspname = ANY(current_schemas(false)) OR n.nspname = $1::text) \
         ORDER BY n.nspname, c.relname, a.attnum",
    )
    .bind(schema)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut tables: Vec<CompletionTable> = Vec::new();
    for r in &rows {
        let (sch, t, c): (String, String, String) = (r.get(0), r.get(1), r.get(2));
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

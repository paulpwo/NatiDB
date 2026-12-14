//! Inline table editing (S11): turns the table viewer's pending changes into parameterized
//! UPDATE / INSERT / DELETE statements and runs them in one transaction.
//!
//! Statements are built once in two renderings: the executable one (bound parameters, never
//! concatenated values) and a display one with values spelled out, shown to the user for
//! review before anything runs. The transaction uses the session's pool, not the editor
//! connection: that connection is usually parked on the table viewer's open cursor.

use std::sync::Arc;

use super::driver::db_err;
use super::guard::READ_ONLY_PREFIX;
use super::{Meta, SqlClient};
use crate::error::{CoreError, CoreResult};
use crate::model::{
    ApplyResult, Cell, ColumnInfo, ColumnValue, DbObjectRef, Engine, StatementFailure, TableEdits,
    TableInfo,
};
use crate::Core;

/// A value as it travels to the driver.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Bound {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
}

/// One generated statement.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Stmt {
    /// Executable SQL with placeholders.
    pub sql: String,
    pub params: Vec<Bound>,
    /// UPDATE and DELETE must change exactly one row.
    pub expect_one: bool,
    /// Same statement with values rendered inline, for the confirmation dialog.
    pub display: String,
}

pub(crate) fn quote_ident(engine: Engine, name: &str) -> String {
    match engine {
        Engine::Mysql | Engine::Mariadb => format!("`{}`", name.replace('`', "``")),
        _ => format!("\"{}\"", name.replace('"', "\"\"")),
    }
}

/// Qualified table name the way each engine addresses it: MySQL by database, others by schema.
pub(crate) fn qualified(engine: Engine, object: &DbObjectRef) -> String {
    let scope = match engine {
        Engine::Mysql | Engine::Mariadb => object.database.as_deref(),
        _ => object.schema.as_deref(),
    }
    .filter(|s| !s.is_empty());
    match scope {
        Some(s) => format!(
            "{}.{}",
            quote_ident(engine, s),
            quote_ident(engine, &object.name)
        ),
        None => quote_ident(engine, &object.name),
    }
}

fn to_bound(engine: Engine, v: &Cell) -> Bound {
    match v {
        Cell::Null => Bound::Null,
        Cell::Bool(b) => Bound::Text(match (engine, b) {
            (Engine::Postgres, true) => "true".into(),
            (Engine::Postgres, false) => "false".into(),
            (_, true) => "1".into(),
            (_, false) => "0".into(),
        }),
        // SQLite is dynamically typed, so a number keeps its type; the servers cast text.
        Cell::Number(n) if engine == Engine::Sqlite => match n.as_i64() {
            Some(i) => Bound::Int(i),
            None => Bound::Real(n.as_f64().unwrap_or_default()),
        },
        Cell::Number(n) => Bound::Text(n.to_string()),
        Cell::String(s) => Bound::Text(s.clone()),
        other => Bound::Text(other.to_string()),
    }
}

/// A value spelled out for the review dialog; never executed.
fn literal(engine: Engine, v: &Cell) -> String {
    match v {
        Cell::Null => "NULL".into(),
        Cell::Bool(b) => match (engine, b) {
            (Engine::Postgres | Engine::Sqlite, true) => "TRUE".into(),
            (Engine::Postgres | Engine::Sqlite, false) => "FALSE".into(),
            (_, true) => "1".into(),
            (_, false) => "0".into(),
        },
        Cell::Number(n) => n.to_string(),
        Cell::String(s) => quote_text(engine, s),
        other => quote_text(engine, &other.to_string()),
    }
}

fn quote_text(engine: Engine, s: &str) -> String {
    let mut s = s.replace('\'', "''");
    if matches!(engine, Engine::Mysql | Engine::Mariadb) {
        s = s.replace('\\', "\\\\");
    }
    format!("'{s}'")
}

/// Storage engines that roll back; anything else (MyISAM, Aria, MEMORY, ...) does not.
fn is_transactional_engine(engine: &str) -> bool {
    matches!(
        engine.to_ascii_uppercase().as_str(),
        "INNODB" | "NDB" | "NDBCLUSTER" | "XTRADB" | "TOKUDB" | "ROCKSDB"
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Bound,
    Display,
}

/// Placeholder (or literal, in display mode) for one value of one column.
struct Writer {
    engine: Engine,
    mode: Mode,
    params: Vec<Bound>,
}

impl Writer {
    fn value(&mut self, col: &ColumnInfo, v: &Cell) -> String {
        if self.mode == Mode::Display {
            return literal(self.engine, v);
        }
        self.params.push(to_bound(self.engine, v));
        match self.engine {
            // Parameters are sent as text; the cast tells Postgres the column type.
            Engine::Postgres => format!(
                "CAST(${} AS {})",
                self.params.len(),
                pg_base_type(&col.type_name)
            ),
            _ => "?".into(),
        }
    }
}

/// Postgres type name without its modifier ("character varying(10)" -> "character varying").
///
/// An explicit CAST to `varchar(n)` silently truncates, while assigning an unconstrained value
/// to the column makes the server enforce the limit ("value too long") and roll back. `character`
/// and `bit` without a length mean length 1, so they map to their unconstrained relatives.
fn pg_base_type(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    while let Some(open) = rest.find('(') {
        let tail = &rest[open + 1..];
        match tail.find(')') {
            Some(close)
                if !tail[..close].is_empty()
                    && tail[..close]
                        .chars()
                        .all(|c| c.is_ascii_digit() || c == ',' || c == ' ') =>
            {
                out.push_str(&rest[..open]);
                rest = &tail[close + 1..];
            }
            _ => {
                out.push_str(&rest[..=open]);
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    let base = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let dims = base.len() - base.trim_end_matches("[]").len();
    let (core, arrays) = base.split_at(base.len() - dims);
    let core = match core {
        "character" => "bpchar",
        "bit" => "bit varying",
        other => other,
    };
    format!("{core}{arrays}")
}

fn find<'a>(info: &'a TableInfo, name: &str) -> CoreResult<&'a ColumnInfo> {
    info.columns
        .iter()
        .find(|c| c.name == name)
        .ok_or_else(|| CoreError::Invalid(format!("unknown column \"{name}\"")))
}

/// WHERE clause over the whole primary key, in table order. The key must name exactly the
/// primary key columns.
fn where_clause(w: &mut Writer, info: &TableInfo, key: &[ColumnValue]) -> CoreResult<String> {
    let pk: Vec<&ColumnInfo> = info.columns.iter().filter(|c| c.primary_key).collect();
    let mut parts = Vec::with_capacity(pk.len());
    for c in &pk {
        let mut hits = key.iter().filter(|k| k.column == c.name);
        let (Some(k), None) = (hits.next(), hits.next()) else {
            return Err(CoreError::Invalid(format!(
                "the row key must hold primary key column \"{}\" exactly once",
                c.name
            )));
        };
        parts.push(format!(
            "{} = {}",
            quote_ident(w.engine, &c.name),
            w.value(c, &k.value)
        ));
    }
    if key.len() != pk.len() {
        return Err(CoreError::Invalid(
            "the row key holds columns that are not part of the primary key".into(),
        ));
    }
    Ok(parts.join(" AND "))
}

fn render(
    engine: Engine,
    mode: Mode,
    object: &DbObjectRef,
    info: &TableInfo,
    edits: &TableEdits,
) -> CoreResult<Vec<(String, Vec<Bound>, bool)>> {
    let table = qualified(engine, object);
    let mut out = Vec::new();
    for u in &edits.updates {
        if u.set.is_empty() {
            return Err(CoreError::Invalid(
                "an update must change at least one column".into(),
            ));
        }
        let mut w = Writer {
            engine,
            mode,
            params: Vec::new(),
        };
        let mut sets = Vec::with_capacity(u.set.len());
        for s in &u.set {
            let c = find(info, &s.column)?;
            sets.push(format!(
                "{} = {}",
                quote_ident(engine, &c.name),
                w.value(c, &s.value)
            ));
        }
        let wh = where_clause(&mut w, info, &u.key)?;
        out.push((
            format!("UPDATE {table} SET {} WHERE {wh}", sets.join(", ")),
            w.params,
            true,
        ));
    }
    for i in &edits.inserts {
        let mut w = Writer {
            engine,
            mode,
            params: Vec::new(),
        };
        let sql = if i.values.is_empty() {
            match engine {
                Engine::Mysql | Engine::Mariadb => format!("INSERT INTO {table} () VALUES ()"),
                _ => format!("INSERT INTO {table} DEFAULT VALUES"),
            }
        } else {
            let mut names = Vec::new();
            let mut vals = Vec::new();
            for v in &i.values {
                let c = find(info, &v.column)?;
                names.push(quote_ident(engine, &c.name));
                vals.push(w.value(c, &v.value));
            }
            format!(
                "INSERT INTO {table} ({}) VALUES ({})",
                names.join(", "),
                vals.join(", ")
            )
        };
        out.push((sql, w.params, false));
    }
    for d in &edits.deletes {
        let mut w = Writer {
            engine,
            mode,
            params: Vec::new(),
        };
        let wh = where_clause(&mut w, info, &d.key)?;
        out.push((format!("DELETE FROM {table} WHERE {wh}"), w.params, true));
    }
    Ok(out)
}

/// Builds every statement of `edits`: updates, then inserts, then deletes.
pub(crate) fn build(
    engine: Engine,
    object: &DbObjectRef,
    info: &TableInfo,
    edits: &TableEdits,
) -> CoreResult<Vec<Stmt>> {
    if !info.columns.iter().any(|c| c.primary_key) {
        return Err(CoreError::Invalid(format!(
            "table \"{}\" has no primary key, so it cannot be edited",
            object.name
        )));
    }
    let bound = render(engine, Mode::Bound, object, info, edits)?;
    let shown = render(engine, Mode::Display, object, info, edits)?;
    Ok(bound
        .into_iter()
        .zip(shown)
        .map(|((sql, params, expect_one), (display, _, _))| Stmt {
            sql,
            params,
            expect_one,
            display,
        })
        .collect())
}

fn failure(i: usize, st: &Stmt, message: String, done: u64) -> ApplyResult {
    ApplyResult {
        ok: false,
        statements: i as u32,
        rows_affected: done,
        failure: Some(StatementFailure {
            index: i as u32,
            applied: i as u32,
            statement: st.display.clone(),
            message,
        }),
    }
}

/// Runs the statements in one transaction on `pool`; the first error or wrong row count
/// rolls everything back.
macro_rules! run_tx {
    ($pool:expr, $db:ty, $stmts:expr, $nontx:expr) => {{
        // MyISAM and friends cannot roll back: the message must not promise it.
        let nontx: &Option<String> = $nontx;
        let note = |m: String| match nontx {
            Some(e) => format!(
                "{m}; the {e} storage engine is not transactional, so the statements before this one stay saved"
            ),
            None => m,
        };
        let mut tx = $pool.begin().await.map_err(db_err)?;
        let mut affected = 0u64;
        let mut outcome = None;
        for (i, st) in $stmts.iter().enumerate() {
            let mut q = sqlx::query::<$db>(sqlx::AssertSqlSafe(st.sql.clone()));
            for p in &st.params {
                q = match p {
                    Bound::Null => q.bind(None::<String>),
                    Bound::Int(v) => q.bind(*v),
                    Bound::Real(v) => q.bind(*v),
                    Bound::Text(v) => q.bind(v.clone()),
                };
            }
            match q.execute(&mut *tx).await {
                Ok(r) if st.expect_one && r.rows_affected() != 1 => {
                    let n = r.rows_affected();
                    let base = format!("expected to change exactly 1 row but changed {n}");
                    let msg = match nontx {
                        Some(_) => note(base),
                        None => format!("{base}; nothing was saved"),
                    };
                    outcome = Some(failure(i, st, msg, affected));
                    break;
                }
                Ok(r) => affected += r.rows_affected(),
                Err(e) => {
                    outcome = Some(failure(i, st, note(e.to_string()), affected));
                    break;
                }
            }
        }
        match outcome {
            Some(f) => {
                let _ = tx.rollback().await;
                f
            }
            None => {
                tx.commit().await.map_err(db_err)?;
                ApplyResult {
                    ok: true,
                    statements: $stmts.len() as u32,
                    rows_affected: affected,
                    failure: None,
                }
            }
        }
    }};
}

impl SqlClient {
    async fn apply_statements(
        &self,
        stmts: &[Stmt],
        non_transactional: &Option<String>,
    ) -> CoreResult<ApplyResult> {
        if stmts.is_empty() {
            return Ok(ApplyResult {
                ok: true,
                statements: 0,
                rows_affected: 0,
                failure: None,
            });
        }
        Ok(match self.meta.as_ref() {
            Meta::Mysql { pool, .. } => run_tx!(pool, sqlx::MySql, stmts, non_transactional),
            Meta::Postgres { pool, .. } => run_tx!(pool, sqlx::Postgres, stmts, &None),
            Meta::Sqlite { pool, .. } => run_tx!(pool, sqlx::Sqlite, stmts, &None),
        })
    }
}

impl Core {
    /// Resolves the client and builds the statements; refuses read-only connections.
    async fn prepare_edits(
        &self,
        session_id: &str,
        object: &DbObjectRef,
        edits: &TableEdits,
    ) -> CoreResult<(Arc<SqlClient>, Vec<Stmt>, Option<String>)> {
        let client = self.sessions.sql(session_id)?;
        let connection_id = self
            .sessions
            .list()
            .into_iter()
            .find(|s| s.session_id == session_id)
            .map(|s| s.connection_id)
            .ok_or_else(|| CoreError::NotFound(format!("session {session_id}")))?;
        let id = connection_id.clone();
        if self.store.run(move |s| s.get(&id)).await?.read_only {
            return Err(CoreError::Invalid(format!(
                "{READ_ONLY_PREFIX} blocked table edits; editing is disabled on this connection"
            )));
        }
        let info = client
            .table_cache
            .info_or_load(object, || client.describe_table(object.clone()))
            .await?;
        let stmts = build(client.engine, object, &info, edits)?;
        let non_transactional = match client.meta.as_ref() {
            Meta::Mysql { pool, .. } => {
                let engine = client
                    .table_cache
                    .engine_or_load(object, || {
                        super::mysql::table_engine(pool, object.database.as_deref(), &object.name)
                    })
                    .await?;
                match engine {
                    Some(e) if !is_transactional_engine(&e) => Some(e),
                    _ => None,
                }
            }
            _ => None,
        };
        Ok((client, stmts, non_transactional))
    }

    /// Applies the pending changes of the table viewer in one transaction.
    pub async fn apply_table_edits(
        &self,
        session_id: &str,
        object: DbObjectRef,
        edits: TableEdits,
    ) -> CoreResult<ApplyResult> {
        let (client, stmts, non_tx) = self.prepare_edits(session_id, &object, &edits).await?;
        let result = client.apply_statements(&stmts, &non_tx).await;
        // A failure may mean the cached table description is stale: describe again next time.
        if !matches!(&result, Ok(r) if r.ok) {
            client.table_cache.invalidate(&object);
        }
        result
    }

    /// The statements `apply_table_edits` would run, values rendered inline for review.
    pub async fn preview_table_edits(
        &self,
        session_id: &str,
        object: DbObjectRef,
        edits: TableEdits,
    ) -> CoreResult<Vec<String>> {
        let (_, stmts, non_tx) = self.prepare_edits(session_id, &object, &edits).await?;
        let mut out = Vec::with_capacity(stmts.len() + 1);
        if let Some(engine) = non_tx {
            out.push(format!(
                "-- WARNING: table {} uses the {engine} storage engine, which is not transactional: \
                 if a statement fails, the statements before it stay saved",
                object.name
            ));
        }
        out.extend(stmts.into_iter().map(|s| s.display));
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{RowDelete, RowInsert, RowUpdate};
    use serde_json::json;

    fn col(name: &str, ty: &str, pk: bool) -> ColumnInfo {
        ColumnInfo {
            name: name.into(),
            type_name: ty.into(),
            nullable: true,
            default: None,
            primary_key: pk,
            comment: None,
        }
    }

    fn info(cols: Vec<ColumnInfo>) -> TableInfo {
        TableInfo {
            object: obj(),
            columns: cols,
            indexes: vec![],
            row_estimate: None,
            ddl: None,
        }
    }

    fn obj() -> DbObjectRef {
        DbObjectRef {
            database: Some("shop".into()),
            schema: Some("public".into()),
            name: "or\"ders`x".into(),
        }
    }

    fn cv(c: &str, v: Cell) -> ColumnValue {
        ColumnValue {
            column: c.into(),
            value: v,
        }
    }

    fn table() -> TableInfo {
        info(vec![col("id", "integer", true), col("note", "text", false)])
    }

    fn update(note: Cell) -> TableEdits {
        TableEdits {
            updates: vec![RowUpdate {
                key: vec![cv("id", json!(7))],
                set: vec![cv("note", note)],
            }],
            ..Default::default()
        }
    }

    #[test]
    fn postgres_casts_without_the_type_modifier() {
        for (given, base) in [
            ("character varying(10)", "character varying"),
            ("numeric(10,2)", "numeric"),
            ("numeric(10, 2)[]", "numeric[]"),
            ("timestamp(3) with time zone", "timestamp with time zone"),
            ("character(5)", "bpchar"),
            ("bit(5)", "bit varying"),
            ("integer", "integer"),
            ("text[]", "text[]"),
            ("public.my_enum", "public.my_enum"),
        ] {
            assert_eq!(pg_base_type(given), base, "{given}");
        }
        let t = info(vec![
            col("id", "integer", true),
            col("n", "character varying(10)", false),
        ]);
        let ed = TableEdits {
            updates: vec![RowUpdate {
                key: vec![cv("id", json!(1))],
                set: vec![cv("n", json!("x"))],
            }],
            ..Default::default()
        };
        let st = build(Engine::Postgres, &obj(), &t, &ed).unwrap();
        assert!(
            st[0].sql.contains("CAST($1 AS character varying)"),
            "{}",
            st[0].sql
        );
        assert!(!st[0].sql.contains("(10)"), "{}", st[0].sql);
    }

    #[test]
    fn mysql_quotes_with_backticks_and_binds_with_question_marks() {
        let st = build(Engine::Mysql, &obj(), &table(), &update(json!("hi"))).unwrap();
        assert_eq!(
            st[0].sql,
            "UPDATE `shop`.`or\"ders``x` SET `note` = ? WHERE `id` = ?"
        );
        assert_eq!(
            st[0].params,
            [Bound::Text("hi".into()), Bound::Text("7".into())]
        );
        assert!(st[0].expect_one);
    }

    #[test]
    fn postgres_quotes_with_double_quotes_and_casts_to_the_column_type() {
        let st = build(Engine::Postgres, &obj(), &table(), &update(json!("hi"))).unwrap();
        assert_eq!(
            st[0].sql,
            "UPDATE \"public\".\"or\"\"ders`x\" SET \"note\" = CAST($1 AS text) WHERE \"id\" = CAST($2 AS integer)"
        );
    }

    #[test]
    fn sqlite_binds_numbers_natively() {
        let st = build(Engine::Sqlite, &obj(), &table(), &update(json!(2.5))).unwrap();
        assert!(st[0]
            .sql
            .starts_with("UPDATE \"public\".\"or\"\"ders`x\" SET \"note\" = ? WHERE"));
        assert_eq!(st[0].params, [Bound::Real(2.5), Bound::Int(7)]);
    }

    #[test]
    fn values_never_reach_the_executable_sql() {
        let nasty = "x'; DROP TABLE t; --";
        for e in [Engine::Mysql, Engine::Postgres, Engine::Sqlite] {
            let st = build(e, &obj(), &table(), &update(json!(nasty))).unwrap();
            assert!(!st[0].sql.contains("DROP"), "{e:?}");
            assert!(
                st[0].display.contains("'x''; DROP TABLE t; --'"),
                "{}",
                st[0].display
            );
        }
    }

    #[test]
    fn display_renders_null_bool_and_backslashes() {
        let ed = TableEdits {
            inserts: vec![RowInsert {
                values: vec![
                    cv("id", json!(1)),
                    cv("note", Cell::Null),
                    cv("ok", json!(true)),
                ],
            }],
            ..Default::default()
        };
        let t = info(vec![
            col("id", "integer", true),
            col("note", "text", false),
            col("ok", "boolean", false),
        ]);
        let pg = build(Engine::Postgres, &obj(), &t, &ed).unwrap();
        assert!(
            pg[0].display.ends_with("VALUES (1, NULL, TRUE)"),
            "{}",
            pg[0].display
        );
        assert_eq!(pg[0].params[2], Bound::Text("true".into()));
        let my = build(Engine::Mysql, &obj(), &t, &ed).unwrap();
        assert!(
            my[0].display.ends_with("VALUES (1, NULL, 1)"),
            "{}",
            my[0].display
        );
        let back = build(Engine::Mysql, &obj(), &table(), &update(json!("a\\b"))).unwrap();
        assert!(back[0].display.contains("'a\\\\b'"), "{}", back[0].display);
    }

    #[test]
    fn delete_and_empty_insert() {
        let ed = TableEdits {
            deletes: vec![RowDelete {
                key: vec![cv("id", json!(3))],
            }],
            inserts: vec![RowInsert { values: vec![] }],
            ..Default::default()
        };
        let st = build(Engine::Sqlite, &obj(), &table(), &ed).unwrap();
        // Inserts run before deletes.
        assert!(st[0].sql.ends_with("DEFAULT VALUES"), "{}", st[0].sql);
        assert!(!st[0].expect_one);
        assert!(st[1].sql.starts_with("DELETE FROM"));
        assert!(st[1].expect_one);
        let my = build(Engine::Mysql, &obj(), &table(), &ed).unwrap();
        assert!(my[0].sql.ends_with("() VALUES ()"), "{}", my[0].sql);
    }

    #[test]
    fn refuses_tables_without_primary_key_and_wrong_keys() {
        let nopk = info(vec![col("a", "text", false)]);
        let e = build(Engine::Mysql, &obj(), &nopk, &update(json!("x"))).unwrap_err();
        assert!(e.to_string().contains("no primary key"), "{e}");

        let bad_key = TableEdits {
            updates: vec![RowUpdate {
                key: vec![cv("note", json!("x"))],
                set: vec![cv("note", json!("y"))],
            }],
            ..Default::default()
        };
        assert!(build(Engine::Mysql, &obj(), &table(), &bad_key).is_err());

        let unknown = TableEdits {
            updates: vec![RowUpdate {
                key: vec![cv("id", json!(1))],
                set: vec![cv("nope", json!("y"))],
            }],
            ..Default::default()
        };
        let e = build(Engine::Mysql, &obj(), &table(), &unknown).unwrap_err();
        assert!(e.to_string().contains("nope"), "{e}");

        let empty_set = TableEdits {
            updates: vec![RowUpdate {
                key: vec![cv("id", json!(1))],
                set: vec![],
            }],
            ..Default::default()
        };
        assert!(build(Engine::Mysql, &obj(), &table(), &empty_set).is_err());
    }

    #[test]
    fn composite_keys_need_every_column() {
        let t = info(vec![
            col("a", "integer", true),
            col("b", "integer", true),
            col("v", "text", false),
        ]);
        let ed = |key: Vec<ColumnValue>| TableEdits {
            deletes: vec![RowDelete { key }],
            ..Default::default()
        };
        let st = build(
            Engine::Mysql,
            &obj(),
            &t,
            &ed(vec![cv("b", json!(2)), cv("a", json!(1))]),
        )
        .unwrap();
        assert!(
            st[0].sql.ends_with("WHERE `a` = ? AND `b` = ?"),
            "{}",
            st[0].sql
        );
        assert!(build(Engine::Mysql, &obj(), &t, &ed(vec![cv("a", json!(1))])).is_err());
    }
}

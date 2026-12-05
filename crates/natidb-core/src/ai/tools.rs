//! Host-side tools the model can call. They only read metadata; the one exception is
//! sample_values, which runs a SELECT DISTINCT the app builds itself from identifiers that were
//! checked against the table's own metadata. Model text is never interpolated into SQL.

use std::sync::Arc;

use serde_json::{json, Value};
use tokio::sync::OnceCell;

use super::providers::ToolSpec;
use super::validate::dialect_for;
use crate::model::{CompletionSchema, DbObjectRef, Engine, TableInfo};
use crate::sql::guard;
use crate::sql::split::Dialect;
use crate::sql::SqlClient;

const LIST_CAP: usize = 2000;
const FIND_CAP: usize = 200;
const DDL_CAP: usize = 12000;
const SAMPLE_MAX: usize = 50;
const SAMPLE_DEFAULT: usize = 20;
const SAMPLE_VALUE_CHARS: usize = 120;

pub(crate) struct HostTools {
    client: Arc<SqlClient>,
    database: Option<String>,
    allow_samples: bool,
    schema: OnceCell<CompletionSchema>,
}

pub(crate) fn specs(allow_samples: bool) -> Vec<ToolSpec> {
    let mut v = vec![
        ToolSpec {
            name: "list_tables",
            description: "List the table and view names of the bound database. Optional pattern filters by name (case-insensitive substring, % as wildcard).".into(),
            schema: json!({"type":"object","properties":{"pattern":{"type":"string"}}}),
        },
        ToolSpec {
            name: "find_columns",
            description: "Find tables and columns whose column name contains the keyword (case-insensitive).".into(),
            schema: json!({"type":"object","properties":{"keyword":{"type":"string"}},"required":["keyword"]}),
        },
        ToolSpec {
            name: "describe_table",
            description: "Describe one table: columns with type, nullability, key, default, comment and ENUM values, plus indexes, foreign keys and the CREATE TABLE statement.".into(),
            schema: json!({"type":"object","properties":{"table":{"type":"string"}},"required":["table"]}),
        },
    ];
    if allow_samples {
        v.push(ToolSpec {
            name: "sample_values",
            description: "Up to 50 distinct non-null values of one column, to learn labels such as enum values. Table and column must exist.".into(),
            schema: json!({"type":"object","properties":{"table":{"type":"string"},"column":{"type":"string"},"limit":{"type":"integer"}},"required":["table","column"]}),
        });
    }
    v.push(ToolSpec {
        name: "submit_queries",
        description: "Final step: submit the queries for the user to read and run. Each has a title, a description of what it does, the sql (one SELECT/WITH/SHOW/EXPLAIN statement, or one INSERT/UPDATE/DELETE when the request asks to change data), the tables used and the assumptions made.".into(),
        schema: json!({"type":"object","properties":{
            "queries":{"type":"array","items":{"type":"object","properties":{
                "title":{"type":"string"},"description":{"type":"string"},"sql":{"type":"string"},
                "tables":{"type":"array","items":{"type":"string"}},
                "assumptions":{"type":"array","items":{"type":"string"}}},
                "required":["title","description","sql","tables","assumptions"]}},
            "notes":{"type":"string"}},"required":["queries"]}),
    });
    v
}

fn str_arg<'a>(input: &'a Value, key: &str) -> Result<&'a str, String> {
    input
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing string argument `{key}`"))
}

fn matches_pattern(name: &str, pattern: &str) -> bool {
    let name = name.to_lowercase();
    let pattern = pattern.to_lowercase();
    let mut rest = name.as_str();
    for part in pattern.split(['%', '*']).filter(|p| !p.is_empty()) {
        match rest.find(part) {
            Some(i) => rest = &rest[i + part.len()..],
            None => return false,
        }
    }
    true
}

/// Values of an `enum('a','b')` or `set(...)` column type; '' is an escaped quote.
pub(crate) fn enum_values(type_name: &str) -> Option<Vec<String>> {
    let lower = type_name.trim().to_lowercase();
    if !(lower.starts_with("enum(") || lower.starts_with("set(")) {
        return None;
    }
    let body = &type_name.trim()[type_name.trim().find('(')? + 1..];
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_str = false;
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, in_str) {
            ('\'', false) => in_str = true,
            ('\'', true) if chars.peek() == Some(&'\'') => {
                cur.push('\'');
                chars.next();
            }
            ('\'', true) => {
                in_str = false;
                out.push(std::mem::take(&mut cur));
            }
            (c, true) => cur.push(c),
            _ => {}
        }
    }
    Some(out)
}

fn truncate_chars(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n).collect::<String>() + "..."
    }
}

fn quote(engine: Engine, ident: &str) -> String {
    match engine {
        Engine::Postgres | Engine::Sqlite => format!("\"{}\"", ident.replace('"', "\"\"")),
        _ => format!("`{}`", ident.replace('`', "``")),
    }
}

/// Lines of the DDL that declare a foreign key.
fn foreign_keys(ddl: &str) -> Vec<String> {
    ddl.lines()
        .map(|l| l.trim().trim_end_matches(',').to_string())
        .filter(|l| {
            let u = l.to_uppercase();
            u.contains("FOREIGN KEY") || u.contains(" REFERENCES ")
        })
        .collect()
}

impl HostTools {
    pub fn new(client: Arc<SqlClient>, database: Option<String>, allow_samples: bool) -> Self {
        HostTools {
            client,
            database,
            allow_samples,
            schema: OnceCell::new(),
        }
    }

    fn engine(&self) -> Engine {
        self.client.engine
    }

    /// Short progress line for a call.
    pub fn progress_line(name: &str, input: &Value) -> String {
        let arg = |k: &str| truncate_chars(input.get(k).and_then(Value::as_str).unwrap_or(""), 40);
        match name {
            "list_tables" => "Listing tables".into(),
            "find_columns" => format!("Searching columns named {}", arg("keyword")),
            "describe_table" => format!("Reading table {}", arg("table")),
            "sample_values" => format!("Sampling {}.{}", arg("table"), arg("column")),
            "submit_queries" => "Checking the queries".into(),
            _ => "Working".into(),
        }
    }

    /// Runs a tool; Err is the message of an is_error tool result.
    pub async fn call(&self, name: &str, input: &Value) -> Result<String, String> {
        match name {
            "list_tables" => self.list_tables(input).await,
            "find_columns" => self.find_columns(input).await,
            "describe_table" => self.describe_table(input).await,
            "sample_values" if self.allow_samples => self.sample_values(input).await,
            other => Err(format!("unknown tool `{other}`")),
        }
    }

    async fn schema(&self) -> Result<&CompletionSchema, String> {
        self.schema
            .get_or_try_init(|| self.client.completion_schema(self.database.clone()))
            .await
            .map_err(|e| e.to_string())
    }

    /// (schema of the table when it differs from the bound one, name, columns).
    async fn tables(&self) -> Result<Vec<(Option<String>, String, Vec<String>)>, String> {
        let schema = self.schema().await?;
        Ok(schema
            .tables
            .iter()
            .filter(|t| match (&self.database, &t.schema, self.engine()) {
                // Postgres: only the bound schema when there is one.
                (Some(db), Some(s), Engine::Postgres) => s == db,
                _ => true,
            })
            .map(|t| {
                let other = t
                    .schema
                    .clone()
                    .filter(|s| Some(s) != self.database.as_ref());
                (other, t.name.clone(), t.columns.clone())
            })
            .collect())
    }

    fn display(schema: &Option<String>, name: &str) -> String {
        match schema {
            Some(s) => format!("{s}.{name}"),
            None => name.to_string(),
        }
    }

    async fn list_tables(&self, input: &Value) -> Result<String, String> {
        let pattern = input.get("pattern").and_then(Value::as_str).unwrap_or("");
        let all: Vec<String> = self
            .tables()
            .await?
            .iter()
            .map(|(s, n, _)| Self::display(s, n))
            .filter(|n| pattern.is_empty() || matches_pattern(n, pattern))
            .collect();
        let total = all.len();
        let shown: Vec<String> = all.into_iter().take(LIST_CAP).collect();
        Ok(json!({"tables": shown, "total": total, "capped": total > LIST_CAP}).to_string())
    }

    async fn find_columns(&self, input: &Value) -> Result<String, String> {
        let keyword = str_arg(input, "keyword")?.trim().to_lowercase();
        if keyword.is_empty() {
            return Err("keyword must not be empty".into());
        }
        let mut found = Vec::new();
        let mut total = 0usize;
        for (s, n, cols) in self.tables().await? {
            let hits: Vec<&String> = cols
                .iter()
                .filter(|c| c.to_lowercase().contains(&keyword))
                .collect();
            for c in hits {
                total += 1;
                if found.len() < FIND_CAP {
                    found.push(json!({"table": Self::display(&s, &n), "column": c}));
                }
            }
        }
        Ok(json!({"matches": found, "total": total, "capped": total > FIND_CAP}).to_string())
    }

    /// The table the model named, resolved against the real table list.
    async fn resolve_table(&self, name: &str) -> Result<(Option<String>, String), String> {
        let wanted = name.trim().to_lowercase();
        let tables = self.tables().await?;
        tables
            .iter()
            .find(|(s, n, _)| Self::display(s, n).to_lowercase() == wanted)
            .or_else(|| tables.iter().find(|(_, n, _)| n.to_lowercase() == wanted))
            .map(|(s, n, _)| (s.clone(), n.clone()))
            .ok_or_else(|| {
                format!("table `{name}` does not exist; call list_tables or find_columns")
            })
    }

    fn object(&self, schema: Option<String>, name: String) -> DbObjectRef {
        match self.engine() {
            Engine::Postgres => DbObjectRef {
                database: None,
                schema: schema.or_else(|| self.database.clone()),
                name,
            },
            Engine::Sqlite => DbObjectRef {
                database: None,
                schema: None,
                name,
            },
            _ => DbObjectRef {
                database: schema.or_else(|| self.database.clone()),
                schema: None,
                name,
            },
        }
    }

    async fn info(&self, table: &str) -> Result<TableInfo, String> {
        let (schema, name) = self.resolve_table(table).await?;
        self.client
            .describe_table(self.object(schema, name))
            .await
            .map_err(|e| e.to_string())
    }

    /// Postgres enum labels per type name, read with a query built from catalog names.
    async fn pg_enums(&self, info: &TableInfo) -> std::collections::HashMap<String, Vec<String>> {
        let mut map = std::collections::HashMap::new();
        if self.engine() != Engine::Postgres {
            return map;
        }
        let mut types: Vec<String> = info
            .columns
            .iter()
            .map(|c| {
                c.type_name
                    .trim_end_matches("[]")
                    .rsplit('.')
                    .next()
                    .unwrap_or("")
                    .trim_matches('"')
                    .to_string()
            })
            .filter(|t| !t.is_empty() && t.chars().all(|c| c.is_alphanumeric() || c == '_'))
            .collect();
        types.sort();
        types.dedup();
        if types.is_empty() {
            return map;
        }
        let list = types
            .iter()
            .map(|t| format!("'{t}'"))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "SELECT t.typname::text, e.enumlabel::text FROM pg_enum e JOIN pg_type t ON t.oid = e.enumtypid \
             WHERE t.typname IN ({list}) ORDER BY t.typname, e.enumsortorder"
        );
        if let Ok(rows) = self.read_rows(&sql, 500).await {
            for r in rows {
                if let (Some(t), Some(l)) = (
                    r.first().and_then(Value::as_str),
                    r.get(1).and_then(Value::as_str),
                ) {
                    map.entry(t.to_string())
                        .or_insert_with(Vec::new)
                        .push(l.to_string());
                }
            }
        }
        map
    }

    /// Runs an app-built statement on the metadata pool in a read-only transaction.
    async fn read_rows(&self, sql: &str, limit: u32) -> Result<Vec<Vec<Value>>, String> {
        let dialect: Dialect = dialect_for(self.engine());
        guard::check_read_only(&[sql.to_string()], dialect).map_err(|(_, m)| m)?;
        self.client
            .read_meta_rows(sql, limit, self.database.as_deref())
            .await
            .map_err(|e| e.to_string())
    }

    async fn describe_table(&self, input: &Value) -> Result<String, String> {
        let info = self.info(str_arg(input, "table")?).await?;
        let pg = self.pg_enums(&info).await;
        let columns: Vec<Value> = info
            .columns
            .iter()
            .map(|c| {
                let mut v = json!({
                    "name": c.name, "type": c.type_name, "nullable": c.nullable,
                    "primaryKey": c.primary_key, "default": c.default, "comment": c.comment,
                });
                let key = c
                    .type_name
                    .trim_end_matches("[]")
                    .rsplit('.')
                    .next()
                    .unwrap_or("")
                    .trim_matches('"');
                if let Some(e) = enum_values(&c.type_name).or_else(|| pg.get(key).cloned()) {
                    v["enumValues"] = json!(e);
                }
                v
            })
            .collect();
        let indexes: Vec<Value> = info
            .indexes
            .iter()
            .map(|i| json!({"name": i.name, "columns": i.columns, "unique": i.unique, "primary": i.primary}))
            .collect();
        let mut out = json!({
            "table": info.object.name, "columns": columns, "indexes": indexes,
            "rowEstimate": info.row_estimate,
        });
        if let Some(ddl) = &info.ddl {
            out["foreignKeys"] = json!(foreign_keys(ddl));
            out["ddl"] = json!(truncate_chars(ddl, DDL_CAP));
            out["ddlTruncated"] = json!(ddl.chars().count() > DDL_CAP);
        }
        Ok(out.to_string())
    }

    async fn sample_values(&self, input: &Value) -> Result<String, String> {
        let info = self.info(str_arg(input, "table")?).await?;
        let wanted = str_arg(input, "column")?.trim().to_lowercase();
        let column = info
            .columns
            .iter()
            .find(|c| c.name.to_lowercase() == wanted)
            .ok_or_else(|| {
                format!(
                    "column `{}` does not exist in table {}",
                    str_arg(input, "column").unwrap_or(""),
                    info.object.name
                )
            })?;
        let limit = input
            .get("limit")
            .and_then(Value::as_u64)
            .map_or(SAMPLE_DEFAULT, |n| n as usize)
            .clamp(1, SAMPLE_MAX);
        let engine = self.engine();
        let col = quote(engine, &column.name);
        let table = match (&info.object.schema, &info.object.database) {
            (Some(s), _) => format!("{}.{}", quote(engine, s), quote(engine, &info.object.name)),
            (None, Some(d)) if engine != Engine::Sqlite => {
                format!("{}.{}", quote(engine, d), quote(engine, &info.object.name))
            }
            _ => quote(engine, &info.object.name),
        };
        let sql =
            format!("SELECT DISTINCT {col} FROM {table} WHERE {col} IS NOT NULL LIMIT {limit}");
        // The metadata path enforces the 5 s limit on the server and drops its own connection;
        // the editor connection is never touched.
        let rows = self.read_rows(&sql, SAMPLE_MAX as u32).await?;
        let values: Vec<String> = rows
            .iter()
            .filter_map(|r| r.first())
            .filter(|v| !v.is_null())
            .take(limit)
            .map(|v| {
                truncate_chars(
                    &v.as_str().map_or_else(|| v.to_string(), str::to_string),
                    SAMPLE_VALUE_CHARS,
                )
            })
            .collect();
        Ok(json!({"table": info.object.name, "column": column.name, "values": values}).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_enum_values() {
        assert_eq!(
            enum_values("enum('a','b','it''s')"),
            Some(vec!["a".into(), "b".into(), "it's".into()])
        );
        assert_eq!(enum_values("set('x')"), Some(vec!["x".into()]));
        assert_eq!(enum_values("varchar(20)"), None);
    }

    #[test]
    fn pattern_matching() {
        assert!(matches_pattern("User_Videos", "video"));
        assert!(matches_pattern("user_videos", "user%videos"));
        assert!(!matches_pattern("users", "videos"));
    }

    #[test]
    fn quoting() {
        assert_eq!(quote(Engine::Mysql, "a`b"), "`a``b`");
        assert_eq!(quote(Engine::Postgres, "a\"b"), "\"a\"\"b\"");
    }
}

//! Shared wire types. Mirrored one to one in `src/lib/api/types.ts`.
//! Everything is camelCase on the wire; tagged enums use the tag named in the contract.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Cell values are JSON scalars: null, bool, number, string. Bytes become "0x..." hex.
pub type Cell = serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Engine {
    Mysql,
    Mariadb,
    Postgres,
    Sqlite,
    Redis,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionConfig {
    /// UUID v4; empty on save means "assign one".
    pub id: String,
    pub name: String,
    pub engine: Engine,
    /// "#rrggbb"
    pub color: Option<String>,
    pub folder: Option<String>,
    pub host: String,
    pub port: u16,
    pub database: Option<String>,
    pub username: Option<String>,
    pub sqlite_path: Option<String>,
    pub redis_db: Option<u8>,
    pub ssh: Option<SshConfig>,
    pub tls: TlsConfig,
    pub read_only: bool,
    /// RFC 3339
    pub created_at: String,
    /// RFC 3339
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth: SshAuth,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SshAuth {
    Password,
    KeyFile { path: String },
    Agent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TlsConfig {
    pub mode: TlsMode,
    pub ca_cert_path: Option<String>,
    pub client_cert_path: Option<String>,
    pub client_key_path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TlsMode {
    Disable,
    Prefer,
    Require,
    VerifyCa,
    VerifyFull,
}

/// Write-only secrets from the UI. `None` keeps the stored value, `Some("")` deletes it.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretsInput {
    pub password: Option<String>,
    pub ssh_password: Option<String>,
    pub ssh_key_passphrase: Option<String>,
}

impl std::fmt::Debug for SecretsInput {
    // Never print secret material.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretsInput(..)")
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretsPresence {
    pub password: bool,
    pub ssh_password: bool,
    pub ssh_key_passphrase: bool,
}

/// Secrets resolved from the keychain for one connect. Internal: never serialized to the UI.
#[derive(Clone, Default)]
pub struct ResolvedSecrets {
    pub password: Option<String>,
    pub ssh_password: Option<String>,
    pub ssh_key_passphrase: Option<String>,
}

impl std::fmt::Debug for ResolvedSecrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ResolvedSecrets(..)")
    }
}

/// Where the engine client must actually connect (the tunnel's local end, or the config host).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub session_id: String,
    pub connection_id: String,
    pub engine: Engine,
    pub server_version: String,
    /// A warning the UI should show for this session (e.g. Redis TLS `prefer` through a tunnel
    /// connected in plaintext). Absent when there is nothing to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
}

/// Result of `test_connection`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestResult {
    pub ok: bool,
    pub server_version: Option<String>,
    pub message: Option<String>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Column {
    pub name: String,
    pub type_name: String,
}

/// One page of a streamed result. Values over 64 KiB are cut and `truncated` is set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub rows: Vec<Vec<Cell>>,
    pub done: bool,
    pub truncated: bool,
}

/// One column of a table viewer sort.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableSort {
    pub column: String,
    pub desc: bool,
}

/// A LIMIT/OFFSET page of a table (the table viewer; never held on the editor connection).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TablePageRequest {
    pub object: DbObjectRef,
    /// The user's WHERE text, without the keyword.
    pub filter: Option<String>,
    pub sort: Vec<TableSort>,
    pub offset: u64,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TablePage {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Cell>>,
    pub has_more: bool,
    pub truncated: bool,
    pub elapsed_ms: u64,
    /// True when no total order was available (no primary key and no usable row identifier), so
    /// rows may repeat or skip between pages while the table changes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unstable_order: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum StatementResult {
    Rows {
        query_id: String,
        sql: String,
        columns: Vec<Column>,
        first_page: Page,
        elapsed_ms: u64,
    },
    Affected {
        sql: String,
        rows_affected: u64,
        elapsed_ms: u64,
    },
    Error {
        sql: String,
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DbObjectRef {
    pub database: Option<String>,
    pub schema: Option<String>,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ObjectKind {
    Database,
    Schema,
    Table,
    View,
    MaterializedView,
    Function,
    Procedure,
    Sequence,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DbObject {
    pub kind: ObjectKind,
    pub name: String,
    pub schema: Option<String>,
    pub database: Option<String>,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnInfo {
    pub name: String,
    pub type_name: String,
    pub nullable: bool,
    pub default: Option<String>,
    pub primary_key: bool,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexInfo {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
    pub primary: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableInfo {
    pub object: DbObjectRef,
    pub columns: Vec<ColumnInfo>,
    pub indexes: Vec<IndexInfo>,
    pub row_estimate: Option<i64>,
    pub ddl: Option<String>,
}

/// One column and the value it holds or should hold (JSON scalar, bound as a parameter).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnValue {
    pub column: String,
    pub value: Cell,
}

/// UPDATE of one row: `key` holds every primary key column of the row as loaded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowUpdate {
    pub key: Vec<ColumnValue>,
    pub set: Vec<ColumnValue>,
}

/// INSERT of one row; omitted columns take their server default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowInsert {
    pub values: Vec<ColumnValue>,
}

/// DELETE of one row by primary key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowDelete {
    pub key: Vec<ColumnValue>,
}

/// Pending changes of the table viewer; applied updates first, then inserts, then deletes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableEdits {
    #[serde(default)]
    pub updates: Vec<RowUpdate>,
    #[serde(default)]
    pub inserts: Vec<RowInsert>,
    #[serde(default)]
    pub deletes: Vec<RowDelete>,
}

/// The statement that made `apply_table_edits` roll back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementFailure {
    /// Zero-based position in the generated statement list (updates, then inserts, then deletes,
    /// each in the order the edits were given).
    pub index: u32,
    /// Statements that ran successfully before this one (always `index`). They stay saved only
    /// on a non-transactional engine (the message says so); elsewhere everything was rolled back.
    pub applied: u32,
    /// The statement with its values rendered for reading (never what was executed verbatim).
    pub statement: String,
    pub message: String,
}

/// Outcome of `apply_table_edits`: all statements committed, or everything rolled back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyResult {
    pub ok: bool,
    /// Statements that ran (all of them when `ok`).
    pub statements: u32,
    pub rows_affected: u64,
    pub failure: Option<StatementFailure>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletionTable {
    pub schema: Option<String>,
    pub name: String,
    pub columns: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletionSchema {
    pub tables: Vec<CompletionTable>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisKey {
    pub key: String,
    pub kind: String,
    /// Seconds; -1 = no expiry, -2 = missing.
    pub ttl: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisScan {
    pub cursor: String,
    pub keys: Vec<RedisKey>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamEntry {
    pub id: String,
    pub fields: Vec<(String, String)>,
}

/// Collections are capped at 1000 items; `total` is the real size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RedisValue {
    String {
        value: String,
        /// True when only the first part of a very large value is returned.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        truncated: bool,
        /// Real byte length; set only when `truncated`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total_len: Option<u64>,
    },
    Hash {
        entries: Vec<(String, String)>,
        total: u64,
    },
    List {
        items: Vec<String>,
        total: u64,
    },
    Set {
        members: Vec<String>,
        total: u64,
    },
    #[serde(rename = "zset")]
    ZSet {
        members: Vec<(String, f64)>,
        total: u64,
    },
    Stream {
        entries: Vec<StreamEntry>,
        total: u64,
    },
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptFile {
    pub path: String,
    pub name: String,
    pub connection_id: Option<String>,
    /// Database (MySQL/MariaDB) or schema (Postgres) the script runs in; absent when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    pub modified_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceState {
    pub tabs: Vec<TabState>,
    pub active_tab: Option<String>,
    pub sidebar_width: u32,
    pub theme: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabState {
    pub id: String,
    /// "sql" | "table" | "redis"
    pub kind: String,
    pub path: Option<String>,
    pub connection_id: Option<String>,
    pub cursor: Option<u32>,
    pub scroll_top: Option<u32>,
    pub object: Option<DbObjectRef>,
    /// Database or schema of a "sql" tab; absent in workspaces saved before it existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeDef {
    pub id: String,
    pub name: String,
    /// "dark" | "light"
    pub kind: String,
    pub colors: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    pub connection_id: String,
    pub sql: String,
    pub executed_at: String,
    pub elapsed_ms: u64,
    pub ok: bool,
    pub rows: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn to(v: &impl Serialize) -> serde_json::Value {
        serde_json::to_value(v).unwrap()
    }

    #[test]
    fn engine_names() {
        assert_eq!(to(&Engine::Mysql), json!("mysql"));
        assert_eq!(to(&Engine::Mariadb), json!("mariadb"));
        assert_eq!(to(&Engine::Postgres), json!("postgres"));
        assert_eq!(to(&Engine::Sqlite), json!("sqlite"));
        assert_eq!(to(&Engine::Redis), json!("redis"));
    }

    #[test]
    fn tls_modes_are_camel_case() {
        assert_eq!(to(&TlsMode::Disable), json!("disable"));
        assert_eq!(to(&TlsMode::Prefer), json!("prefer"));
        assert_eq!(to(&TlsMode::Require), json!("require"));
        assert_eq!(to(&TlsMode::VerifyCa), json!("verifyCa"));
        assert_eq!(to(&TlsMode::VerifyFull), json!("verifyFull"));
    }

    #[test]
    fn ssh_auth_is_tagged_by_kind() {
        assert_eq!(to(&SshAuth::Password), json!({"kind": "password"}));
        assert_eq!(to(&SshAuth::Agent), json!({"kind": "agent"}));
        assert_eq!(
            to(&SshAuth::KeyFile { path: "/k".into() }),
            json!({"kind": "keyFile", "path": "/k"})
        );
    }

    #[test]
    fn object_kinds() {
        assert_eq!(to(&ObjectKind::MaterializedView), json!("materializedView"));
        assert_eq!(to(&ObjectKind::Database), json!("database"));
    }

    #[test]
    fn statement_result_shapes() {
        let rows = StatementResult::Rows {
            query_id: "q".into(),
            sql: "select 1".into(),
            columns: vec![Column {
                name: "a".into(),
                type_name: "INT".into(),
            }],
            first_page: Page {
                rows: vec![vec![json!(1)]],
                done: true,
                truncated: false,
            },
            elapsed_ms: 3,
        };
        assert_eq!(
            to(&rows),
            json!({"kind": "rows", "queryId": "q", "sql": "select 1",
                   "columns": [{"name": "a", "typeName": "INT"}],
                   "firstPage": {"rows": [[1]], "done": true, "truncated": false},
                   "elapsedMs": 3})
        );
        let aff = StatementResult::Affected {
            sql: "x".into(),
            rows_affected: 2,
            elapsed_ms: 1,
        };
        assert_eq!(
            to(&aff),
            json!({"kind": "affected", "sql": "x", "rowsAffected": 2, "elapsedMs": 1})
        );
        let err = StatementResult::Error {
            sql: "x".into(),
            message: "boom".into(),
        };
        assert_eq!(
            to(&err),
            json!({"kind": "error", "sql": "x", "message": "boom"})
        );
    }

    #[test]
    fn redis_value_tags() {
        assert_eq!(
            to(&RedisValue::String {
                value: "v".into(),
                truncated: false,
                total_len: None
            }),
            json!({"kind": "string", "value": "v"})
        );
        assert_eq!(
            to(&RedisValue::Hash {
                entries: vec![("a".into(), "b".into())],
                total: 1
            }),
            json!({"kind": "hash", "entries": [["a", "b"]], "total": 1})
        );
        assert_eq!(
            to(&RedisValue::List {
                items: vec!["x".into()],
                total: 1
            }),
            json!({"kind": "list", "items": ["x"], "total": 1})
        );
        assert_eq!(
            to(&RedisValue::Set {
                members: vec!["x".into()],
                total: 1
            }),
            json!({"kind": "set", "members": ["x"], "total": 1})
        );
        assert_eq!(
            to(&RedisValue::ZSet {
                members: vec![("m".into(), 1.5)],
                total: 1
            }),
            json!({"kind": "zset", "members": [["m", 1.5]], "total": 1})
        );
        assert_eq!(
            to(&RedisValue::Stream {
                entries: vec![StreamEntry {
                    id: "1-0".into(),
                    fields: vec![("f".into(), "v".into())]
                }],
                total: 1
            }),
            json!({"kind": "stream", "entries": [{"id": "1-0", "fields": [["f", "v"]]}], "total": 1})
        );
        assert_eq!(to(&RedisValue::None), json!({"kind": "none"}));
    }

    #[test]
    fn secrets_use_camel_case() {
        let s: SecretsInput = serde_json::from_value(json!({"sshPassword": "p"})).unwrap();
        assert_eq!(s.ssh_password.as_deref(), Some("p"));
        assert!(s.password.is_none());
        assert_eq!(
            to(&SecretsPresence {
                password: true,
                ssh_password: false,
                ssh_key_passphrase: true
            }),
            json!({"password": true, "sshPassword": false, "sshKeyPassphrase": true})
        );
    }

    #[test]
    fn connection_config_round_trip_with_ssh_key_and_verify_ca() {
        let cfg = ConnectionConfig {
            id: "6f1c5a3e-0000-4000-8000-000000000001".into(),
            name: "prod".into(),
            engine: Engine::Postgres,
            color: Some("#ff0000".into()),
            folder: Some("work".into()),
            host: "db.internal".into(),
            port: 5432,
            database: Some("app".into()),
            username: Some("nati".into()),
            sqlite_path: None,
            redis_db: None,
            ssh: Some(SshConfig {
                host: "bastion".into(),
                port: 22,
                username: "ops".into(),
                auth: SshAuth::KeyFile {
                    path: "/home/ops/.ssh/id_ed25519".into(),
                },
            }),
            tls: TlsConfig {
                mode: TlsMode::VerifyCa,
                ca_cert_path: Some("/certs/ca.pem".into()),
                client_cert_path: Some("/certs/client.pem".into()),
                client_key_path: Some("/certs/client.key".into()),
            },
            read_only: true,
            created_at: "2026-12-04T00:00:00Z".into(),
            updated_at: "2026-12-04T00:00:00Z".into(),
        };
        let v = to(&cfg);
        assert_eq!(
            v["ssh"]["auth"],
            json!({"kind": "keyFile", "path": "/home/ops/.ssh/id_ed25519"})
        );
        assert_eq!(v["tls"]["mode"], json!("verifyCa"));
        assert_eq!(v["tls"]["caCertPath"], json!("/certs/ca.pem"));
        assert_eq!(v["readOnly"], json!(true));
        assert_eq!(v["sqlitePath"], json!(null));
        let back: ConnectionConfig = serde_json::from_value(v).unwrap();
        assert_eq!(back, cfg);
    }

    #[test]
    fn workspace_and_theme_shapes() {
        let w = WorkspaceState {
            tabs: vec![TabState {
                id: "t1".into(),
                kind: "sql".into(),
                path: Some("/s/a.sql".into()),
                connection_id: None,
                cursor: Some(4),
                scroll_top: None,
                object: None,
                database: None,
            }],
            active_tab: Some("t1".into()),
            sidebar_width: 280,
            theme: "natidb-dark".into(),
        };
        let v = to(&w);
        assert_eq!(v["activeTab"], json!("t1"));
        assert_eq!(v["sidebarWidth"], json!(280));
        assert_eq!(v["tabs"][0]["connectionId"], json!(null));
        assert_eq!(v["tabs"][0]["scrollTop"], json!(null));
        // Workspaces saved before the database field existed still load.
        assert!(v["tabs"][0].get("database").is_none());
        let old: WorkspaceState = serde_json::from_value(v).unwrap();
        assert_eq!(old.tabs[0].database, None);
    }
}

// ---------------------------------------------------------------------------
// AI query assistant. The agent reads schema metadata (and, when the user opts
// in per connection, up to 50 distinct values of a column through a query the
// app builds itself) and returns read-only SQL that the UI inserts into the
// script. Nothing it produces is ever executed.
// ---------------------------------------------------------------------------

/// Which API speaks for the agent. `Compatible` is any OpenAI-compatible
/// endpoint with a custom base URL (Groq, OpenRouter, Ollama...).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AiProvider {
    Anthropic,
    Openai,
    Xai,
    Compatible,
}

/// Keychain slots for AI keys. `Groq` is only used for voice transcription.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AiKeyName {
    Anthropic,
    Openai,
    Xai,
    Compatible,
    Groq,
}

/// Which keys are stored. Values never leave the keychain.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiKeyPresence {
    pub anthropic: bool,
    pub openai: bool,
    pub xai: bool,
    pub compatible: bool,
    pub groq: bool,
}

/// Provider + model for one request. An empty `model` means the provider default.
/// `base_url` is required for `Compatible` and ignored otherwise.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConfig {
    pub provider: AiProvider,
    pub model: String,
    pub base_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiTestResult {
    pub ok: bool,
    /// Model that answered, or the provider's error text.
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiGenerateRequest {
    /// Client-chosen id; progress events and `ai_cancel` use it.
    pub request_id: String,
    pub session_id: String,
    /// Database (MySQL) or schema (Postgres) the script is bound to.
    pub database: Option<String>,
    pub prompt: String,
    pub config: AiConfig,
    /// Offer the sample-values tool (per-connection opt-in, off by default).
    pub allow_samples: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiQuery {
    pub title: String,
    pub description: String,
    pub sql: String,
    pub tables: Vec<String>,
    pub assumptions: Vec<String>,
    /// True for a data change (INSERT/UPDATE/DELETE); its header carries a warning. Never run.
    pub writes: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiRejectedQuery {
    pub title: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiResult {
    /// Queries that passed the read-only validator.
    pub queries: Vec<AiQuery>,
    /// Queries dropped because they would write or could not be parsed.
    pub rejected: Vec<AiRejectedQuery>,
    /// Ready-to-insert SQL: each accepted query under its header comment block.
    pub text: String,
    pub notes: Option<String>,
}

/// Payload of the `ai-progress` Tauri event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiProgress {
    pub request_id: String,
    /// Short human line, e.g. "Reading table videos".
    pub message: String,
}

/// Speech-to-text service for voice notes (OpenAI-compatible /audio/transcriptions).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TranscriptionProvider {
    Openai,
    Groq,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiTranscribeRequest {
    pub provider: TranscriptionProvider,
    /// Base64 audio as recorded by the webview.
    pub audio_base64: String,
    /// e.g. "audio/webm" or "audio/mp4".
    pub mime: String,
    /// ISO-639-1 hint; None lets the service detect it.
    pub language: Option<String>,
}

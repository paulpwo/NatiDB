//! Shared helpers for the T3 integration tests. Skipped unless NATIDB_IT=1.
#![allow(dead_code)]

use std::path::PathBuf;

use natidb_core::model::{
    Cell, ConnectionConfig, Endpoint, Engine, ResolvedSecrets, StatementResult, TlsConfig, TlsMode,
};
use natidb_core::sql::SqlClient;

/// True when integration tests were asked for.
pub fn enabled() -> bool {
    std::env::var("NATIDB_IT").is_ok_and(|v| v == "1")
}

/// Early-returns from the test when integration tests are off.
#[macro_export]
macro_rules! it_only {
    () => {
        if !common_t3::enabled() {
            eprintln!("skipped: set NATIDB_IT=1 to run");
            return;
        }
    };
}

pub fn dev_dir() -> PathBuf {
    std::env::var("NATIDB_DEV_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../dev"))
}

pub fn config(engine: Engine, port: u16) -> ConnectionConfig {
    ConnectionConfig {
        id: "t3-test".into(),
        name: "t3".into(),
        engine,
        color: None,
        folder: None,
        host: "127.0.0.1".into(),
        port,
        database: Some("natidb".into()),
        username: Some("natidb".into()),
        sqlite_path: None,
        redis_db: None,
        ssh: None,
        tls: TlsConfig {
            mode: TlsMode::Disable,
            ca_cert_path: None,
            client_cert_path: None,
            client_key_path: None,
        },
        read_only: false,
        created_at: "2026-01-01T00:00:00Z".into(),
        updated_at: "2026-01-01T00:00:00Z".into(),
    }
}

pub fn secrets() -> ResolvedSecrets {
    ResolvedSecrets {
        password: Some("natidb".into()),
        ..Default::default()
    }
}

/// One database under test.
#[derive(Clone)]
pub struct Target {
    pub name: &'static str,
    pub config: ConnectionConfig,
    /// Keeps the SQLite temp dir alive.
    pub _dir: Option<std::sync::Arc<tempfile::TempDir>>,
}

impl Target {
    pub async fn connect(&self) -> SqlClient {
        let ep = Endpoint {
            host: self.config.host.clone(),
            port: self.config.port,
        };
        SqlClient::connect(&self.config, &secrets(), &ep)
            .await
            .unwrap_or_else(|e| panic!("{}: connect failed: {e}", self.name))
    }

    pub fn read_only(&self) -> Target {
        let mut t = self.clone();
        t.config.read_only = true;
        t
    }

    pub fn engine(&self) -> Engine {
        self.config.engine
    }
}

/// A fresh SQLite file with one seed table, created outside the client (which never creates files).
pub async fn sqlite_target() -> Target {
    use sqlx::sqlite::SqliteConnectOptions;
    use sqlx::{Connection, Executor};
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("t3.db");
    let opts = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true);
    let mut conn = sqlx::SqliteConnection::connect_with(&opts)
        .await
        .expect("create sqlite");
    conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(
        "CREATE TABLE seed (id INTEGER)".to_string(),
    )))
    .await
    .expect("seed");
    conn.close().await.ok();
    let mut cfg = config(Engine::Sqlite, 0);
    cfg.sqlite_path = Some(path.to_string_lossy().into_owned());
    cfg.host = String::new();
    cfg.database = None;
    cfg.username = None;
    Target {
        name: "sqlite",
        config: cfg,
        _dir: Some(std::sync::Arc::new(dir)),
    }
}

pub async fn all_targets() -> Vec<Target> {
    vec![
        Target {
            name: "mysql",
            config: config(Engine::Mysql, 13306),
            _dir: None,
        },
        Target {
            name: "mariadb",
            config: config(Engine::Mariadb, 13307),
            _dir: None,
        },
        Target {
            name: "postgres",
            config: config(Engine::Postgres, 15432),
            _dir: None,
        },
        sqlite_target().await,
    ]
}

pub fn tls_target(mode: TlsMode, client_cert: bool) -> Target {
    let certs = dev_dir().join("certs");
    let mut cfg = config(Engine::Postgres, 15433);
    cfg.host = "localhost".into();
    cfg.tls = TlsConfig {
        mode,
        ca_cert_path: Some(certs.join("ca.crt").to_string_lossy().into_owned()),
        client_cert_path: client_cert
            .then(|| certs.join("client.crt").to_string_lossy().into_owned()),
        client_key_path: client_cert
            .then(|| certs.join("client.key").to_string_lossy().into_owned()),
    };
    Target {
        name: "postgres-tls",
        config: cfg,
        _dir: None,
    }
}

/// Runs one execution and returns its results, panicking on a transport error.
pub async fn run(client: &SqlClient, sql: &str) -> Vec<StatementResult> {
    client
        .execute(sql, 100, false)
        .await
        .unwrap_or_else(|e| panic!("execute {sql:?}: {e}"))
}

/// Runs a script that must produce no Error results.
pub async fn run_ok(client: &SqlClient, sql: &str) -> Vec<StatementResult> {
    let out = run(client, sql).await;
    for r in &out {
        if let StatementResult::Error { sql, message } = r {
            panic!("statement failed: {sql}: {message}");
        }
    }
    out
}

/// First page of a Rows result, panicking if the statement did not return rows.
pub fn rows(r: &StatementResult) -> &Vec<Vec<Cell>> {
    match r {
        StatementResult::Rows { first_page, .. } => &first_page.rows,
        other => panic!("expected Rows, got {other:?}"),
    }
}

//! Shared helpers for the T2 integration tests.
#![allow(dead_code)]

use std::path::PathBuf;

use natidb_core::model::{ConnectionConfig, Engine, TlsConfig, TlsMode};
use natidb_core::secrets::SecretStore;
use natidb_core::{AppPaths, Core};

/// Integration tests that need the docker dev stack run only with NATIDB_IT=1.
pub fn it_enabled() -> bool {
    std::env::var("NATIDB_IT")
        .map(|v| v == "1")
        .unwrap_or(false)
}

/// Logs a skip line and returns true when the integration stack is not enabled.
pub fn skip_without_it(name: &str) -> bool {
    if it_enabled() {
        return false;
    }
    eprintln!("skipping {name}: set NATIDB_IT=1 to run against the dev stack");
    true
}

/// Dev dir with certs and ssh keys (default: <workspace root>/dev).
pub fn dev_dir() -> PathBuf {
    match std::env::var("NATIDB_DEV_DIR") {
        Ok(v) if !v.is_empty() => PathBuf::from(v),
        _ => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../dev"),
    }
}

/// A Core rooted in a scratch dir, with an in-memory secret store (never the real keychain).
pub fn test_core(root: &std::path::Path) -> Core {
    let mut core = Core::new(AppPaths::new(root.join("config"), root.join("data")));
    core.paths.ensure().unwrap();
    core.secrets = SecretStore::in_memory();
    core
}

pub fn mysql_config(name: &str) -> ConnectionConfig {
    ConnectionConfig {
        id: String::new(),
        name: name.into(),
        engine: Engine::Mysql,
        color: Some("#ff0000".into()),
        folder: None,
        host: "db.internal".into(),
        port: 3306,
        database: Some("app".into()),
        username: Some("root".into()),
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
        created_at: String::new(),
        updated_at: String::new(),
    }
}

//! Helpers for the T7 end-to-end tests (public Core API only).
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::path::Path;

use natidb_core::model::{
    Cell, ConnectionConfig, Engine, SecretsInput, SshAuth, SshConfig, StatementResult, TlsConfig,
    TlsMode,
};

pub const BASTION_PORT: u16 = 12222;

pub fn base(name: &str, engine: Engine, host: &str, port: u16) -> ConnectionConfig {
    ConnectionConfig {
        id: String::new(),
        name: name.into(),
        engine,
        color: Some("#2266cc".into()),
        folder: None,
        host: host.into(),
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
        created_at: String::new(),
        updated_at: String::new(),
    }
}

pub fn bastion(auth: SshAuth) -> SshConfig {
    SshConfig {
        host: "127.0.0.1".into(),
        port: BASTION_PORT,
        username: "natidb".into(),
        auth,
    }
}

pub fn key_auth(dev: &Path, file: &str) -> SshAuth {
    SshAuth::KeyFile {
        path: dev.join("ssh").join(file).to_string_lossy().into_owned(),
    }
}

pub fn pw(password: &str) -> SecretsInput {
    SecretsInput {
        password: Some(password.into()),
        ..Default::default()
    }
}

/// First page of the first statement, which must be a row set.
pub fn first_rows(results: &[StatementResult]) -> (&[natidb_core::model::Column], &[Vec<Cell>]) {
    match &results[0] {
        StatementResult::Rows {
            columns,
            first_page,
            ..
        } => (columns, &first_page.rows),
        other => panic!("expected rows, got {other:?}"),
    }
}

/// Loopback TCP ports this process is listening on (SSH tunnels bind 127.0.0.1:0).
pub fn listening_ports() -> BTreeSet<u16> {
    let out = std::process::Command::new("lsof")
        .args([
            "-nP",
            "-a",
            "-p",
            &std::process::id().to_string(),
            "-iTCP",
            "-sTCP:LISTEN",
            "-Fn",
        ])
        .output()
        .expect("lsof");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.strip_prefix('n'))
        .filter_map(|n| n.rsplit(':').next()?.parse().ok())
        .collect()
}

pub fn port_open(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        std::time::Duration::from_millis(300),
    )
    .is_ok()
}

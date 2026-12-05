//! End-to-end tests through the public Core API only (T7). Need NATIDB_IT=1 and the dev stack.

mod common;
mod common_t7;

use std::time::Duration;

use natidb_core::model::*;
use natidb_core::CoreError;
use tokio::sync::Mutex;

use common::{dev_dir, skip_without_it, test_core};
use common_t7::*;

/// Tunnel tests watch this process's listening ports, so they must not overlap.
static SERIAL: Mutex<()> = Mutex::const_new(());

fn cell_true(c: &Cell) -> bool {
    match c {
        Cell::Bool(b) => *b,
        Cell::String(s) => s == "t" || s == "true",
        Cell::Number(n) => n.as_i64() == Some(1),
        _ => false,
    }
}

// a. MySQL through the bastion with SSH password auth.
#[tokio::test]
async fn mysql_via_bastion_script_paging_metadata_and_tunnel_cleanup() {
    if skip_without_it("mysql_via_bastion_script_paging_metadata_and_tunnel_cleanup") {
        return;
    }
    let _g = SERIAL.lock().await;
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());

    let mut cfg = base("t7-mysql-ssh", Engine::Mysql, "mysql", 3306);
    cfg.ssh = Some(bastion(SshAuth::Password));
    let saved = core
        .save_connection(
            cfg,
            SecretsInput {
                password: Some("natidb".into()),
                ssh_password: Some("natidb".into()),
                ssh_key_passphrase: None,
            },
        )
        .await
        .unwrap();
    // Secrets never reach connections.json.
    let json = std::fs::read_to_string(core.paths.config_dir.join("connections.json")).unwrap();
    assert!(
        !json.contains("sshPassword") && !json.contains("\"password\":"),
        "{json}"
    );
    assert!(!json.contains("Passphrase"), "{json}");

    let before = listening_ports();
    let session = core.connect(&saved.id).await.unwrap();
    assert_eq!(session.engine, Engine::Mysql);
    let during = listening_ports();
    let tunnel_ports: Vec<u16> = during.difference(&before).copied().collect();
    assert_eq!(
        tunnel_ports.len(),
        1,
        "one tunnel port expected: {tunnel_ports:?}"
    );
    assert!(port_open(tunnel_ports[0]));

    let mut script = String::from(
        "DROP TABLE IF EXISTS t7_rows;\n\
         CREATE TABLE t7_rows (id INT PRIMARY KEY, label VARCHAR(40) NOT NULL, note TEXT);\n\
         INSERT INTO t7_rows (id, label) VALUES ",
    );
    for i in 1..=2000 {
        if i > 1 {
            script.push(',');
        }
        script.push_str(&format!("({i}, 't7-{i}')"));
    }
    script.push_str(";\nSELECT id, label FROM t7_rows ORDER BY id;");
    let results = core
        .execute(&session.session_id, &script, 500, false)
        .await
        .unwrap();
    assert_eq!(results.len(), 4, "{results:?}");
    match &results[2] {
        StatementResult::Affected { rows_affected, .. } => assert_eq!(*rows_affected, 2000),
        other => panic!("{other:?}"),
    }
    let StatementResult::Rows {
        query_id,
        columns,
        first_page,
        ..
    } = &results[3]
    else {
        panic!("{:?}", results[3]);
    };
    assert_eq!(
        columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
        ["id", "label"]
    );
    assert_eq!(first_page.rows.len(), 500);
    assert!(!first_page.done);
    let mut total = first_page.rows.len();
    let mut last = first_page.clone();
    while !last.done {
        last = core.fetch_page(query_id, 500).await.unwrap();
        total += last.rows.len();
    }
    assert_eq!(total, 2000);
    assert_eq!(last.rows.last().unwrap()[1], Cell::String("t7-2000".into()));

    let dbs = core
        .list_objects(&session.session_id, None, None)
        .await
        .unwrap();
    assert!(dbs
        .iter()
        .any(|o| o.kind == ObjectKind::Database && o.name == "natidb"));
    let tables = core
        .list_objects(
            &session.session_id,
            Some(DbObjectRef {
                database: Some("natidb".into()),
                schema: None,
                name: "natidb".into(),
            }),
            Some(ObjectKind::Table),
        )
        .await
        .unwrap();
    assert!(tables.iter().any(|o| o.name == "t7_rows"), "{tables:?}");

    let info = core
        .describe_table(
            &session.session_id,
            DbObjectRef {
                database: Some("natidb".into()),
                schema: None,
                name: "t7_rows".into(),
            },
        )
        .await
        .unwrap();
    let names: Vec<_> = info.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["id", "label", "note"]);
    assert!(info.columns[0].primary_key);
    assert!(!info.columns[1].nullable && info.columns[2].nullable);
    assert!(info.indexes.iter().any(|i| i.primary));

    let schema = core
        .completion_schema(&session.session_id, Some("natidb".into()))
        .await
        .unwrap();
    let t = schema
        .tables
        .iter()
        .find(|t| t.name == "t7_rows")
        .expect("t7_rows in completion");
    assert_eq!(t.columns, ["id", "label", "note"]);

    core.execute(&session.session_id, "DROP TABLE t7_rows", 10, false)
        .await
        .unwrap();
    core.disconnect(&session.session_id).await.unwrap();
    assert!(core.list_sessions().await.unwrap().is_empty());
    assert!(core.fetch_page(query_id, 10).await.is_err());

    // The tunnel listener goes away with the session.
    let mut closed = false;
    for _ in 0..40 {
        if !port_open(tunnel_ports[0]) {
            closed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        closed,
        "tunnel port {} still open after disconnect",
        tunnel_ports[0]
    );
    assert!(!listening_ports().contains(&tunnel_ports[0]));
}

fn pg_tls(dev: &std::path::Path, mode: TlsMode) -> TlsConfig {
    TlsConfig {
        mode,
        ca_cert_path: Some(dev.join("certs/ca.crt").to_string_lossy().into_owned()),
        client_cert_path: None,
        client_key_path: None,
    }
}

async fn assert_pg_ssl(core: &natidb_core::Core, id: &str) {
    let s = core.connect(id).await.unwrap();
    let r = core
        .execute(
            &s.session_id,
            "SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()",
            10,
            false,
        )
        .await
        .unwrap();
    let (_, rows) = first_rows(&r);
    assert!(
        cell_true(&rows[0][0]),
        "connection is not using TLS: {rows:?}"
    );
    core.disconnect(&s.session_id).await.unwrap();
}

// b. Postgres TLS verify-ca with the dev CA, direct and through the bastion with key auth.
#[tokio::test]
async fn postgres_tls_verify_ca_direct_and_via_bastion() {
    if skip_without_it("postgres_tls_verify_ca_direct_and_via_bastion") {
        return;
    }
    let _g = SERIAL.lock().await;
    let dev = dev_dir();
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());

    let mut direct = base("t7-pg-direct", Engine::Postgres, "localhost", 15433);
    direct.tls = pg_tls(&dev, TlsMode::VerifyCa);
    let direct = core.save_connection(direct, pw("natidb")).await.unwrap();
    assert_pg_ssl(&core, &direct.id).await;

    // verify-full works direct too: the certificate covers localhost.
    let mut full = base("t7-pg-full", Engine::Postgres, "localhost", 15433);
    full.tls = pg_tls(&dev, TlsMode::VerifyFull);
    let full = core.save_connection(full, pw("natidb")).await.unwrap();
    assert_pg_ssl(&core, &full.id).await;

    // Through the bastion the dialed host is the service name; the socket goes to the tunnel.
    let mut tunneled = base("t7-pg-ssh", Engine::Postgres, "postgres-tls", 5432);
    tunneled.tls = pg_tls(&dev, TlsMode::VerifyCa);
    tunneled.ssh = Some(bastion(key_auth(&dev, "id_ed25519")));
    let tunneled = core.save_connection(tunneled, pw("natidb")).await.unwrap();
    assert_pg_ssl(&core, &tunneled.id).await;

    // Documented behavior: verify-full through a tunnel is refused up front for every engine,
    // with a message that points at verify-ca.
    let mut refused = base("t7-pg-ssh-full", Engine::Postgres, "postgres-tls", 5432);
    refused.tls = pg_tls(&dev, TlsMode::VerifyFull);
    refused.ssh = Some(bastion(key_auth(&dev, "id_ed25519")));
    let r = core.test_connection(refused, pw("natidb")).await.unwrap();
    assert!(!r.ok);
    assert!(r.message.unwrap().contains("verify-ca"));
    assert!(core.list_sessions().await.unwrap().is_empty());
}

// c. Redis through the bastion with a passphrase-protected key.
#[tokio::test]
async fn redis_via_bastion_with_passphrase_key() {
    if skip_without_it("redis_via_bastion_with_passphrase_key") {
        return;
    }
    let _g = SERIAL.lock().await;
    let dev = dev_dir();
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());

    let mut cfg = base("t7-redis-ssh", Engine::Redis, "redis", 6379);
    cfg.database = None;
    cfg.username = None;
    cfg.redis_db = Some(0);
    cfg.ssh = Some(bastion(key_auth(&dev, "id_ed25519_pass")));
    let saved = core
        .save_connection(
            cfg,
            SecretsInput {
                password: Some("natidb".into()),
                ssh_password: None,
                ssh_key_passphrase: Some("natidb".into()),
            },
        )
        .await
        .unwrap();
    let s = core.connect(&saved.id).await.unwrap();
    assert_eq!(s.engine, Engine::Redis);

    let sid = &s.session_id;
    core.redis_command(sid, "DEL t7:str t7:hash").await.unwrap();
    core.redis_command(sid, "SET t7:str \"hello world\"")
        .await
        .unwrap();
    core.redis_command(sid, "HSET t7:hash a 1 b 2")
        .await
        .unwrap();

    let scan = core.redis_scan(sid, "t7:*", "0", 100).await.unwrap();
    let mut keys: Vec<_> = scan
        .keys
        .iter()
        .map(|k| (k.key.as_str(), k.kind.as_str()))
        .collect();
    keys.sort();
    assert_eq!(keys, [("t7:hash", "hash"), ("t7:str", "string")]);
    assert!(scan.keys.iter().all(|k| k.ttl == -1));

    assert_eq!(
        core.redis_get(sid, "t7:str").await.unwrap(),
        RedisValue::String {
            value: "hello world".into(),
            truncated: false,
            total_len: None
        }
    );
    match core.redis_get(sid, "t7:hash").await.unwrap() {
        RedisValue::Hash { entries, total } => {
            assert_eq!(total, 2);
            assert!(entries.contains(&("a".into(), "1".into())));
        }
        other => panic!("{other:?}"),
    }
    let got = core.redis_command(sid, "GET t7:str").await.unwrap();
    assert_eq!(got, serde_json::json!("hello world"));
    core.redis_command(sid, "DEL t7:str t7:hash").await.unwrap();
    assert_eq!(
        core.redis_get(sid, "t7:str").await.unwrap(),
        RedisValue::None
    );
    core.disconnect(sid).await.unwrap();
}

// d. SQLite temp file; a read-only connection rejects writes.
#[tokio::test]
async fn sqlite_file_and_read_only_connection() {
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    // Connecting never creates a missing file (create_if_missing is off); an empty file is a valid empty database.
    let db_path = tmp.path().join("t7.db");
    std::fs::File::create(&db_path).unwrap();
    let db = db_path.to_string_lossy().into_owned();

    let mut rw = base("t7-sqlite", Engine::Sqlite, "", 0);
    rw.sqlite_path = Some(db.clone());
    rw.database = None;
    rw.username = None;
    let rw = core
        .save_connection(rw, SecretsInput::default())
        .await
        .unwrap();
    let s = core.connect(&rw.id).await.unwrap();
    let r = core
        .execute(
            &s.session_id,
            "CREATE TABLE t7_t (id INTEGER PRIMARY KEY, v TEXT); INSERT INTO t7_t (v) VALUES ('a'), ('b'); SELECT v FROM t7_t ORDER BY id",
            100,
            false,
        )
        .await
        .unwrap();
    assert_eq!(r.len(), 3);
    let StatementResult::Rows { first_page, .. } = &r[2] else {
        panic!("{:?}", r[2])
    };
    assert_eq!(
        first_page.rows,
        [[Cell::String("a".into())], [Cell::String("b".into())]]
    );
    core.disconnect(&s.session_id).await.unwrap();

    let mut ro = base("t7-sqlite-ro", Engine::Sqlite, "", 0);
    ro.sqlite_path = Some(db);
    ro.database = None;
    ro.username = None;
    ro.read_only = true;
    let ro = core
        .save_connection(ro, SecretsInput::default())
        .await
        .unwrap();
    let s = core.connect(&ro.id).await.unwrap();
    let read = core
        .execute(&s.session_id, "SELECT count(*) FROM t7_t", 10, false)
        .await
        .unwrap();
    assert!(matches!(read[0], StatementResult::Rows { .. }));
    let write = core
        .execute(
            &s.session_id,
            "INSERT INTO t7_t (v) VALUES ('c')",
            10,
            false,
        )
        .await;
    let rejected = match write {
        Err(_) => true,
        Ok(r) => matches!(r[0], StatementResult::Error { .. }),
    };
    assert!(rejected, "read-only connection accepted a write");
    let after = core
        .execute(&s.session_id, "SELECT count(*) FROM t7_t", 10, false)
        .await
        .unwrap();
    let (_, rows) = first_rows(&after);
    assert_eq!(rows[0][0], serde_json::json!(2));
    core.disconnect(&s.session_id).await.unwrap();
}

// e. Deleting a connection with an open session disconnects it and deletes its secrets.
#[tokio::test]
async fn delete_connection_disconnects_and_removes_secrets() {
    if skip_without_it("delete_connection_disconnects_and_removes_secrets") {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let saved = core
        .save_connection(
            base("t7-delete", Engine::Mysql, "127.0.0.1", 13306),
            pw("natidb"),
        )
        .await
        .unwrap();
    assert!(core.secrets_presence(&saved.id).await.unwrap().password);
    let s = core.connect(&saved.id).await.unwrap();
    assert_eq!(core.list_sessions().await.unwrap().len(), 1);

    core.delete_connection(&saved.id).await.unwrap();
    assert!(core.list_sessions().await.unwrap().is_empty());
    assert!(core.list_connections().await.unwrap().is_empty());
    assert_eq!(
        core.secrets_presence(&saved.id).await.unwrap(),
        SecretsPresence::default()
    );
    assert!(matches!(
        core.execute(&s.session_id, "SELECT 1", 10, false).await,
        Err(CoreError::NotFound(_))
    ));
}

// f. A wrong DB password is reported as a DB failure, not an SSH one.
#[tokio::test]
async fn wrong_db_password_is_a_readable_database_error() {
    if skip_without_it("wrong_db_password_is_a_readable_database_error") {
        return;
    }
    let _g = SERIAL.lock().await;
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());

    let direct = core
        .test_connection(
            base("t7-badpw", Engine::Postgres, "127.0.0.1", 15432),
            pw("definitely-wrong"),
        )
        .await
        .unwrap();
    assert!(!direct.ok);
    assert!(direct.server_version.is_none());
    let m = direct.message.unwrap();
    assert!(m.to_lowercase().contains("password"), "{m}");

    // Through the bastion with the right SSH password (one valid SSH login only).
    let mut cfg = base("t7-badpw-ssh", Engine::Mysql, "mysql", 3306);
    cfg.ssh = Some(bastion(SshAuth::Password));
    let r = core
        .test_connection(
            cfg,
            SecretsInput {
                password: Some("definitely-wrong".into()),
                ssh_password: Some("natidb".into()),
                ssh_key_passphrase: None,
            },
        )
        .await
        .unwrap();
    assert!(!r.ok);
    let m = r.message.unwrap();
    assert!(m.to_lowercase().contains("access denied"), "{m}");
    assert!(!m.to_lowercase().contains("ssh"), "must not blame SSH: {m}");
    assert!(core.list_sessions().await.unwrap().is_empty());
}

// g. Script files and workspace state.
#[tokio::test]
async fn scripts_and_workspace_round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let saved = core
        .save_connection(
            base("t7 files", Engine::Mysql, "127.0.0.1", 13306),
            SecretsInput::default(),
        )
        .await
        .unwrap();

    let script = core.new_script(Some(saved.id.clone())).await.unwrap();
    let expected = core.paths.scripts_dir.join("t7 files").join("Script-1.sql");
    assert_eq!(std::path::Path::new(&script.path), expected);
    assert_eq!(script.connection_id.as_deref(), Some(saved.id.as_str()));
    assert_eq!(script.name, "Script-1.sql");

    let w = core
        .write_script(&script.path, "SELECT 1;\n-- t7\n")
        .await
        .unwrap();
    assert_eq!(w.path, script.path);
    assert_eq!(
        core.read_script(&script.path).await.unwrap(),
        "SELECT 1;\n-- t7\n"
    );
    let second = core.new_script(Some(saved.id.clone())).await.unwrap();
    assert!(second.path.ends_with("Script-2.sql"));
    let recent = core.list_recent_scripts(10).await.unwrap();
    assert_eq!(recent.len(), 2);

    let state = WorkspaceState {
        tabs: vec![TabState {
            id: "tab-1".into(),
            kind: "sql".into(),
            path: Some(script.path.clone()),
            connection_id: Some(saved.id.clone()),
            cursor: Some(7),
            scroll_top: Some(120),
            object: None,
            database: None,
        }],
        active_tab: Some("tab-1".into()),
        sidebar_width: 312,
        theme: "dark".into(),
    };
    core.save_workspace(state.clone()).await.unwrap();
    assert_eq!(core.load_workspace().await.unwrap(), state);
}

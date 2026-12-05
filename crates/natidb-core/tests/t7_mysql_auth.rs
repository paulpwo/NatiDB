//! MySQL 8 caching_sha2_password: a full (uncached) login over plain TCP needs the server's RSA
//! public key, which sqlx only supports with its "mysql-rsa" feature.

mod common;

use natidb_core::model::{Engine, SecretsInput, TlsMode};
use sqlx::mysql::{MySqlConnectOptions, MySqlSslMode};
use sqlx::{ConnectOptions, Connection};

use common::{mysql_config, skip_without_it, test_core};

fn direct_config(name: &str, engine: Engine, port: u16) -> natidb_core::model::ConnectionConfig {
    let mut c = mysql_config(name);
    c.engine = engine;
    c.host = "127.0.0.1".into();
    c.port = port;
    c.database = Some("natidb".into());
    c.username = Some("natidb".into());
    c.tls.mode = TlsMode::Disable;
    c
}

#[tokio::test]
async fn mysql8_full_login_over_plain_tcp_after_cache_flush() {
    if skip_without_it("mysql8_full_login_over_plain_tcp_after_cache_flush") {
        return;
    }
    // Root over TLS clears the caching_sha2 auth cache, so the next plain login is a full one.
    let mut root = MySqlConnectOptions::new()
        .host("127.0.0.1")
        .port(13306)
        .username("root")
        .password("natidb")
        .ssl_mode(MySqlSslMode::Required)
        .connect()
        .await
        .expect("root over TLS");
    sqlx::query("FLUSH PRIVILEGES")
        .execute(&mut root)
        .await
        .unwrap();
    root.close().await.unwrap();

    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let r = core
        .test_connection(
            direct_config("t7-auth", Engine::Mysql, 13306),
            SecretsInput {
                password: Some("natidb".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(r.ok, "plain full login failed: {:?}", r.message);

    // The same through a saved connection and a real query.
    let saved = core
        .save_connection(
            direct_config("t7-auth", Engine::Mysql, 13306),
            SecretsInput {
                password: Some("natidb".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let s = core.connect(&saved.id).await.unwrap();
    let res = core
        .execute(&s.session_id, "SELECT 1", 10, false)
        .await
        .unwrap();
    assert!(matches!(
        res[0],
        natidb_core::model::StatementResult::Rows { .. }
    ));
    core.disconnect(&s.session_id).await.unwrap();
}

#[tokio::test]
async fn mariadb_still_connects_over_plain_tcp() {
    if skip_without_it("mariadb_still_connects_over_plain_tcp") {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let r = core
        .test_connection(
            direct_config("t7-maria", Engine::Mariadb, 13307),
            SecretsInput {
                password: Some("natidb".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(r.ok, "{:?}", r.message);
}

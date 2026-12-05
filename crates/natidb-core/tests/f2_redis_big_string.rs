//! JD-S10: a huge string value is cut at 1 MiB with a truncated flag and the real length.
//! Needs NATIDB_IT=1.

use natidb_core::model::{ConnectionConfig, Endpoint, Engine, ResolvedSecrets, TlsConfig, TlsMode};
use natidb_core::redis::RedisClient;

const PORT: u16 = 16379;

fn config() -> ConnectionConfig {
    ConnectionConfig {
        id: "f2big".into(),
        name: "f2big".into(),
        engine: Engine::Redis,
        color: None,
        folder: None,
        host: "127.0.0.1".into(),
        port: PORT,
        database: None,
        username: None,
        sqlite_path: None,
        redis_db: Some(0),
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

#[tokio::test]
async fn three_mib_string_is_cut_at_one_mib() {
    if std::env::var("NATIDB_IT").as_deref() != Ok("1") {
        return;
    }
    let secrets = ResolvedSecrets {
        password: Some("natidb".into()),
        ..Default::default()
    };
    let endpoint = Endpoint {
        host: "127.0.0.1".into(),
        port: PORT,
    };
    let c = RedisClient::connect(&config(), &secrets, &endpoint)
        .await
        .unwrap();
    let three = 3 * 1024 * 1024;
    c.command(&format!("SET f2_big:k \"{}\"", "a".repeat(three)))
        .await
        .unwrap();
    c.command("SET f2_big:small hello").await.unwrap();

    let big = serde_json::to_value(c.get("f2_big:k").await.unwrap()).unwrap();
    assert_eq!(big["kind"], "string");
    assert_eq!(big["value"].as_str().unwrap().len(), 1024 * 1024);
    assert_eq!(big["truncated"], true);
    assert_eq!(big["totalLen"], three as u64);

    // Small values keep the original shape.
    let small = serde_json::to_value(c.get("f2_big:small").await.unwrap()).unwrap();
    assert_eq!(
        small,
        serde_json::json!({"kind": "string", "value": "hello"})
    );

    c.command("DEL f2_big:k f2_big:small").await.unwrap();
}

//! JD-C1: a read-only Redis connection refuses every non-read command. Needs NATIDB_IT=1.

use natidb_core::model::{ConnectionConfig, Endpoint, Engine, ResolvedSecrets, TlsConfig, TlsMode};
use natidb_core::redis::RedisClient;
use serde_json::json;

const PORT: u16 = 16379;

fn it_enabled() -> bool {
    std::env::var("NATIDB_IT").as_deref() == Ok("1")
}

fn config(read_only: bool) -> ConnectionConfig {
    ConnectionConfig {
        id: "f2ro".into(),
        name: "f2ro".into(),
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
        read_only,
        created_at: String::new(),
        updated_at: String::new(),
    }
}

async fn connect(read_only: bool) -> RedisClient {
    let secrets = ResolvedSecrets {
        password: Some("natidb".into()),
        ..Default::default()
    };
    let endpoint = Endpoint {
        host: "127.0.0.1".into(),
        port: PORT,
    };
    RedisClient::connect(&config(read_only), &secrets, &endpoint)
        .await
        .expect("connect to dev redis")
}

#[tokio::test]
async fn read_only_refuses_writes_and_keeps_data() {
    if !it_enabled() {
        return;
    }
    let rw = connect(false).await;
    rw.command("SET f2_ro:k v1").await.unwrap();
    let ro = connect(true).await;

    for line in [
        "SET f2_ro:k hacked",
        "set f2_ro:k hacked",
        "DEL f2_ro:k",
        "FLUSHALL",
        "FLUSHDB",
        "EVAL \"return redis.call('del', KEYS[1])\" 1 f2_ro:k",
        "CONFIG SET maxmemory 1",
    ] {
        let err = ro.command(line).await.expect_err(line);
        assert_eq!(err.code(), "read_only", "{line}");
        let cmd = line.split_whitespace().next().unwrap().to_uppercase();
        assert!(err.to_string().to_uppercase().contains(&cmd), "{err}");
    }

    // Reads still work, and the data is untouched.
    assert_eq!(ro.command("GET f2_ro:k").await.unwrap(), json!("v1"));
    assert_eq!(ro.command("PING").await.unwrap(), json!("PONG"));
    assert_eq!(
        ro.command("CONFIG GET maxmemory").await.unwrap()[0],
        json!("maxmemory")
    );
    assert!(ro.command("DBSIZE").await.unwrap().as_i64().is_some());
    assert_eq!(
        ro.command("OBJECT ENCODING f2_ro:k").await.unwrap(),
        json!("embstr")
    );
    assert!(ro.command("CLIENT KILL ID 1").await.is_err());
    assert!(ro.command("MEMORY PURGE").await.is_err());
    rw.command("DEL f2_ro:k").await.unwrap();
}

#[tokio::test]
async fn writable_connection_still_writes() {
    if !it_enabled() {
        return;
    }
    let rw = connect(false).await;
    assert_eq!(rw.command("SET f2_ro:w 1").await.unwrap(), json!("OK"));
    assert_eq!(rw.command("DEL f2_ro:w").await.unwrap(), json!(1));
}

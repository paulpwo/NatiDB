//! Redis engine tests (T4). Integration tests need NATIDB_IT=1 and the dev redis on 16379.

use natidb_core::model::{
    ConnectionConfig, Endpoint, Engine, RedisValue, ResolvedSecrets, TlsConfig, TlsMode,
};
use natidb_core::redis::{display_bytes, parse_command_line, reply_to_json, RedisClient};
use natidb_core::CoreError;
use redis::Value;
use serde_json::json;
use std::collections::HashSet;

fn args(line: &str) -> Vec<String> {
    parse_command_line(line)
        .unwrap()
        .into_iter()
        .map(|a| String::from_utf8(a).unwrap())
        .collect()
}

// ---- command line parsing (no server needed) ----

#[test]
fn parser_splits_on_whitespace() {
    assert_eq!(args("  SET   a   b  "), ["SET", "a", "b"]);
}

#[test]
fn parser_keeps_quoted_spaces_and_decodes_escapes() {
    assert_eq!(args(r#"SET k "hello world""#), ["SET", "k", "hello world"]);
    assert_eq!(
        args(r#"SET k "a\nb\t\"q\"\\""#),
        ["SET", "k", "a\nb\t\"q\"\\"]
    );
    assert_eq!(args(r#"SET k "A\x42C""#), ["SET", "k", "ABC"]);
    assert_eq!(args("SET k 'it\\'s here'"), ["SET", "k", "it's here"]);
    // Single quotes do not interpret \n.
    assert_eq!(args(r"SET k 'a\nb'"), ["SET", "k", "a\\nb"]);
}

#[test]
fn parser_supports_binary_escapes() {
    let parsed = parse_command_line(r#"SET k "\xff\xfe""#).unwrap();
    assert_eq!(parsed[2], vec![0xff, 0xfe]);
}

#[test]
fn parser_keeps_empty_quoted_argument() {
    assert_eq!(args(r#"SET k """#), ["SET", "k", ""]);
}

#[test]
fn parser_refuses_empty_and_blank_lines() {
    assert!(matches!(parse_command_line(""), Err(CoreError::Invalid(_))));
    assert!(matches!(
        parse_command_line("   \t "),
        Err(CoreError::Invalid(_))
    ));
}

#[test]
fn parser_refuses_unbalanced_quotes() {
    assert!(matches!(
        parse_command_line(r#"SET k "abc"#),
        Err(CoreError::Invalid(_))
    ));
    assert!(matches!(
        parse_command_line("SET k 'abc"),
        Err(CoreError::Invalid(_))
    ));
    assert!(matches!(
        parse_command_line(r#"SET k "a"b"#),
        Err(CoreError::Invalid(_))
    ));
}

// ---- value display and reply mapping (no server needed) ----

#[test]
fn bytes_display_as_utf8_or_hex() {
    assert_eq!(display_bytes("héllo".as_bytes()), "héllo");
    assert_eq!(display_bytes(&[0xff, 0x00, 0x10]), "0xff0010");
    assert_eq!(display_bytes(b""), "");
}

#[test]
fn replies_map_to_json() {
    assert_eq!(reply_to_json(&Value::Nil), json!(null));
    assert_eq!(reply_to_json(&Value::Int(-7)), json!(-7));
    assert_eq!(reply_to_json(&Value::Okay), json!("OK"));
    assert_eq!(
        reply_to_json(&Value::SimpleString("PONG".into())),
        json!("PONG")
    );
    assert_eq!(
        reply_to_json(&Value::BulkString(b"abc".to_vec())),
        json!("abc")
    );
    assert_eq!(reply_to_json(&Value::BulkString(vec![0xff])), json!("0xff"));
    assert_eq!(reply_to_json(&Value::Boolean(true)), json!(true));
    assert_eq!(reply_to_json(&Value::Double(1.5)), json!(1.5));
    assert_eq!(
        reply_to_json(&Value::Array(vec![
            Value::Int(1),
            Value::Nil,
            Value::Array(vec![Value::BulkString(b"x".to_vec())]),
        ])),
        json!([1, null, ["x"]])
    );
    assert_eq!(
        reply_to_json(&Value::Map(vec![(
            Value::BulkString(b"k".to_vec()),
            Value::Int(2)
        )])),
        json!({"k": 2})
    );
    assert_eq!(reply_to_json(&Value::Set(vec![Value::Int(3)])), json!([3]));
}

// ---- integration (NATIDB_IT=1) ----

const REDIS_PORT: u16 = 16379;

fn it_enabled() -> bool {
    std::env::var("NATIDB_IT").as_deref() == Ok("1")
}

fn config(tls: TlsConfig) -> ConnectionConfig {
    ConnectionConfig {
        id: "t4".into(),
        name: "t4".into(),
        engine: Engine::Redis,
        color: None,
        folder: None,
        host: "127.0.0.1".into(),
        port: REDIS_PORT,
        database: None,
        username: None,
        sqlite_path: None,
        redis_db: Some(0),
        ssh: None,
        tls,
        read_only: false,
        created_at: String::new(),
        updated_at: String::new(),
    }
}

fn no_tls() -> TlsConfig {
    TlsConfig {
        mode: TlsMode::Disable,
        ca_cert_path: None,
        client_cert_path: None,
        client_key_path: None,
    }
}

fn secrets(password: &str) -> ResolvedSecrets {
    ResolvedSecrets {
        password: Some(password.into()),
        ..Default::default()
    }
}

fn endpoint() -> Endpoint {
    Endpoint {
        host: "127.0.0.1".into(),
        port: REDIS_PORT,
    }
}

async fn client() -> RedisClient {
    RedisClient::connect(&config(no_tls()), &secrets("natidb"), &endpoint())
        .await
        .expect("connect to dev redis")
}

/// Deletes every key under a prefix, with the client's own public API.
async fn cleanup(c: &RedisClient, prefix: &str) {
    let mut cursor = "0".to_string();
    loop {
        let page = c.scan(&format!("{prefix}*"), &cursor, 1000).await.unwrap();
        for k in &page.keys {
            c.command(&format!("DEL \"{}\"", k.key)).await.unwrap();
        }
        cursor = page.cursor;
        if cursor == "0" {
            break;
        }
    }
}

#[tokio::test]
async fn connect_reports_server_version() {
    if !it_enabled() {
        return;
    }
    let c = client().await;
    assert!(
        c.server_version().starts_with('7'),
        "got {:?}",
        c.server_version()
    );
    assert_eq!(c.db, 0);
    assert_eq!(c.command("PING").await.unwrap(), json!("PONG"));
}

#[tokio::test]
async fn wrong_password_is_an_error() {
    if !it_enabled() {
        return;
    }
    let err = RedisClient::connect(&config(no_tls()), &secrets("nope"), &endpoint())
        .await
        .err()
        .expect("must fail");
    assert!(matches!(err, CoreError::Database(_)), "got {err:?}");
    assert!(
        err.to_string().to_lowercase().contains("auth")
            || err.to_string().to_lowercase().contains("password"),
        "got {err}"
    );
}

#[tokio::test]
async fn missing_password_is_an_error() {
    if !it_enabled() {
        return;
    }
    let none = ResolvedSecrets::default();
    assert!(RedisClient::connect(&config(no_tls()), &none, &endpoint())
        .await
        .is_err());
}

#[tokio::test]
async fn selects_the_configured_db() {
    if !it_enabled() {
        return;
    }
    let mut cfg = config(no_tls());
    cfg.redis_db = Some(3);
    let c = RedisClient::connect(&cfg, &secrets("natidb"), &endpoint())
        .await
        .unwrap();
    assert_eq!(c.db, 3);
    c.command("SET t4_db:k v").await.unwrap();
    let other = client().await;
    assert_eq!(other.get("t4_db:k").await.unwrap(), RedisValue::None);
    assert_eq!(
        c.get("t4_db:k").await.unwrap(),
        RedisValue::String {
            value: "v".into(),
            truncated: false,
            total_len: None
        }
    );
    c.command("DEL t4_db:k").await.unwrap();
}

#[tokio::test]
async fn gets_every_type() {
    if !it_enabled() {
        return;
    }
    let c = client().await;
    cleanup(&c, "t4_types:").await;
    c.command("SET t4_types:s hello").await.unwrap();
    c.command("RPUSH t4_types:l a b c").await.unwrap();
    c.command("HSET t4_types:h f1 v1 f2 v2").await.unwrap();
    c.command("SADD t4_types:set x y").await.unwrap();
    c.command("ZADD t4_types:z 1.5 one 2 two").await.unwrap();
    c.command("XADD t4_types:x 1-1 name ana age 30")
        .await
        .unwrap();
    c.command(r#"SET t4_types:bin "\xff\xfe""#).await.unwrap();

    assert_eq!(
        c.get("t4_types:s").await.unwrap(),
        RedisValue::String {
            value: "hello".into(),
            truncated: false,
            total_len: None
        }
    );
    assert_eq!(
        c.get("t4_types:l").await.unwrap(),
        RedisValue::List {
            items: vec!["a".into(), "b".into(), "c".into()],
            total: 3
        }
    );
    assert_eq!(
        c.get("t4_types:h").await.unwrap(),
        RedisValue::Hash {
            entries: vec![("f1".into(), "v1".into()), ("f2".into(), "v2".into())],
            total: 2
        }
    );
    assert_eq!(
        c.get("t4_types:set").await.unwrap(),
        RedisValue::Set {
            members: vec!["x".into(), "y".into()],
            total: 2
        }
    );
    assert_eq!(
        c.get("t4_types:z").await.unwrap(),
        RedisValue::ZSet {
            members: vec![("one".into(), 1.5), ("two".into(), 2.0)],
            total: 2
        }
    );
    match c.get("t4_types:x").await.unwrap() {
        RedisValue::Stream { entries, total } => {
            assert_eq!(total, 1);
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].id, "1-1");
            assert_eq!(
                entries[0].fields,
                vec![
                    ("name".to_string(), "ana".to_string()),
                    ("age".to_string(), "30".to_string())
                ]
            );
        }
        other => panic!("expected stream, got {other:?}"),
    }
    assert_eq!(
        c.get("t4_types:bin").await.unwrap(),
        RedisValue::String {
            value: "0xfffe".into(),
            truncated: false,
            total_len: None
        }
    );
    assert_eq!(c.get("t4_types:missing").await.unwrap(), RedisValue::None);
    cleanup(&c, "t4_types:").await;
}

#[tokio::test]
async fn collections_are_capped_with_real_totals() {
    if !it_enabled() {
        return;
    }
    let c = client().await;
    cleanup(&c, "t4_caps:").await;
    // Fill through Lua so the setup is one round trip per key.
    for (cmd, key) in [
        (
            "for i=1,1500 do redis.call('RPUSH', KEYS[1], 'v'..i) end",
            "t4_caps:l",
        ),
        (
            "for i=1,1200 do redis.call('HSET', KEYS[1], 'f'..i, 'v'..i) end",
            "t4_caps:h",
        ),
        (
            "for i=1,1300 do redis.call('SADD', KEYS[1], 'm'..i) end",
            "t4_caps:set",
        ),
        (
            "for i=1,1400 do redis.call('ZADD', KEYS[1], i, 'm'..i) end",
            "t4_caps:z",
        ),
        (
            "for i=1,1100 do redis.call('XADD', KEYS[1], '*', 'n', i) end",
            "t4_caps:x",
        ),
    ] {
        c.command(&format!("EVAL \"{cmd}\" 1 {key}")).await.unwrap();
    }
    match c.get("t4_caps:l").await.unwrap() {
        RedisValue::List { items, total } => {
            assert_eq!((items.len(), total), (1000, 1500));
            assert_eq!(items[0], "v1");
        }
        o => panic!("{o:?}"),
    }
    match c.get("t4_caps:h").await.unwrap() {
        RedisValue::Hash { entries, total } => assert_eq!((entries.len(), total), (1000, 1200)),
        o => panic!("{o:?}"),
    }
    match c.get("t4_caps:set").await.unwrap() {
        RedisValue::Set { members, total } => assert_eq!((members.len(), total), (1000, 1300)),
        o => panic!("{o:?}"),
    }
    match c.get("t4_caps:z").await.unwrap() {
        RedisValue::ZSet { members, total } => {
            assert_eq!((members.len(), total), (1000, 1400));
            assert_eq!(members[0], ("m1".to_string(), 1.0));
        }
        o => panic!("{o:?}"),
    }
    match c.get("t4_caps:x").await.unwrap() {
        RedisValue::Stream { entries, total } => assert_eq!((entries.len(), total), (1000, 1100)),
        o => panic!("{o:?}"),
    }
    cleanup(&c, "t4_caps:").await;
}

#[tokio::test]
async fn scan_pages_over_10k_keys_with_pattern_type_and_ttl() {
    if !it_enabled() {
        return;
    }
    let c = client().await;
    cleanup(&c, "t4_scan").await;
    c.command(r#"EVAL "for i=1,10000 do redis.call('SET', 't4_scan:k'..i, i) end" 0"#)
        .await
        .unwrap();
    c.command("SET t4_scanother:x 1").await.unwrap();
    c.command("EXPIRE t4_scan:k1 100").await.unwrap();
    c.command("RPUSH t4_scan:list a").await.unwrap();

    let mut seen = HashSet::new();
    let mut pages = 0;
    let mut cursor = "0".to_string();
    let mut kinds = std::collections::HashMap::new();
    loop {
        let page = c.scan("t4_scan:*", &cursor, 500).await.unwrap();
        pages += 1;
        for k in page.keys {
            assert!(k.key.starts_with("t4_scan:"), "pattern leaked {}", k.key);
            kinds.insert(k.key.clone(), (k.kind.clone(), k.ttl));
            seen.insert(k.key);
        }
        cursor = page.cursor;
        if cursor == "0" {
            break;
        }
    }
    assert_eq!(seen.len(), 10_001);
    assert!(pages > 1, "SCAN must page");
    assert_eq!(kinds["t4_scan:k2"], ("string".to_string(), -1));
    assert_eq!(kinds["t4_scan:list"], ("list".to_string(), -1));
    let (kind, ttl) = &kinds["t4_scan:k1"];
    assert_eq!(kind, "string");
    assert!((99..=100).contains(ttl), "ttl {ttl}");
    cleanup(&c, "t4_scan").await;
}

#[tokio::test]
async fn scan_with_empty_pattern_matches_everything() {
    if !it_enabled() {
        return;
    }
    let c = client().await;
    c.command("SET t4_emptypat:a 1").await.unwrap();
    let mut found = false;
    let mut cursor = "0".to_string();
    loop {
        let page = c.scan("", &cursor, 1000).await.unwrap();
        found |= page.keys.iter().any(|k| k.key == "t4_emptypat:a");
        cursor = page.cursor;
        if cursor == "0" {
            break;
        }
    }
    assert!(found);
    c.command("DEL t4_emptypat:a").await.unwrap();
}

#[tokio::test]
async fn commands_map_replies_to_json() {
    if !it_enabled() {
        return;
    }
    let c = client().await;
    cleanup(&c, "t4_cmd:").await;
    assert_eq!(
        c.command(r#"SET t4_cmd:k "hello world""#).await.unwrap(),
        json!("OK")
    );
    assert_eq!(
        c.command("GET t4_cmd:k").await.unwrap(),
        json!("hello world")
    );
    assert_eq!(c.command("GET t4_cmd:nope").await.unwrap(), json!(null));
    assert_eq!(c.command("INCR t4_cmd:n").await.unwrap(), json!(1));
    c.command("RPUSH t4_cmd:l a b").await.unwrap();
    assert_eq!(
        c.command("LRANGE t4_cmd:l 0 -1").await.unwrap(),
        json!(["a", "b"])
    );
    c.command("HSET t4_cmd:h f v").await.unwrap();
    assert_eq!(
        c.command("HGETALL t4_cmd:h").await.unwrap(),
        json!(["f", "v"])
    );
    assert_eq!(
        c.command("EXISTS t4_cmd:k t4_cmd:n").await.unwrap(),
        json!(2)
    );
    assert_eq!(c.command("ping").await.unwrap(), json!("PONG"));
    cleanup(&c, "t4_cmd:").await;
}

#[tokio::test]
async fn command_errors_are_values_not_failures() {
    if !it_enabled() {
        return;
    }
    let c = client().await;
    c.command("SET t4_cmderr:k abc").await.unwrap();
    let reply = c.command("INCR t4_cmderr:k").await.unwrap();
    let msg = reply["error"]
        .as_str()
        .unwrap_or_else(|| panic!("no error in {reply}"));
    assert!(msg.contains("not an integer"), "got {msg}");
    let reply = c.command("FOOBAR 1").await.unwrap();
    assert!(reply["error"]
        .as_str()
        .unwrap()
        .to_lowercase()
        .contains("unknown command"));
    c.command("DEL t4_cmderr:k").await.unwrap();
}

#[tokio::test]
async fn command_refuses_empty_line_and_connection_stealing_commands() {
    if !it_enabled() {
        return;
    }
    let c = client().await;
    assert!(matches!(c.command("").await, Err(CoreError::Invalid(_))));
    assert!(matches!(c.command("  ").await, Err(CoreError::Invalid(_))));
    assert!(matches!(
        c.command("SUBSCRIBE ch").await,
        Err(CoreError::Invalid(_))
    ));
    assert!(matches!(
        c.command("monitor").await,
        Err(CoreError::Invalid(_))
    ));
    // The shared connection still works afterwards.
    assert_eq!(c.command("PING").await.unwrap(), json!("PONG"));
}

// ---- TLS (needs a TLS redis on NATIDB_T4_TLS_PORT; the CA lives in the dev dir) ----

fn dev_dir() -> std::path::PathBuf {
    std::env::var("NATIDB_DEV_DIR")
        .map(Into::into)
        .unwrap_or_else(|_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dev"))
}

#[tokio::test]
async fn tls_verify_full_connects_with_ca_and_rejects_without() {
    if !it_enabled() {
        return;
    }
    let Ok(port) = std::env::var("NATIDB_T4_TLS_PORT") else {
        return;
    };
    let port: u16 = port.parse().unwrap();
    let certs = dev_dir().join("certs");
    let tls = TlsConfig {
        mode: TlsMode::VerifyFull,
        ca_cert_path: Some(certs.join("ca.crt").to_string_lossy().into()),
        client_cert_path: Some(certs.join("client.crt").to_string_lossy().into()),
        client_key_path: Some(certs.join("client.key").to_string_lossy().into()),
    };
    let ep = Endpoint {
        host: "localhost".into(),
        port,
    };
    let c = RedisClient::connect(&config(tls.clone()), &secrets("natidb"), &ep)
        .await
        .unwrap();
    assert_eq!(c.command("PING").await.unwrap(), json!("PONG"));
    // Without the CA the private CA is not trusted.
    let bare = TlsConfig {
        ca_cert_path: None,
        client_cert_path: None,
        client_key_path: None,
        ..tls
    };
    assert!(RedisClient::connect(&config(bare), &secrets("natidb"), &ep)
        .await
        .is_err());
}

#[tokio::test]
async fn tls_with_missing_ca_file_is_invalid() {
    let tls = TlsConfig {
        mode: TlsMode::VerifyCa,
        ca_cert_path: Some("/nonexistent/t4-ca.crt".into()),
        client_cert_path: None,
        client_key_path: None,
    };
    let err = RedisClient::connect(&config(tls), &secrets("x"), &endpoint())
        .await
        .err()
        .expect("must fail");
    assert!(
        matches!(err, CoreError::Io(_) | CoreError::Invalid(_)),
        "got {err:?}"
    );
}

#[tokio::test]
async fn client_cert_without_key_is_invalid() {
    let tls = TlsConfig {
        mode: TlsMode::Require,
        ca_cert_path: None,
        client_cert_path: Some("/nonexistent/c.crt".into()),
        client_key_path: None,
    };
    let err = RedisClient::connect(&config(tls), &secrets("x"), &endpoint())
        .await
        .err()
        .expect("must fail");
    assert!(matches!(err, CoreError::Invalid(_)), "got {err:?}");
}

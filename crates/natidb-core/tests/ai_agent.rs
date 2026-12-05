//! AI query assistant against a local mock provider and a SQLite demo database.
#![allow(dead_code)]

mod common;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use natidb_core::ai::AiEndpoints;
use natidb_core::model::*;
use natidb_core::session::{EngineClient, Session};
use natidb_core::sql::SqlClient;
use natidb_core::{Core, CoreError};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

// ---- mock HTTP server -----------------------------------------------------------------

#[derive(Clone)]
enum Reply {
    Json(u16, Value),
    Delayed(u64, Box<Reply>),
}

#[derive(Clone, Debug)]
struct Recorded {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Recorded {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

struct Mock {
    base: String,
    seen: Arc<Mutex<Vec<Recorded>>>,
}

impl Mock {
    fn requests(&self) -> Vec<Recorded> {
        self.seen.lock().unwrap().clone()
    }
}

async fn mock(replies: Vec<Reply>) -> Mock {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let queue = Arc::new(Mutex::new(VecDeque::from(replies)));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (q, s) = (queue.clone(), seen.clone());
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let (q, s) = (q.clone(), s.clone());
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 8192];
                let (head_end, len) = loop {
                    let n = sock.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..p]).to_lowercase();
                        let len = head
                            .lines()
                            .find_map(|l| {
                                l.strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap())
                            })
                            .unwrap_or(0);
                        break (p + 4, len);
                    }
                };
                while buf.len() < head_end + len {
                    let n = sock.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                let mut lines = head.lines();
                let mut first = lines.next().unwrap_or("").split(' ');
                let (method, path) = (
                    first.next().unwrap_or("").to_string(),
                    first.next().unwrap_or("").to_string(),
                );
                let headers = lines
                    .filter_map(|l| l.split_once(':'))
                    .map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string()))
                    .collect();
                s.lock().unwrap().push(Recorded {
                    method,
                    path,
                    headers,
                    body: buf[head_end..head_end + len].to_vec(),
                });
                let mut reply = q.lock().unwrap().pop_front().unwrap_or(Reply::Json(
                    500,
                    json!({"error": {"message": "no reply scripted"}}),
                ));
                while let Reply::Delayed(ms, inner) = reply {
                    tokio::time::sleep(Duration::from_millis(ms)).await;
                    reply = *inner;
                }
                let Reply::Json(status, body) = reply else {
                    return;
                };
                let body = body.to_string();
                let out = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(out.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    Mock { base, seen }
}

// ---- fixtures ---------------------------------------------------------------------------

struct Fx {
    core: Core,
    session: String,
    _dir: tempfile::TempDir,
}

async fn fixture(mock: &Mock) -> Fx {
    use sqlx::sqlite::SqliteConnectOptions;
    use sqlx::{Connection, Executor};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("demo.db");
    let mut conn = sqlx::SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true),
    )
    .await
    .unwrap();
    let mut ddl = String::from(
        "CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT NOT NULL, created_at TEXT);
         CREATE TABLE videos (id INTEGER PRIMARY KEY, user_id INTEGER NOT NULL REFERENCES users(id), type TEXT, created_at TEXT);
         CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT);
         CREATE TABLE challenges (id INTEGER PRIMARY KEY, title TEXT);
         CREATE TABLE applications (id INTEGER PRIMARY KEY, user_id INTEGER, challenge_id INTEGER REFERENCES challenges(id));
         INSERT INTO users VALUES (1, 'a@x.io', '2026-01-01');",
    );
    for i in 0..120 {
        ddl.push_str(&format!(
            "INSERT INTO videos (user_id, type) VALUES (1, 'type{i}');"
        ));
    }
    ddl.push_str(&format!(
        "INSERT INTO videos (user_id, type) VALUES (1, '{}');",
        "x".repeat(300)
    ));
    // A column whose only value is long, so a sample always returns it.
    ddl.push_str(&format!(
        "INSERT INTO notes (body) VALUES ('{}');",
        "y".repeat(300)
    ));
    conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(ddl)))
        .await
        .unwrap();
    conn.close().await.ok();

    let mut cfg = common::mysql_config("demo");
    cfg.engine = Engine::Sqlite;
    cfg.sqlite_path = Some(path.to_string_lossy().into_owned());
    cfg.host = String::new();
    cfg.database = None;
    cfg.username = None;
    let client = SqlClient::connect(
        &cfg,
        &ResolvedSecrets::default(),
        &Endpoint {
            host: String::new(),
            port: 0,
        },
    )
    .await
    .unwrap();
    let mut core = common::test_core(dir.path());
    core.ai.endpoints = AiEndpoints::all_under(&mock.base);
    let session = "s1".to_string();
    core.sessions.insert(Session {
        info: SessionInfo {
            session_id: session.clone(),
            connection_id: "c1".into(),
            engine: Engine::Sqlite,
            server_version: String::new(),
            notice: None,
        },
        engine: EngineClient::Sql(Arc::new(client)),
        tunnel: None,
    });
    Fx {
        core,
        session,
        _dir: dir,
    }
}

fn cfg(provider: AiProvider, model: &str) -> AiConfig {
    AiConfig {
        provider,
        model: model.into(),
        base_url: None,
    }
}

fn req(fx: &Fx, prompt: &str, config: AiConfig, samples: bool) -> AiGenerateRequest {
    AiGenerateRequest {
        request_id: "r1".into(),
        session_id: fx.session.clone(),
        database: None,
        prompt: prompt.into(),
        config,
        allow_samples: samples,
    }
}

async fn gen(fx: &Fx, r: AiGenerateRequest) -> Result<AiResult, CoreError> {
    fx.core.ai_generate(r, |_| {}).await
}

fn anthropic_tool_use(calls: Vec<(&str, &str, Value)>) -> Reply {
    let mut content = vec![json!({"type": "thinking", "thinking": "hmm", "signature": "sig=="})];
    content.extend(calls.into_iter().map(
        |(id, name, input)| json!({"type": "tool_use", "id": id, "name": name, "input": input}),
    ));
    Reply::Json(200, json!({"stop_reason": "tool_use", "content": content}))
}

fn submit(queries: Value) -> Value {
    json!({"queries": queries})
}

fn q(title: &str, sql: &str) -> Value {
    json!({"title": title, "description": "Does a thing", "sql": sql, "tables": ["users"], "assumptions": []})
}

async fn set_key(fx: &Fx, name: AiKeyName, v: &str) {
    fx.core.ai_set_key(name, Some(v.into())).await.unwrap();
}

// ---- Anthropic -----------------------------------------------------------------------------

#[tokio::test]
async fn anthropic_tool_loop_builds_text_and_echoes_content() {
    let m = mock(vec![
        anthropic_tool_use(vec![
            ("t1", "describe_table", json!({"table": "videos"})),
            ("t2", "list_tables", json!({})),
        ]),
        anthropic_tool_use(vec![(
            "t3",
            "submit_queries",
            submit(json!([q(
                "Recent users",
                "SELECT u.id FROM users u JOIN videos v ON v.user_id = u.id"
            )])),
        )]),
    ])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Anthropic, "sk-ant-secret").await;
    let progress = Arc::new(Mutex::new(Vec::new()));
    let p = progress.clone();
    let out = fx
        .core
        .ai_generate(
            req(
                &fx,
                "ultimos usuarios con videos",
                cfg(AiProvider::Anthropic, ""),
                false,
            ),
            move |e| p.lock().unwrap().push(e.message),
        )
        .await
        .unwrap();
    assert!(out.text.contains("-- Recent users"));
    assert!(out.text.contains("-- Request: ultimos usuarios con videos"));
    assert!(out.text.contains("-- Tables: users"));
    assert!(
        out.text.ends_with("JOIN videos v ON v.user_id = u.id;"),
        "{}",
        out.text
    );
    assert_eq!(out.queries.len(), 1);
    assert!(out.rejected.is_empty());
    assert_eq!(
        *progress.lock().unwrap(),
        vec![
            "Reading table videos",
            "Listing tables",
            "Checking the queries"
        ]
    );

    let seen = m.requests();
    assert_eq!(seen.len(), 2);
    let first = &seen[0];
    assert_eq!(
        (first.method.as_str(), first.path.as_str()),
        ("POST", "/v1/messages")
    );
    assert_eq!(first.header("x-api-key"), Some("sk-ant-secret"));
    assert_eq!(first.header("anthropic-version"), Some("2023-06-01"));
    assert_eq!(
        first.header("anthropic-beta"),
        Some("server-side-fallback-2026-07-01")
    );
    let b = first.json();
    assert_eq!(b["model"], "claude-opus-5-5");
    assert_eq!(b["max_tokens"], 16000);
    assert_eq!(b["fallbacks"], "default");
    assert_eq!(b["tool_choice"], json!({"type": "auto"}));
    for k in ["thinking", "temperature", "top_p", "top_k"] {
        assert!(b.get(k).is_none(), "{k} must not be sent");
    }
    let names: Vec<&str> = b["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "list_tables",
            "find_columns",
            "describe_table",
            "submit_queries"
        ]
    );
    assert!(b["system"].as_str().unwrap().contains("read-only"));

    // Second request: assistant content replayed unchanged, then ONE user message with both results.
    let msgs = seen[1].json()["messages"].clone();
    let msgs = msgs.as_array().unwrap();
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[1]["role"], "assistant");
    assert_eq!(
        msgs[1]["content"][0],
        json!({"type": "thinking", "thinking": "hmm", "signature": "sig=="})
    );
    assert_eq!(msgs[1]["content"][1]["id"], "t1");
    assert_eq!(msgs[2]["role"], "user");
    let results = msgs[2]["content"].as_array().unwrap();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0]["tool_use_id"], "t1");
    let described: Value = serde_json::from_str(results[0]["content"].as_str().unwrap()).unwrap();
    assert_eq!(described["columns"][2]["name"], "type");
    assert!(described["foreignKeys"][0]
        .as_str()
        .unwrap()
        .contains("REFERENCES"));
    assert_eq!(results[1]["tool_use_id"], "t2");
    assert!(results[1]["content"]
        .as_str()
        .unwrap()
        .contains("applications"));
}

#[tokio::test]
async fn non_fallback_model_gets_no_beta() {
    let m = mock(vec![anthropic_tool_use(vec![(
        "t",
        "submit_queries",
        submit(json!([q("A", "SELECT 1")])),
    )])])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Anthropic, "sk-ant-secret").await;
    gen(
        &fx,
        req(
            &fx,
            "x",
            cfg(AiProvider::Anthropic, "claude-haiku-5-5"),
            false,
        ),
    )
    .await
    .unwrap();
    let first = &m.requests()[0];
    assert!(first.header("anthropic-beta").is_none());
    assert!(first.json().get("fallbacks").is_none());
    assert_eq!(first.json()["model"], "claude-haiku-5-5");
}

#[tokio::test]
async fn refusal_maps_to_an_error() {
    let m = mock(vec![Reply::Json(200, json!({"stop_reason": "refusal", "stop_details": {"explanation": "not allowed"}, "content": []}))]).await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Anthropic, "sk-ant-secret").await;
    let e = gen(&fx, req(&fx, "x", cfg(AiProvider::Anthropic, ""), false))
        .await
        .unwrap_err();
    assert!(
        e.to_string().contains("refused") && e.to_string().contains("not allowed"),
        "{e}"
    );
}

#[tokio::test]
async fn max_tokens_maps_to_an_error() {
    let m = mock(vec![Reply::Json(
        200,
        json!({"stop_reason": "max_tokens", "content": []}),
    )])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Anthropic, "sk-ant-secret").await;
    let e = gen(&fx, req(&fx, "x", cfg(AiProvider::Anthropic, ""), false))
        .await
        .unwrap_err();
    assert!(e.to_string().contains("output space"), "{e}");
}

#[tokio::test]
async fn unknown_tools_and_bad_input_are_tool_errors() {
    let m = mock(vec![
        anthropic_tool_use(vec![
            ("a", "drop_everything", json!({})),
            ("b", "describe_table", json!({})),
            ("c", "describe_table", json!({"table": "nope"})),
        ]),
        anthropic_tool_use(vec![(
            "d",
            "submit_queries",
            submit(json!([q("A", "SELECT 1")])),
        )]),
    ])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Anthropic, "sk-ant-secret").await;
    gen(&fx, req(&fx, "x", cfg(AiProvider::Anthropic, ""), false))
        .await
        .unwrap();
    let msgs = m.requests()[1].json()["messages"].clone();
    let results = msgs[2]["content"].as_array().unwrap().clone();
    assert_eq!(results.len(), 3);
    for r in &results {
        assert_eq!(r["is_error"], true, "{r}");
    }
    assert!(results[0]["content"]
        .as_str()
        .unwrap()
        .contains("unknown tool"));
    assert!(results[2]["content"]
        .as_str()
        .unwrap()
        .contains("does not exist"));
}

#[tokio::test]
async fn empty_assistant_turn_is_not_replayed_before_the_nudge() {
    let m = mock(vec![
        Reply::Json(200, json!({"stop_reason": "end_turn", "content": []})),
        anthropic_tool_use(vec![(
            "z",
            "submit_queries",
            submit(json!([q("A", "SELECT 1")])),
        )]),
    ])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Anthropic, "sk-ant-secret").await;
    let out = gen(&fx, req(&fx, "x", cfg(AiProvider::Anthropic, ""), false))
        .await
        .unwrap();
    assert_eq!(out.queries.len(), 1);
    let seen = m.requests();
    assert_eq!(seen.len(), 2);
    let msgs = seen[1].json()["messages"].clone();
    for msg in msgs.as_array().unwrap() {
        if msg["role"] == "assistant" {
            assert!(
                !msg["content"].as_array().is_some_and(|a| a.is_empty()),
                "empty assistant message replayed: {msgs}"
            );
        }
    }
}

#[tokio::test]
async fn model_that_never_submits_stops_after_16_turns() {
    let m = mock(vec![
        anthropic_tool_use(vec![(
            "a",
            "list_tables",
            json!({})
        )]);
        20
    ])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Anthropic, "sk-ant-secret").await;
    let e = gen(&fx, req(&fx, "x", cfg(AiProvider::Anthropic, ""), false))
        .await
        .unwrap_err();
    assert!(e.to_string().contains("16 steps"), "{e}");
    assert_eq!(m.requests().len(), 16);
}

// ---- OpenAI-compatible ----------------------------------------------------------------------

fn openai_calls(calls: Vec<(&str, &str, Value)>) -> Reply {
    let tc: Vec<Value> = calls
        .into_iter()
        .map(|(id, n, a)| json!({"id": id, "type": "function", "function": {"name": n, "arguments": a.to_string()}}))
        .collect();
    Reply::Json(
        200,
        json!({"choices": [{"finish_reason": "tool_calls", "message": {"role": "assistant", "content": null, "tool_calls": tc}}]}),
    )
}

#[tokio::test]
async fn openai_loop_with_tool_calls() {
    let m = mock(vec![
        openai_calls(vec![
            ("c1", "find_columns", json!({"keyword": "TYPE"})),
            ("c2", "describe_table", json!({"table": "users"})),
        ]),
        openai_calls(vec![(
            "c3",
            "submit_queries",
            submit(json!([q("Types", "SELECT type FROM videos")])),
        )]),
    ])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Openai, "sk-openai-secret").await;
    let out = gen(
        &fx,
        req(&fx, "types", cfg(AiProvider::Openai, "gpt-5"), false),
    )
    .await
    .unwrap();
    assert!(out.text.ends_with("SELECT type FROM videos;"));
    let seen = m.requests();
    assert_eq!(seen[0].path, "/v1/chat/completions");
    assert_eq!(
        seen[0].header("authorization"),
        Some("Bearer sk-openai-secret")
    );
    let b = seen[0].json();
    assert_eq!(b["tool_choice"], "auto");
    assert_eq!(b["model"], "gpt-5");
    assert_eq!(b["tools"][0]["type"], "function");
    let msgs = seen[1].json()["messages"].clone();
    let msgs = msgs.as_array().unwrap();
    assert_eq!(msgs.len(), 5, "system, user, assistant, 2 tool messages");
    assert_eq!(msgs[2]["tool_calls"][0]["id"], "c1");
    assert_eq!(
        msgs[3],
        json!({"role": "tool", "tool_call_id": "c1", "content": msgs[3]["content"]})
    );
    assert!(msgs[3]["content"].as_str().unwrap().contains("videos"));
    assert_eq!(msgs[4]["tool_call_id"], "c2");
}

#[tokio::test]
async fn compatible_uses_base_url_with_trailing_slash_and_needs_no_key() {
    let m = mock(vec![openai_calls(vec![(
        "c",
        "submit_queries",
        submit(json!([q("A", "SELECT 1")])),
    )])])
    .await;
    let fx = fixture(&m).await;
    let config = AiConfig {
        provider: AiProvider::Compatible,
        model: "llama".into(),
        base_url: Some(format!("{}/v1/", m.base)),
    };
    gen(&fx, req(&fx, "x", config, false)).await.unwrap();
    let first = &m.requests()[0];
    assert_eq!(first.path, "/v1/chat/completions");
    assert!(first.header("authorization").is_none());
}

#[tokio::test]
async fn xai_goes_to_its_endpoint() {
    let m = mock(vec![openai_calls(vec![(
        "c",
        "submit_queries",
        submit(json!([q("A", "SELECT 1")])),
    )])])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Xai, "xai-secret").await;
    gen(&fx, req(&fx, "x", cfg(AiProvider::Xai, "grok-4"), false))
        .await
        .unwrap();
    assert_eq!(
        m.requests()[0].header("authorization"),
        Some("Bearer xai-secret")
    );
}

#[tokio::test]
async fn empty_model_errors_with_hint_for_openai_style_providers() {
    let m = mock(vec![]).await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Openai, "sk-openai-secret").await;
    let e = gen(&fx, req(&fx, "x", cfg(AiProvider::Openai, "  "), false))
        .await
        .unwrap_err();
    assert!(
        e.to_string().contains("Choose a model in Settings > AI"),
        "{e}"
    );
    assert!(m.requests().is_empty());
}

#[tokio::test]
async fn compatible_without_base_url_and_missing_keys_are_clear() {
    let m = mock(vec![]).await;
    let fx = fixture(&m).await;
    let e = gen(&fx, req(&fx, "x", cfg(AiProvider::Compatible, "m"), false))
        .await
        .unwrap_err();
    assert!(e.to_string().contains("base URL"), "{e}");
    let e = gen(&fx, req(&fx, "x", cfg(AiProvider::Xai, "m"), false))
        .await
        .unwrap_err();
    assert!(e.to_string().contains("xAI API key"), "{e}");
}

// ---- read-only gate ---------------------------------------------------------------------------

#[tokio::test]
async fn data_changes_are_marked_and_never_run_other_statements_never_reach_the_text() {
    let changes = [
        ("del", "DELETE FROM users WHERE id = 1"),
        ("upd", "UPDATE users SET email = 'x' WHERE id = 1"),
        ("ins", "INSERT INTO users (email) VALUES ('x')"),
        (
            "with",
            "WITH a AS (SELECT 1) DELETE FROM users WHERE id IN (SELECT * FROM a)",
        ),
    ];
    let bad = [
        ("drop", "DROP TABLE users"),
        ("two", "SELECT 1; DELETE FROM users"),
        ("explain_quoted", "EXPLAIN (\"analyze\") DELETE FROM users"),
        (
            "explain_quoted_upd",
            "EXPLAIN (\"analyze\", format json) UPDATE users SET email = 'x'",
        ),
    ];
    let mut list: Vec<Value> = bad.iter().map(|(t, s)| q(t, s)).collect();
    list.extend(changes.iter().map(|(t, s)| q(t, s)));
    list.push(q("good", "SELECT id FROM users"));
    let m = mock(vec![anthropic_tool_use(vec![(
        "a",
        "submit_queries",
        submit(Value::Array(list)),
    )])])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Anthropic, "sk-ant-secret").await;
    let out = gen(&fx, req(&fx, "x", cfg(AiProvider::Anthropic, ""), false))
        .await
        .unwrap();
    assert_eq!(out.queries.len(), 5);
    assert_eq!(out.queries.iter().filter(|q| q.writes).count(), 4);
    assert_eq!(
        out.text
            .matches("-- WARNING: this statement changes data")
            .count(),
        4
    );
    for (_, s) in changes {
        assert!(
            out.text.contains(&format!("{s};")),
            "{s} missing from the text"
        );
    }
    assert_eq!(out.rejected.len(), 4);
    assert!(out.rejected.iter().all(|r| !r.reason.is_empty()));
    for (_, s) in bad {
        assert!(!out.text.contains(s), "{s} leaked into the text");
    }
    assert!(out.text.contains("SELECT id FROM users;"));
    // The data was never touched.
    let n = fx
        .core
        .sessions
        .sql("s1")
        .unwrap()
        .execute("SELECT count(*) FROM users", 10, false)
        .await
        .unwrap();
    assert!(
        matches!(&n[0], StatementResult::Rows { first_page, .. } if first_page.rows[0][0] == json!(1))
    );
}

#[tokio::test]
async fn header_comments_cannot_be_broken_by_the_prompt() {
    let m = mock(vec![anthropic_tool_use(vec![(
        "a",
        "submit_queries",
        json!({"queries": [{
        "title": "t\nDROP TABLE users;", "description": "d */ DROP TABLE users;\nmore",
        "sql": "SELECT 1", "tables": ["a\nb"], "assumptions": ["x */\nDROP"]}]}),
    )])])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Anthropic, "sk-ant-secret").await;
    let out = gen(
        &fx,
        req(
            &fx,
            "give me\n*/ DROP TABLE users; /*\r\nplease",
            cfg(AiProvider::Anthropic, ""),
            false,
        ),
    )
    .await
    .unwrap();
    let header: Vec<&str> = out.text.lines().take_while(|l| *l != "SELECT 1;").collect();
    assert!(header.iter().all(|l| l.starts_with("--")), "{}", out.text);
    assert!(!out.text.contains("*/"));
    assert!(out.text.ends_with("SELECT 1;"));
}

// ---- sample_values ----------------------------------------------------------------------------

#[tokio::test]
async fn sample_values_is_offered_only_when_allowed() {
    for allow in [false, true] {
        let m = mock(vec![anthropic_tool_use(vec![(
            "a",
            "submit_queries",
            submit(json!([q("A", "SELECT 1")])),
        )])])
        .await;
        let fx = fixture(&m).await;
        set_key(&fx, AiKeyName::Anthropic, "sk-ant-secret").await;
        gen(&fx, req(&fx, "x", cfg(AiProvider::Anthropic, ""), allow))
            .await
            .unwrap();
        let tools = m.requests()[0].json()["tools"].clone();
        let has = tools
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "sample_values");
        assert_eq!(has, allow);
    }
}

#[tokio::test]
async fn sample_values_refuses_unknown_columns_and_caps_values() {
    let m = mock(vec![
        anthropic_tool_use(vec![
            (
                "bad1",
                "sample_values",
                json!({"table": "videos", "column": "type FROM users; DROP TABLE users; --"}),
            ),
            (
                "bad2",
                "sample_values",
                json!({"table": "videos; DROP TABLE users", "column": "type"}),
            ),
            (
                "bad3",
                "sample_values",
                json!({"table": "ghost", "column": "type"}),
            ),
            (
                "ok",
                "sample_values",
                json!({"table": "videos", "column": "TYPE", "limit": 5000}),
            ),
        ]),
        anthropic_tool_use(vec![(
            "z",
            "submit_queries",
            submit(json!([q("A", "SELECT 1")])),
        )]),
    ])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Anthropic, "sk-ant-secret").await;
    gen(&fx, req(&fx, "x", cfg(AiProvider::Anthropic, ""), true))
        .await
        .unwrap();
    let msgs = m.requests()[1].json()["messages"].clone();
    let r = msgs[2]["content"].as_array().unwrap().clone();
    for i in 0..3 {
        assert_eq!(r[i]["is_error"], true, "{}", r[i]);
    }
    assert!(r[0]["content"].as_str().unwrap().contains("does not exist"));
    assert!(r[3].get("is_error").is_none());
    let v: Value = serde_json::from_str(r[3]["content"].as_str().unwrap()).unwrap();
    let values = v["values"].as_array().unwrap();
    assert_eq!(values.len(), 50);
    assert!(values
        .iter()
        .all(|x| x.as_str().unwrap().chars().count() <= 123));
    // The users table survived the injection attempts.
    let n = fx
        .core
        .sessions
        .sql("s1")
        .unwrap()
        .execute("SELECT count(*) FROM users", 10, false)
        .await
        .unwrap();
    assert!(matches!(&n[0], StatementResult::Rows { .. }));
}

#[tokio::test]
async fn assistant_metadata_reads_leave_the_users_open_cursor_alone() {
    let m = mock(vec![
        anthropic_tool_use(vec![
            ("d", "describe_table", json!({"table": "videos"})),
            (
                "s",
                "sample_values",
                json!({"table": "videos", "column": "type", "limit": 5}),
            ),
        ]),
        anthropic_tool_use(vec![(
            "z",
            "submit_queries",
            submit(json!([q("A", "SELECT 1")])),
        )]),
    ])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Anthropic, "sk-ant-secret").await;
    let client = fx.core.sessions.sql("s1").unwrap();
    let out = client
        .execute("SELECT * FROM videos", 10, false)
        .await
        .unwrap();
    let StatementResult::Rows { query_id, .. } = &out[0] else {
        panic!("expected rows");
    };
    gen(&fx, req(&fx, "x", cfg(AiProvider::Anthropic, ""), true))
        .await
        .unwrap();
    // The grid still pages: the assistant never touched the editor connection.
    let page = client.fetch_page(query_id, 10).await.unwrap();
    assert_eq!(page.rows.len(), 10);
    let msgs = m.requests()[1].json()["messages"].clone();
    let r = msgs[2]["content"].as_array().unwrap().clone();
    assert!(r[1].get("is_error").is_none(), "{}", r[1]);
}

#[tokio::test]
async fn sample_values_truncates_long_values() {
    let m = mock(vec![
        anthropic_tool_use(vec![(
            "ok",
            "sample_values",
            json!({"table": "notes", "column": "body", "limit": 50}),
        )]),
        anthropic_tool_use(vec![(
            "z",
            "submit_queries",
            submit(json!([q("A", "SELECT 1")])),
        )]),
    ])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Anthropic, "sk-ant-secret").await;
    gen(&fx, req(&fx, "x", cfg(AiProvider::Anthropic, ""), true))
        .await
        .unwrap();
    let msgs = m.requests()[1].json()["messages"].clone();
    let v: Value =
        serde_json::from_str(msgs[2]["content"][0]["content"].as_str().unwrap()).unwrap();
    let values = v["values"].as_array().unwrap();
    assert_eq!(values.len(), 1);
    let got = values[0].as_str().unwrap();
    // SAMPLE_VALUE_CHARS (120) plus the three-character ellipsis.
    assert_eq!(got.chars().count(), 123, "{got}");
    assert!(got.ends_with("..."));
}

#[tokio::test]
async fn a_cancel_right_after_the_request_starts_is_not_lost() {
    let m = mock(vec![anthropic_tool_use(vec![(
        "z",
        "submit_queries",
        submit(json!([q("A", "SELECT 1")])),
    )])])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Anthropic, "sk-ant-secret").await;
    // The cancel lands while the key is still being resolved.
    let (res, _) = tokio::join!(
        gen(&fx, req(&fx, "x", cfg(AiProvider::Anthropic, ""), false)),
        async { fx.core.ai_cancel("r1") }
    );
    assert!(matches!(res, Err(CoreError::Cancelled)), "{res:?}");
    assert!(m.requests().is_empty());
}

// ---- keys, errors, cancel -----------------------------------------------------------------------

#[tokio::test]
async fn keys_set_presence_delete_and_never_leak() {
    let m = mock(vec![
        Reply::Json(
            401,
            json!({"error": {"message": "Incorrect API key provided: sk-leaky-key-123"}}),
        ),
        Reply::Json(
            500,
            json!({"error": {"message": "boom for sk-leaky-key-123"}}),
        ),
    ])
    .await;
    let fx = fixture(&m).await;
    assert_eq!(
        fx.core.ai_key_presence().await.unwrap(),
        AiKeyPresence::default()
    );
    set_key(&fx, AiKeyName::Openai, "sk-leaky-key-123").await;
    set_key(&fx, AiKeyName::Groq, "gsk-1").await;
    let p = fx.core.ai_key_presence().await.unwrap();
    assert!(p.openai && p.groq && !p.anthropic && !p.xai && !p.compatible);
    assert!(serde_json::to_string(&p)
        .unwrap()
        .find("sk-leaky")
        .is_none());

    for _ in 0..2 {
        let e = gen(&fx, req(&fx, "x", cfg(AiProvider::Openai, "gpt-5"), false))
            .await
            .unwrap_err();
        assert!(!e.to_string().contains("sk-leaky-key-123"), "{e}");
        assert!(!format!("{e:?}").contains("sk-leaky-key-123"));
    }
    // Same through the Test button.
    let t = fx
        .core
        .ai_test(cfg(AiProvider::Openai, "gpt-5"))
        .await
        .unwrap();
    assert!(!t.ok);
    assert!(!t.message.contains("sk-leaky"));

    fx.core.ai_set_key(AiKeyName::Openai, None).await.unwrap();
    fx.core
        .ai_set_key(AiKeyName::Groq, Some(String::new()))
        .await
        .unwrap();
    assert_eq!(
        fx.core.ai_key_presence().await.unwrap(),
        AiKeyPresence::default()
    );
}

#[tokio::test]
async fn invalid_key_has_a_clear_message() {
    let m = mock(vec![
        Reply::Json(401, json!({"error": {"message": "nope"}})),
        Reply::Json(403, json!({})),
    ])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Anthropic, "sk-ant-secret").await;
    for _ in 0..2 {
        let e = fx
            .core
            .ai_list_models(cfg(AiProvider::Anthropic, ""))
            .await
            .unwrap_err();
        assert!(e.to_string().contains("Invalid API key"), "{e}");
    }
}

#[tokio::test]
async fn cancel_rejects_with_cancelled() {
    let m = mock(vec![Reply::Delayed(
        5000,
        Box::new(Reply::Json(200, json!({}))),
    )])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Anthropic, "sk-ant-secret").await;
    let t0 = std::time::Instant::now();
    let (res, _) = tokio::join!(
        gen(&fx, req(&fx, "x", cfg(AiProvider::Anthropic, ""), false)),
        async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            fx.core.ai_cancel("r1");
        }
    );
    let e = res.unwrap_err();
    assert!(matches!(e, CoreError::Cancelled));
    assert_eq!(natidb_core::AppError::from(e).code, "cancelled");
    assert!(t0.elapsed() < Duration::from_secs(3));
}

// ---- models and test ---------------------------------------------------------------------------

#[tokio::test]
async fn anthropic_models_paginate_and_test_reports_the_model() {
    let page = |ids: &[&str], more: bool, last: &str| {
        Reply::Json(
            200,
            json!({"data": ids.iter().map(|i| json!({"id": i})).collect::<Vec<_>>(), "has_more": more, "last_id": last}),
        )
    };
    let m = mock(vec![
        page(&["claude-sonnet-5-5", "claude-opus-5-5"], true, "p1"),
        page(&["claude-haiku-5-5"], false, "p2"),
        page(&["claude-sonnet-5-5", "claude-opus-5-5"], false, "p1"),
        page(&["claude-sonnet-5-5"], false, "p1"),
    ])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Anthropic, "sk-ant-secret").await;
    let ids = fx
        .core
        .ai_list_models(cfg(AiProvider::Anthropic, ""))
        .await
        .unwrap();
    assert_eq!(
        ids,
        ["claude-haiku-5-5", "claude-opus-5-5", "claude-sonnet-5-5"]
    );
    let seen = m.requests();
    assert!(seen[1].path.contains("after_id=p1"), "{}", seen[1].path);
    assert_eq!(seen[0].header("x-api-key"), Some("sk-ant-secret"));

    let ok = fx
        .core
        .ai_test(cfg(AiProvider::Anthropic, ""))
        .await
        .unwrap();
    assert!(ok.ok && ok.message.contains("claude-opus-5-5"), "{ok:?}");
    let missing = fx
        .core
        .ai_test(cfg(AiProvider::Anthropic, "claude-opus-5-5"))
        .await
        .unwrap();
    assert!(
        !missing.ok && missing.message.contains("not in the provider's list"),
        "{missing:?}"
    );
}

#[tokio::test]
async fn openai_models_are_sorted() {
    let m = mock(vec![Reply::Json(
        200,
        json!({"data": [{"id": "b"}, {"id": "a"}]}),
    )])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Openai, "sk-openai-secret").await;
    assert_eq!(
        fx.core
            .ai_list_models(cfg(AiProvider::Openai, ""))
            .await
            .unwrap(),
        ["a", "b"]
    );
    assert_eq!(m.requests()[0].path, "/v1/models");
}

// ---- transcription --------------------------------------------------------------------------------

fn audio_req(provider: TranscriptionProvider, lang: Option<&str>) -> AiTranscribeRequest {
    use base64::Engine as _;
    AiTranscribeRequest {
        provider,
        audio_base64: base64::engine::general_purpose::STANDARD.encode(b"fake-audio"),
        mime: "audio/webm;codecs=opus".into(),
        language: lang.map(str::to_string),
    }
}

#[tokio::test]
async fn transcribe_falls_back_to_whisper_when_the_model_is_missing() {
    let m = mock(vec![
        Reply::Json(
            404,
            json!({"error": {"message": "no model", "code": "model_not_found"}}),
        ),
        Reply::Json(200, json!({"text": " hola mundo "})),
    ])
    .await;
    let fx = fixture(&m).await;
    set_key(&fx, AiKeyName::Openai, "sk-openai-secret").await;
    let text = fx
        .core
        .ai_transcribe(audio_req(TranscriptionProvider::Openai, Some("es")))
        .await
        .unwrap();
    assert_eq!(text, "hola mundo");
    let seen = m.requests();
    assert_eq!(seen[0].path, "/v1/audio/transcriptions");
    assert_eq!(
        seen[0].header("authorization"),
        Some("Bearer sk-openai-secret")
    );
    let b0 = String::from_utf8_lossy(&seen[0].body).to_string();
    assert!(
        b0.contains("gpt-4o-mini-transcribe")
            && b0.contains("filename=\"voice.webm\"")
            && b0.contains("fake-audio")
    );
    assert!(b0.contains("name=\"language\"") && b0.contains("es"));
    assert!(String::from_utf8_lossy(&seen[1].body).contains("whisper-1"));
}

#[tokio::test]
async fn transcribe_with_groq_and_missing_keys() {
    let m = mock(vec![Reply::Json(200, json!({"text": "hi"}))]).await;
    let fx = fixture(&m).await;
    let e = fx
        .core
        .ai_transcribe(audio_req(TranscriptionProvider::Groq, None))
        .await
        .unwrap_err();
    assert!(e.to_string().contains("Groq API key"), "{e}");
    let e = fx
        .core
        .ai_transcribe(audio_req(TranscriptionProvider::Openai, None))
        .await
        .unwrap_err();
    assert!(e.to_string().contains("OpenAI API key"), "{e}");
    set_key(&fx, AiKeyName::Groq, "gsk-key").await;
    assert_eq!(
        fx.core
            .ai_transcribe(audio_req(TranscriptionProvider::Groq, None))
            .await
            .unwrap(),
        "hi"
    );
    let r = &m.requests()[0];
    assert_eq!(r.header("authorization"), Some("Bearer gsk-key"));
    assert!(String::from_utf8_lossy(&r.body).contains("whisper-large-v3-turbo"));
}

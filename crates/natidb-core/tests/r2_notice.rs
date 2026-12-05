//! Round 2 (R2-8, backend): SessionInfo carries the Redis `prefer`-through-tunnel plaintext
//! warning. Needs NATIDB_IT=1 for the tunnel; prefix `r2-`.

mod common;
mod common_t3;
mod common_t7;

use natidb_core::model::*;

use common::test_core;
use common_t7::{base, bastion};

fn redis_through_bastion(mode: TlsMode) -> ConnectionConfig {
    let mut c = base("r2-redis", Engine::Redis, "redis", 6379);
    c.database = None;
    c.username = None;
    c.redis_db = Some(0);
    c.ssh = Some(bastion(SshAuth::Password));
    c.tls.mode = mode;
    c
}

fn secrets() -> SecretsInput {
    SecretsInput {
        password: Some("natidb".into()),
        ssh_password: Some("natidb".into()),
        ..Default::default()
    }
}

#[tokio::test]
async fn r2_8_prefer_through_a_tunnel_reports_plaintext_in_session_info() {
    it_only!();
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let saved = core
        .save_connection(redis_through_bastion(TlsMode::Prefer), secrets())
        .await
        .unwrap();
    let info = core.connect(&saved.id).await.unwrap();
    let notice = info.notice.clone().expect("a plaintext notice");
    assert!(
        notice.contains("plaintext") && notice.contains("SSH tunnel"),
        "{notice}"
    );
    // It also travels through the session list the UI reads.
    let listed = core.list_sessions().await.unwrap();
    assert_eq!(listed[0].notice.as_deref(), Some(notice.as_str()));
    core.disconnect(&info.session_id).await.unwrap();

    let saved = core
        .save_connection(redis_through_bastion(TlsMode::Disable), secrets())
        .await
        .unwrap();
    let info = core.connect(&saved.id).await.unwrap();
    assert_eq!(
        info.notice, None,
        "disable through a tunnel has nothing to warn about"
    );
    core.disconnect(&info.session_id).await.unwrap();
}

#[tokio::test]
async fn r2_8_notice_is_absent_from_json_when_none() {
    let info = SessionInfo {
        session_id: "s".into(),
        connection_id: "c".into(),
        engine: Engine::Sqlite,
        server_version: "3".into(),
        notice: None,
    };
    let v = serde_json::to_value(&info).unwrap();
    assert!(v.get("notice").is_none(), "{v}");
    let with = SessionInfo {
        notice: Some("careful".into()),
        ..info
    };
    assert_eq!(serde_json::to_value(&with).unwrap()["notice"], "careful");
}

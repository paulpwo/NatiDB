//! JD-W2: Redis TLS cannot be verified through an SSH tunnel (the certificate never matches
//! 127.0.0.1), so verifying modes are rejected up front and `prefer` is plaintext with a warning.

mod common;

use natidb_core::model::{Engine, SecretsInput, SshAuth, SshConfig, TlsMode};

use common::{mysql_config, test_core};

fn redis_over_tunnel(mode: TlsMode) -> natidb_core::model::ConnectionConfig {
    let mut c = mysql_config("f2-redis");
    c.engine = Engine::Redis;
    c.port = 6379;
    c.database = None;
    c.redis_db = Some(0);
    // Port 1 refuses connections: any error that mentions the SSH server means we got that far.
    c.ssh = Some(SshConfig {
        host: "127.0.0.1".into(),
        port: 1,
        username: "natidb".into(),
        auth: SshAuth::Password,
    });
    c.tls.mode = mode;
    c.tls.ca_cert_path = None;
    c
}

#[tokio::test]
async fn redis_verifying_tls_modes_are_rejected_before_the_tunnel_opens() {
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let ca = tmp.path().join("ca.crt");
    std::fs::write(
        &ca,
        "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n",
    )
    .unwrap();
    for mode in [TlsMode::Require, TlsMode::VerifyCa, TlsMode::VerifyFull] {
        let mut c = redis_over_tunnel(mode);
        c.tls.ca_cert_path = Some(ca.to_string_lossy().to_string());
        let r = core
            .test_connection(c, SecretsInput::default())
            .await
            .unwrap();
        assert!(!r.ok);
        let msg = r.message.unwrap();
        assert!(
            msg.contains("Redis")
                && msg.contains("SSH tunnel")
                && !msg.contains("could not connect"),
            "{mode:?}: {msg}"
        );
    }
}

#[tokio::test]
async fn redis_disable_through_a_tunnel_is_not_rejected_by_tls_checks() {
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let r = core
        .test_connection(redis_over_tunnel(TlsMode::Disable), SecretsInput::default())
        .await
        .unwrap();
    // It gets as far as dialing the (closed) SSH server.
    assert!(r.message.unwrap().contains("SSH"), "must reach the tunnel");
}

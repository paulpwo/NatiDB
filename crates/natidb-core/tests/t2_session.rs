//! Session-level behavior: validation order, error propagation and the Core commands that
//! do not need a live engine client (those are covered by the end-to-end seam check).

mod common;

use natidb_core::model::{SecretsInput, SshAuth, SshConfig, TlsMode};
use natidb_core::CoreError;

use common::{mysql_config, skip_without_it, test_core};

fn ssh(port: u16) -> SshConfig {
    SshConfig {
        host: "127.0.0.1".into(),
        port,
        username: "natidb".into(),
        auth: SshAuth::Password,
    }
}

#[tokio::test]
async fn unknown_session_and_connection_are_not_found() {
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    assert!(core.list_sessions().await.unwrap().is_empty());
    assert!(matches!(
        core.disconnect("nope").await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        core.connect("nope").await,
        Err(CoreError::NotFound(_))
    ));
}

#[tokio::test]
async fn test_connection_reports_invalid_config_inline() {
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let mut c = mysql_config("x");
    c.port = 0;
    let r = core
        .test_connection(c, SecretsInput::default())
        .await
        .unwrap();
    assert!(!r.ok);
    assert!(r.server_version.is_none());
    assert!(r.message.unwrap().contains("port"));
}

#[tokio::test]
async fn test_connection_rejects_verify_full_through_a_tunnel_before_connecting() {
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let mut c = mysql_config("x");
    c.ssh = Some(ssh(1));
    c.tls.mode = TlsMode::VerifyFull;
    let ca = tmp.path().join("ca.crt");
    std::fs::write(
        &ca,
        "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n",
    )
    .unwrap();
    c.tls.ca_cert_path = Some(ca.to_string_lossy().into_owned());
    let r = core
        .test_connection(c, SecretsInput::default())
        .await
        .unwrap();
    assert!(!r.ok);
    let m = r.message.unwrap();
    assert!(m.contains("verify-ca"), "{m}");
    assert!(
        !m.contains("could not connect"),
        "must fail before dialing SSH: {m}"
    );
}

#[tokio::test]
async fn test_connection_validates_tls_files() {
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let mut c = mysql_config("x");
    c.tls.mode = TlsMode::VerifyCa; // no CA
    let r = core
        .test_connection(c, SecretsInput::default())
        .await
        .unwrap();
    assert!(!r.ok);
    assert!(r.message.unwrap().contains("CA"));
}

#[tokio::test]
async fn test_connection_through_dead_ssh_server_reports_it_and_stores_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let mut c = mysql_config("x");
    c.ssh = Some(ssh(1));
    let r = core
        .test_connection(
            c,
            SecretsInput {
                ssh_password: Some("typed-t2-secret".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(!r.ok);
    assert!(r.message.unwrap().contains("127.0.0.1:1"));
    assert!(core.list_connections().await.unwrap().is_empty());
    assert!(!core.store.file.exists());
}

#[tokio::test]
async fn it_test_connection_through_bastion_to_unreachable_target() {
    if skip_without_it("it_test_connection_through_bastion_to_unreachable_target") {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let mut c = mysql_config("x");
    c.host = "mysql".into();
    c.port = 1;
    c.ssh = Some(ssh(12222));
    let r = core
        .test_connection(
            c.clone(),
            SecretsInput {
                ssh_password: Some("natidb".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(!r.ok);
    assert!(r.message.unwrap().contains("could not reach mysql:1"));

    // A saved connection resolves its stored SSH password and records the host key.
    c.port = 3306;
    let saved = core
        .save_connection(
            c,
            SecretsInput {
                ssh_password: Some("wrong".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let err = core
        .connect(&saved.id)
        .await
        .expect_err("wrong stored password");
    assert!(err.to_string().contains("authentication failed"), "{err}");
    assert!(tmp.path().join("config/known_hosts.json").exists());
}

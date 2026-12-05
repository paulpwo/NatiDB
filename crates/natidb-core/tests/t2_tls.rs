//! TLS validation and the driver-neutral plan (S4).

use natidb_core::model::{TlsConfig, TlsMode};
use natidb_core::tls;
use natidb_core::CoreError;

fn cfg(mode: TlsMode) -> TlsConfig {
    TlsConfig {
        mode,
        ca_cert_path: None,
        client_cert_path: None,
        client_key_path: None,
    }
}

const PEM: &str = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n";
const KEY_PEM: &str = "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n";

fn files(dir: &std::path::Path) -> (String, String, String) {
    let ca = dir.join("ca.crt");
    let cert = dir.join("client.crt");
    let key = dir.join("client.key");
    std::fs::write(&ca, PEM).unwrap();
    std::fs::write(&cert, PEM).unwrap();
    std::fs::write(&key, KEY_PEM).unwrap();
    (
        ca.to_string_lossy().into_owned(),
        cert.to_string_lossy().into_owned(),
        key.to_string_lossy().into_owned(),
    )
}

fn invalid(r: natidb_core::CoreResult<()>) -> String {
    match r {
        Err(CoreError::Invalid(m)) => m,
        other => panic!("expected Invalid, got {other:?}"),
    }
}

#[test]
fn modes_without_files_validate_except_verify() {
    for m in [TlsMode::Disable, TlsMode::Prefer, TlsMode::Require] {
        tls::validate(&cfg(m)).unwrap();
    }
    for m in [TlsMode::VerifyCa, TlsMode::VerifyFull] {
        let msg = invalid(tls::validate(&cfg(m)));
        assert!(msg.contains("CA"), "{msg}");
    }
}

#[test]
fn verify_modes_accept_a_readable_ca() {
    let tmp = tempfile::tempdir().unwrap();
    let (ca, _, _) = files(tmp.path());
    for m in [TlsMode::VerifyCa, TlsMode::VerifyFull] {
        let mut c = cfg(m);
        c.ca_cert_path = Some(ca.clone());
        tls::validate(&c).unwrap();
    }
}

#[test]
fn system_roots_can_be_allowed_explicitly() {
    let c = cfg(TlsMode::VerifyFull);
    tls::validate_with(&c, true).unwrap();
    assert!(tls::validate_with(&c, false).is_err());
}

#[test]
fn missing_or_unreadable_files_name_the_path() {
    let tmp = tempfile::tempdir().unwrap();
    let missing = tmp.path().join("nope.crt").to_string_lossy().into_owned();
    let mut c = cfg(TlsMode::Require);
    c.ca_cert_path = Some(missing.clone());
    let msg = invalid(tls::validate(&c));
    assert!(msg.contains(&missing) && msg.contains("CA"), "{msg}");

    // A directory is not a readable file.
    let mut c = cfg(TlsMode::Require);
    c.ca_cert_path = Some(tmp.path().to_string_lossy().into_owned());
    assert!(tls::validate(&c).is_err());

    // Blank path counts as unset only when absent; an empty string is an error.
    let mut c = cfg(TlsMode::Require);
    c.ca_cert_path = Some("  ".into());
    assert!(tls::validate(&c).is_err());
}

#[test]
fn client_cert_and_key_come_together() {
    let tmp = tempfile::tempdir().unwrap();
    let (ca, cert, key) = files(tmp.path());
    let mut only_cert = cfg(TlsMode::VerifyCa);
    only_cert.ca_cert_path = Some(ca.clone());
    only_cert.client_cert_path = Some(cert.clone());
    let msg = invalid(tls::validate(&only_cert));
    assert!(msg.contains("client key"), "{msg}");

    let mut only_key = cfg(TlsMode::VerifyCa);
    only_key.ca_cert_path = Some(ca.clone());
    only_key.client_key_path = Some(key.clone());
    let msg = invalid(tls::validate(&only_key));
    assert!(msg.contains("client certificate"), "{msg}");

    let mut both = cfg(TlsMode::VerifyCa);
    both.ca_cert_path = Some(ca);
    both.client_cert_path = Some(cert);
    both.client_key_path = Some(key);
    tls::validate(&both).unwrap();
}

#[test]
fn non_pem_content_is_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let bad = tmp.path().join("bad.crt");
    std::fs::write(&bad, "hello").unwrap();
    let mut c = cfg(TlsMode::Require);
    c.ca_cert_path = Some(bad.to_string_lossy().into_owned());
    let msg = invalid(tls::validate(&c));
    assert!(msg.contains("PEM"), "{msg}");
}

#[test]
fn disable_ignores_files() {
    let mut c = cfg(TlsMode::Disable);
    c.ca_cert_path = Some("/definitely/not/here".into());
    tls::validate(&c).unwrap();
    let plan = tls::plan(&c).unwrap();
    assert!(!plan.enabled && plan.ca_pem.is_none());
}

#[test]
fn plan_describes_each_mode_and_loads_files() {
    let tmp = tempfile::tempdir().unwrap();
    let (ca, cert, key) = files(tmp.path());
    let p = tls::plan(&cfg(TlsMode::Prefer)).unwrap();
    assert!(p.enabled && !p.required && !p.verify_ca && !p.verify_hostname);
    let p = tls::plan(&cfg(TlsMode::Require)).unwrap();
    assert!(p.enabled && p.required && !p.verify_ca && !p.verify_hostname);

    let mut c = cfg(TlsMode::VerifyFull);
    c.ca_cert_path = Some(ca.clone());
    c.client_cert_path = Some(cert.clone());
    c.client_key_path = Some(key.clone());
    let p = tls::plan(&c).unwrap();
    assert!(p.enabled && p.required && p.verify_ca && p.verify_hostname);
    assert_eq!(p.ca_pem.as_deref(), Some(PEM.as_bytes()));
    assert_eq!(p.client_cert_pem.as_deref(), Some(PEM.as_bytes()));
    assert_eq!(p.client_key_pem.as_deref(), Some(KEY_PEM.as_bytes()));
    assert_eq!(
        p.ca_path.as_deref().map(|p| p.to_str().unwrap()),
        Some(ca.as_str())
    );

    let mut c = cfg(TlsMode::VerifyCa);
    c.ca_cert_path = Some(ca);
    let p = tls::plan(&c).unwrap();
    assert!(p.verify_ca && !p.verify_hostname);
}

#[test]
fn verify_full_through_a_tunnel_suggests_verify_ca() {
    let msg = match tls::check_tunnel_compat(&cfg(TlsMode::VerifyFull), "db.internal") {
        Err(CoreError::Invalid(m)) => m,
        other => panic!("{other:?}"),
    };
    assert!(
        msg.contains("verify-ca") && msg.contains("db.internal"),
        "{msg}"
    );
    for m in [
        TlsMode::Disable,
        TlsMode::Prefer,
        TlsMode::Require,
        TlsMode::VerifyCa,
    ] {
        tls::check_tunnel_compat(&cfg(m), "db.internal").unwrap();
    }
}

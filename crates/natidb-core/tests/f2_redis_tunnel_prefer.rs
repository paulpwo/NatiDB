//! JD-W2: `prefer` through a tunnel is plaintext and says so.

use natidb_core::model::{TlsConfig, TlsMode};
use natidb_core::tls::redis_tunnel_plan;

fn tls(mode: TlsMode) -> TlsConfig {
    TlsConfig {
        mode,
        ca_cert_path: None,
        client_cert_path: None,
        client_key_path: None,
    }
}

#[test]
fn prefer_warns_disable_is_silent_and_verifying_modes_fail() {
    let warn = redis_tunnel_plan(&tls(TlsMode::Prefer))
        .unwrap()
        .expect("a warning");
    assert!(
        warn.contains("plaintext") && warn.contains("SSH tunnel"),
        "{warn}"
    );
    assert_eq!(redis_tunnel_plan(&tls(TlsMode::Disable)).unwrap(), None);
    for m in [TlsMode::Require, TlsMode::VerifyCa, TlsMode::VerifyFull] {
        let e = redis_tunnel_plan(&tls(m)).unwrap_err();
        assert_eq!(e.code(), "invalid");
        assert!(e.to_string().contains("SSH tunnel"), "{e}");
    }
}

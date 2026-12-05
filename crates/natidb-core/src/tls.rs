//! TLS helpers (T2): validate a `TlsConfig` and expose it to the engine units in a driver-neutral
//! form (`TlsPlan`); T3 and T4 map it to sqlx / redis options.
//!
//! Through an SSH tunnel the TCP host the driver sees is 127.0.0.1, so `verify-full` against the
//! real server hostname cannot pass with sqlx. `session::open_session` calls
//! `check_tunnel_compat` and returns a clear error suggesting `verify-ca` in that case.

use std::path::{Path, PathBuf};

use crate::error::{CoreError, CoreResult};
use crate::model::{TlsConfig, TlsMode};

/// What a driver needs to know, with the certificate files already read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlsPlan {
    /// False only for `disable`.
    pub enabled: bool,
    /// False for `prefer`: the driver may fall back to plaintext.
    pub required: bool,
    /// The server certificate must chain to the CA.
    pub verify_ca: bool,
    /// The certificate must also match the dialed hostname.
    pub verify_hostname: bool,
    pub ca_path: Option<PathBuf>,
    pub client_cert_path: Option<PathBuf>,
    pub client_key_path: Option<PathBuf>,
    pub ca_pem: Option<Vec<u8>>,
    pub client_cert_pem: Option<Vec<u8>>,
    pub client_key_pem: Option<Vec<u8>>,
}

fn set_path(p: &Option<String>) -> Option<&str> {
    p.as_deref()
}

/// Checks one file: set, readable regular file, PEM content.
fn read_pem(label: &str, path: &str) -> CoreResult<Vec<u8>> {
    if path.trim().is_empty() {
        return Err(CoreError::Invalid(format!("{label} path is empty")));
    }
    let meta = std::fs::metadata(Path::new(path))
        .map_err(|e| CoreError::Invalid(format!("{label} {path} is not readable: {e}")))?;
    if !meta.is_file() {
        return Err(CoreError::Invalid(format!("{label} {path} is not a file")));
    }
    let bytes = std::fs::read(path)
        .map_err(|e| CoreError::Invalid(format!("{label} {path} is not readable: {e}")))?;
    if !bytes.windows(10).any(|w| w == b"-----BEGIN") {
        return Err(CoreError::Invalid(format!(
            "{label} {path} is not a PEM file (no BEGIN marker)"
        )));
    }
    Ok(bytes)
}

/// Checks that the mode and the file paths are consistent (e.g. verify-ca needs a CA).
/// Without a CA, verify-ca and verify-full are rejected; see `validate_with` to allow system roots.
pub fn validate(tls: &TlsConfig) -> CoreResult<()> {
    validate_with(tls, false)
}

/// Like `validate`; `allow_system_roots` lets verify-ca / verify-full omit the CA.
pub fn validate_with(tls: &TlsConfig, allow_system_roots: bool) -> CoreResult<()> {
    plan_with(tls, allow_system_roots).map(|_| ())
}

/// Validates and loads the TLS material for the engine clients.
pub fn plan(tls: &TlsConfig) -> CoreResult<TlsPlan> {
    plan_with(tls, false)
}

pub fn plan_with(tls: &TlsConfig, allow_system_roots: bool) -> CoreResult<TlsPlan> {
    let mut plan = TlsPlan {
        enabled: tls.mode != TlsMode::Disable,
        required: !matches!(tls.mode, TlsMode::Disable | TlsMode::Prefer),
        verify_ca: matches!(tls.mode, TlsMode::VerifyCa | TlsMode::VerifyFull),
        verify_hostname: tls.mode == TlsMode::VerifyFull,
        ca_path: None,
        client_cert_path: None,
        client_key_path: None,
        ca_pem: None,
        client_cert_pem: None,
        client_key_pem: None,
    };
    if !plan.enabled {
        return Ok(plan);
    }

    let ca = set_path(&tls.ca_cert_path);
    let cert = set_path(&tls.client_cert_path);
    let key = set_path(&tls.client_key_path);

    if plan.verify_ca && ca.is_none() && !allow_system_roots {
        return Err(CoreError::Invalid(
            "verify-ca and verify-full need a CA certificate".into(),
        ));
    }
    match (cert, key) {
        (Some(_), None) => {
            return Err(CoreError::Invalid(
                "a client certificate needs its client key".into(),
            ))
        }
        (None, Some(_)) => {
            return Err(CoreError::Invalid(
                "a client key needs its client certificate".into(),
            ))
        }
        _ => {}
    }

    if let Some(p) = ca {
        plan.ca_pem = Some(read_pem("CA certificate", p)?);
        plan.ca_path = Some(p.into());
    }
    if let (Some(c), Some(k)) = (cert, key) {
        plan.client_cert_pem = Some(read_pem("client certificate", c)?);
        plan.client_key_pem = Some(read_pem("client key", k)?);
        plan.client_cert_path = Some(c.into());
        plan.client_key_path = Some(k.into());
    }
    Ok(plan)
}

/// Warning attached to `prefer` for Redis through an SSH tunnel.
pub const REDIS_TUNNEL_PREFER_WARNING: &str = "Redis TLS mode \"prefer\" through an SSH tunnel connects in plaintext: the server certificate cannot be verified against 127.0.0.1. Traffic is still encrypted by the SSH tunnel up to the bastion, but not from the bastion to Redis.";

/// Redis through an SSH tunnel: the certificate can never be verified against 127.0.0.1, so
/// require / verify-ca / verify-full are rejected. `prefer` is plaintext and returns the warning
/// the caller must surface; `disable` is plaintext without one.
pub fn redis_tunnel_plan(tls: &TlsConfig) -> CoreResult<Option<&'static str>> {
    match tls.mode {
        TlsMode::Disable => Ok(None),
        TlsMode::Prefer => Ok(Some(REDIS_TUNNEL_PREFER_WARNING)),
        mode => Err(CoreError::Invalid(format!(
            "Redis TLS mode {mode:?} cannot work through an SSH tunnel: the certificate cannot be \
             verified against 127.0.0.1. Use TLS mode disable (the SSH tunnel already encrypts the \
             traffic) or connect to Redis directly without a tunnel."
        ))),
    }
}

/// Rejects settings that cannot work through an SSH tunnel: the driver dials 127.0.0.1, so a
/// hostname check against `target_host` would always fail.
pub fn check_tunnel_compat(tls: &TlsConfig, target_host: &str) -> CoreResult<()> {
    if tls.mode == TlsMode::VerifyFull {
        return Err(CoreError::Invalid(format!(
            "TLS verify-full cannot work through an SSH tunnel: the driver connects to 127.0.0.1, \
             not {target_host}, so the certificate hostname never matches. Use verify-ca instead."
        )));
    }
    Ok(())
}

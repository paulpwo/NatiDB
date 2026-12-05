//! Secret store semantics over the in-memory backend (the real keychain is never touched).

use std::sync::Arc;

use natidb_core::error::{CoreError, CoreResult};
use natidb_core::model::SecretsInput;
use natidb_core::secrets::{SecretBackend, SecretKind, SecretStore, SERVICE};

#[test]
fn service_and_account_names() {
    assert_eq!(SERVICE, "NatiDB");
    assert_eq!(SecretKind::Password.account("abc"), "abc:password");
    assert_eq!(SecretKind::SshPassword.account("abc"), "abc:ssh_password");
    assert_eq!(
        SecretKind::SshKeyPassphrase.account("abc"),
        "abc:ssh_key_passphrase"
    );
}

#[test]
fn none_keeps_some_empty_deletes_some_value_sets() {
    let s = SecretStore::in_memory();
    s.apply(
        "c1",
        &SecretsInput {
            password: Some("p1".into()),
            ssh_password: Some("sp1".into()),
            ssh_key_passphrase: Some("kp1".into()),
        },
    )
    .unwrap();
    let r = s.resolve("c1").unwrap();
    assert_eq!(r.password.as_deref(), Some("p1"));
    assert_eq!(r.ssh_password.as_deref(), Some("sp1"));
    assert_eq!(r.ssh_key_passphrase.as_deref(), Some("kp1"));

    // Keep everything, replace one, delete one.
    s.apply(
        "c1",
        &SecretsInput {
            password: Some("p2".into()),
            ssh_password: Some(String::new()),
            ssh_key_passphrase: None,
        },
    )
    .unwrap();
    let r = s.resolve("c1").unwrap();
    assert_eq!(r.password.as_deref(), Some("p2"));
    assert_eq!(r.ssh_password, None);
    assert_eq!(r.ssh_key_passphrase.as_deref(), Some("kp1"));
    let p = s.presence("c1").unwrap();
    assert!(p.password && !p.ssh_password && p.ssh_key_passphrase);
}

#[test]
fn deleting_a_missing_secret_is_fine_and_ids_are_isolated() {
    let s = SecretStore::in_memory();
    s.apply(
        "a",
        &SecretsInput {
            ssh_password: Some(String::new()),
            ..Default::default()
        },
    )
    .unwrap();
    s.apply(
        "a",
        &SecretsInput {
            password: Some("pa".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!s.presence("b").unwrap().password);
    s.delete_all("b").unwrap();
    assert!(s.presence("a").unwrap().password);
    s.delete_all("a").unwrap();
    let p = s.presence("a").unwrap();
    assert!(!p.password && !p.ssh_password && !p.ssh_key_passphrase);
    s.delete_all("a").unwrap();
}

/// Backend that stores the exact account keys so the wire naming is observable.
#[derive(Default)]
struct Recording(std::sync::Mutex<std::collections::BTreeMap<String, String>>);

impl SecretBackend for Recording {
    fn get(&self, account: &str) -> CoreResult<Option<String>> {
        Ok(self.0.lock().unwrap().get(account).cloned())
    }
    fn set(&self, account: &str, value: &str) -> CoreResult<()> {
        self.0.lock().unwrap().insert(account.into(), value.into());
        Ok(())
    }
    fn delete(&self, account: &str) -> CoreResult<()> {
        self.0.lock().unwrap().remove(account);
        Ok(())
    }
}

#[test]
fn backend_receives_account_keys() {
    let backend = Arc::new(Recording::default());
    let s = SecretStore::with_backend(backend.clone());
    s.apply(
        "id9",
        &SecretsInput {
            password: Some("x".into()),
            ssh_key_passphrase: Some("y".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let keys: Vec<_> = backend.0.lock().unwrap().keys().cloned().collect();
    assert_eq!(keys, vec!["id9:password", "id9:ssh_key_passphrase"]);
}

struct Broken;
impl SecretBackend for Broken {
    fn get(&self, _: &str) -> CoreResult<Option<String>> {
        Err(CoreError::Secret("keychain locked".into()))
    }
    fn set(&self, _: &str, _: &str) -> CoreResult<()> {
        Err(CoreError::Secret("keychain locked".into()))
    }
    fn delete(&self, _: &str) -> CoreResult<()> {
        Err(CoreError::Secret("keychain locked".into()))
    }
}

#[test]
fn backend_failures_surface_as_secret_errors() {
    let s = SecretStore::with_backend(Arc::new(Broken));
    assert!(matches!(s.presence("a"), Err(CoreError::Secret(m)) if m.contains("locked")));
    assert!(matches!(s.resolve("a"), Err(CoreError::Secret(_))));
    assert!(matches!(
        s.apply(
            "a",
            &SecretsInput {
                password: Some("x".into()),
                ..Default::default()
            }
        ),
        Err(CoreError::Secret(_))
    ));
}

#[test]
fn overlay_merges_input_over_stored_without_writing() {
    let s = SecretStore::in_memory();
    s.apply(
        "c",
        &SecretsInput {
            password: Some("stored".into()),
            ssh_password: Some("stored-ssh".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let r = s
        .resolve_with(
            Some("c"),
            &SecretsInput {
                password: Some("typed".into()),
                ssh_password: Some(String::new()),
                ssh_key_passphrase: Some("kp".into()),
            },
        )
        .unwrap();
    assert_eq!(r.password.as_deref(), Some("typed"));
    assert_eq!(r.ssh_password, None);
    assert_eq!(r.ssh_key_passphrase.as_deref(), Some("kp"));
    // Nothing written back, and an unsaved connection (no id) works too.
    assert_eq!(s.resolve("c").unwrap().password.as_deref(), Some("stored"));
    let r = s
        .resolve_with(
            None,
            &SecretsInput {
                password: Some("only".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(r.password.as_deref(), Some("only"));
}

//! OS keychain wrapper (T2). Service "NatiDB", account "<conn-id>:<kind>".
//!
//! The keychain sits behind the small [`SecretBackend`] trait so tests use an in-memory store
//! and never touch the user's real keychain.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::error::{CoreError, CoreResult};
use crate::model::{AiKeyName, AiKeyPresence, ResolvedSecrets, SecretsInput, SecretsPresence};

pub const SERVICE: &str = "NatiDB";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretKind {
    Password,
    SshPassword,
    SshKeyPassphrase,
}

impl SecretKind {
    pub const ALL: [SecretKind; 3] = [
        SecretKind::Password,
        SecretKind::SshPassword,
        SecretKind::SshKeyPassphrase,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SecretKind::Password => "password",
            SecretKind::SshPassword => "ssh_password",
            SecretKind::SshKeyPassphrase => "ssh_key_passphrase",
        }
    }

    pub fn account(self, conn_id: &str) -> String {
        format!("{conn_id}:{}", self.as_str())
    }
}

/// Minimal key/value store behind the secret service. `delete` of a missing entry is not an error.
pub trait SecretBackend: Send + Sync {
    fn get(&self, account: &str) -> CoreResult<Option<String>>;
    fn set(&self, account: &str, value: &str) -> CoreResult<()>;
    fn delete(&self, account: &str) -> CoreResult<()>;
}

/// The real OS keychain (macOS Keychain, Windows Credential Manager, Secret Service).
pub struct KeyringBackend;

fn secret_err(e: keyring::Error) -> CoreError {
    CoreError::Secret(e.to_string())
}

impl KeyringBackend {
    fn entry(account: &str) -> CoreResult<keyring::Entry> {
        keyring::Entry::new(SERVICE, account).map_err(secret_err)
    }
}

impl SecretBackend for KeyringBackend {
    fn get(&self, account: &str) -> CoreResult<Option<String>> {
        match Self::entry(account)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(secret_err(e)),
        }
    }

    fn set(&self, account: &str, value: &str) -> CoreResult<()> {
        Self::entry(account)?
            .set_password(value)
            .map_err(secret_err)
    }

    fn delete(&self, account: &str) -> CoreResult<()> {
        match Self::entry(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(secret_err(e)),
        }
    }
}

/// Process-local store for tests.
#[derive(Default)]
pub struct MemoryBackend(Mutex<HashMap<String, String>>);

impl SecretBackend for MemoryBackend {
    fn get(&self, account: &str) -> CoreResult<Option<String>> {
        Ok(self.0.lock().expect("memory secrets").get(account).cloned())
    }

    fn set(&self, account: &str, value: &str) -> CoreResult<()> {
        self.0
            .lock()
            .expect("memory secrets")
            .insert(account.into(), value.into());
        Ok(())
    }

    fn delete(&self, account: &str) -> CoreResult<()> {
        self.0.lock().expect("memory secrets").remove(account);
        Ok(())
    }
}

#[derive(Clone)]
pub struct SecretStore {
    backend: Arc<dyn SecretBackend>,
}

impl Default for SecretStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SecretStore {
    /// Store backed by the OS keychain.
    pub fn new() -> Self {
        Self::with_backend(Arc::new(KeyringBackend))
    }

    pub fn with_backend(backend: Arc<dyn SecretBackend>) -> Self {
        SecretStore { backend }
    }

    /// Runs keychain work on the blocking pool so a slow or prompting keychain never stalls the
    /// async runtime threads.
    pub async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(SecretStore) -> CoreResult<T> + Send + 'static,
    ) -> CoreResult<T> {
        let store = self.clone();
        tokio::task::spawn_blocking(move || f(store))
            .await
            .map_err(|e| CoreError::Other(format!("keychain task failed: {e}")))?
    }

    pub fn in_memory() -> Self {
        Self::with_backend(Arc::new(MemoryBackend::default()))
    }

    fn get(&self, conn_id: &str, kind: SecretKind) -> CoreResult<Option<String>> {
        // An empty stored value counts as absent.
        Ok(self
            .backend
            .get(&kind.account(conn_id))?
            .filter(|v| !v.is_empty()))
    }

    /// None keeps the stored value, Some("") deletes it, Some(v) replaces it.
    pub fn apply(&self, conn_id: &str, input: &SecretsInput) -> CoreResult<()> {
        let items = [
            (SecretKind::Password, &input.password),
            (SecretKind::SshPassword, &input.ssh_password),
            (SecretKind::SshKeyPassphrase, &input.ssh_key_passphrase),
        ];
        for (kind, value) in items {
            let account = kind.account(conn_id);
            match value.as_deref() {
                None => {}
                Some("") => self.backend.delete(&account)?,
                Some(v) => self.backend.set(&account, v)?,
            }
        }
        Ok(())
    }

    pub fn presence(&self, conn_id: &str) -> CoreResult<SecretsPresence> {
        Ok(SecretsPresence {
            password: self.get(conn_id, SecretKind::Password)?.is_some(),
            ssh_password: self.get(conn_id, SecretKind::SshPassword)?.is_some(),
            ssh_key_passphrase: self.get(conn_id, SecretKind::SshKeyPassphrase)?.is_some(),
        })
    }

    pub fn resolve(&self, conn_id: &str) -> CoreResult<ResolvedSecrets> {
        Ok(ResolvedSecrets {
            password: self.get(conn_id, SecretKind::Password)?,
            ssh_password: self.get(conn_id, SecretKind::SshPassword)?,
            ssh_key_passphrase: self.get(conn_id, SecretKind::SshKeyPassphrase)?,
        })
    }

    /// Stored secrets (when `conn_id` is known) with `input` applied on top, never persisted.
    /// Used to test a connection before saving it.
    pub fn resolve_with(
        &self,
        conn_id: Option<&str>,
        input: &SecretsInput,
    ) -> CoreResult<ResolvedSecrets> {
        let stored = match conn_id {
            Some(id) if !id.is_empty() => self.resolve(id)?,
            _ => ResolvedSecrets::default(),
        };
        let merge = |typed: &Option<String>, stored: Option<String>| match typed.as_deref() {
            None => stored,
            Some("") => None,
            Some(v) => Some(v.to_string()),
        };
        Ok(ResolvedSecrets {
            password: merge(&input.password, stored.password),
            ssh_password: merge(&input.ssh_password, stored.ssh_password),
            ssh_key_passphrase: merge(&input.ssh_key_passphrase, stored.ssh_key_passphrase),
        })
    }

    /// Keychain account of an AI key: `ai:<keyName>`.
    pub fn ai_account(name: AiKeyName) -> String {
        let n = match name {
            AiKeyName::Anthropic => "anthropic",
            AiKeyName::Openai => "openai",
            AiKeyName::Xai => "xai",
            AiKeyName::Compatible => "compatible",
            AiKeyName::Groq => "groq",
        };
        format!("ai:{n}")
    }

    /// The stored AI key, if any. Only the AI module reads values; the UI never sees them.
    pub fn ai_key(&self, name: AiKeyName) -> CoreResult<Option<String>> {
        Ok(self
            .backend
            .get(&Self::ai_account(name))?
            .filter(|v| !v.trim().is_empty()))
    }

    /// None or a blank value deletes the key, anything else replaces it.
    pub fn ai_apply(&self, name: AiKeyName, value: Option<&str>) -> CoreResult<()> {
        let account = Self::ai_account(name);
        match value.map(str::trim).filter(|v| !v.is_empty()) {
            Some(v) => self.backend.set(&account, v),
            None => self.backend.delete(&account),
        }
    }

    pub fn ai_presence(&self) -> CoreResult<AiKeyPresence> {
        let has = |n| self.ai_key(n).map(|k| k.is_some());
        Ok(AiKeyPresence {
            anthropic: has(AiKeyName::Anthropic)?,
            openai: has(AiKeyName::Openai)?,
            xai: has(AiKeyName::Xai)?,
            compatible: has(AiKeyName::Compatible)?,
            groq: has(AiKeyName::Groq)?,
        })
    }

    pub fn delete_all(&self, conn_id: &str) -> CoreResult<()> {
        for kind in SecretKind::ALL {
            self.backend.delete(&kind.account(conn_id))?;
        }
        Ok(())
    }
}

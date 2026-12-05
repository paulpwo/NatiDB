//! Connection store (T2): connections.json in the config dir, atomic writes, no secrets.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::model::{ConnectionConfig, Engine, SecretsInput, SecretsPresence, SshAuth};
use crate::paths::AppPaths;
use crate::Core;

/// On-disk shape: versioned so the format can evolve.
#[derive(Serialize, Deserialize)]
struct FileFormat {
    version: u32,
    connections: Vec<ConnectionConfig>,
}

const FORMAT_VERSION: u32 = 1;

#[derive(Clone)]
pub struct ConnectionStore {
    pub file: PathBuf,
    /// Serializes read-modify-write cycles inside the process.
    write_lock: Arc<Mutex<()>>,
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn is_hex_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|ch| ch.is_ascii_hexdigit())
}

/// Rejects configs the rest of the app cannot use. Nothing is persisted on error.
pub fn validate(config: &ConnectionConfig) -> CoreResult<()> {
    let bad = |m: &str| Err(CoreError::Invalid(m.to_string()));
    if config.name.trim().is_empty() {
        return bad("connection name must not be empty");
    }
    if let Some(color) = &config.color {
        if !is_hex_color(color) {
            return Err(CoreError::Invalid(format!(
                "color must look like #rrggbb, got {color:?}"
            )));
        }
    }
    if config.engine == Engine::Sqlite {
        if config
            .sqlite_path
            .as_deref()
            .is_none_or(|p| p.trim().is_empty())
        {
            return bad("sqlite connections need a database file (sqlite path)");
        }
        if config.ssh.is_some() {
            return bad("an SSH tunnel does not apply to sqlite connections");
        }
    } else {
        if config.host.trim().is_empty() {
            return bad("host must not be empty");
        }
        if config.port == 0 {
            return bad("port must not be 0");
        }
    }
    if let Some(ssh) = &config.ssh {
        if ssh.host.trim().is_empty() {
            return bad("SSH host must not be empty");
        }
        if ssh.port == 0 {
            return bad("SSH port must not be 0");
        }
        if ssh.username.trim().is_empty() {
            return bad("SSH username must not be empty");
        }
        if let SshAuth::KeyFile { path } = &ssh.auth {
            if path.trim().is_empty() {
                return bad("SSH key file path must not be empty");
            }
        }
    }
    Ok(())
}

/// Writes `bytes` to `path` through a sibling tmp file: fsync, then rename, mode 0600 on Unix.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> CoreResult<()> {
    let dir = path
        .parent()
        .ok_or_else(|| CoreError::Other(format!("{} has no parent directory", path.display())))?;
    std::fs::create_dir_all(dir)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4()));

    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let result = (|| -> std::io::Result<()> {
        let mut f = opts.open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)?;
        #[cfg(unix)]
        std::fs::File::open(dir)?.sync_all()?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

impl ConnectionStore {
    pub fn new(paths: &AppPaths) -> Self {
        ConnectionStore {
            file: paths.connections_file(),
            write_lock: Arc::new(Mutex::new(())),
        }
    }

    /// Runs file I/O on the blocking pool (never on an async runtime thread).
    pub async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(ConnectionStore) -> CoreResult<T> + Send + 'static,
    ) -> CoreResult<T> {
        let store = self.clone();
        tokio::task::spawn_blocking(move || f(store))
            .await
            .map_err(|e| CoreError::Other(format!("store task failed: {e}")))?
    }

    fn read(&self) -> CoreResult<Vec<ConnectionConfig>> {
        let text = match std::fs::read_to_string(&self.file) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        if text.trim().is_empty() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_str::<FileFormat>(&text)?.connections)
    }

    fn write(&self, connections: Vec<ConnectionConfig>) -> CoreResult<()> {
        let body = serde_json::to_vec_pretty(&FileFormat {
            version: FORMAT_VERSION,
            connections,
        })?;
        write_atomic(&self.file, &body)
    }

    pub fn list(&self) -> CoreResult<Vec<ConnectionConfig>> {
        self.read()
    }

    pub fn get(&self, id: &str) -> CoreResult<ConnectionConfig> {
        self.read()?
            .into_iter()
            .find(|c| c.id == id)
            .ok_or_else(|| CoreError::NotFound(format!("connection {id}")))
    }

    /// Assigns id and timestamps when `config.id` is empty; returns the stored config.
    /// An update keeps `created_at` and its position in the list.
    pub fn save(&self, mut config: ConnectionConfig) -> CoreResult<ConnectionConfig> {
        validate(&config)?;
        let _guard = self.write_lock.lock().expect("store lock");
        let mut all = self.read()?;
        let stamp = now();
        let existing = if config.id.is_empty() {
            config.id = uuid::Uuid::new_v4().to_string();
            None
        } else {
            all.iter().position(|c| c.id == config.id)
        };
        match existing {
            Some(i) => {
                config.created_at = all[i].created_at.clone();
                config.updated_at = stamp;
                all[i] = config.clone();
            }
            None => {
                config.created_at = stamp.clone();
                config.updated_at = stamp;
                all.push(config.clone());
            }
        }
        self.write(all)?;
        Ok(config)
    }

    pub fn delete(&self, id: &str) -> CoreResult<()> {
        let _guard = self.write_lock.lock().expect("store lock");
        let mut all = self.read()?;
        let before = all.len();
        all.retain(|c| c.id != id);
        if all.len() == before {
            return Err(CoreError::NotFound(format!("connection {id}")));
        }
        self.write(all)
    }
}

impl Core {
    pub async fn list_connections(&self) -> CoreResult<Vec<ConnectionConfig>> {
        self.store.run(|s| s.list()).await
    }

    /// Validates, stores the config (no secrets) and applies the secrets to the keychain.
    pub async fn save_connection(
        &self,
        config: ConnectionConfig,
        secrets: SecretsInput,
    ) -> CoreResult<ConnectionConfig> {
        let saved = self.store.run(move |s| s.save(config)).await?;
        let id = saved.id.clone();
        self.secrets.run(move |s| s.apply(&id, &secrets)).await?;
        Ok(saved)
    }

    /// Disconnects the connection's open sessions, then removes its secrets and its config.
    pub async fn delete_connection(&self, id: &str) -> CoreResult<()> {
        let owned = id.to_string();
        self.store.run(move |s| s.get(&owned).map(|_| ())).await?;
        for session_id in self.sessions.ids_for_connection(id) {
            self.disconnect(&session_id).await.ok();
        }
        let owned = id.to_string();
        self.secrets.run(move |s| s.delete_all(&owned)).await?;
        let owned = id.to_string();
        self.store.run(move |s| s.delete(&owned)).await
    }

    pub async fn secrets_presence(&self, id: &str) -> CoreResult<SecretsPresence> {
        let owned = id.to_string();
        self.secrets.run(move |s| s.presence(&owned)).await
    }
}

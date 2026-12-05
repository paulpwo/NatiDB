//! Session manager (T2): opens tunnels and engine clients, owns them until disconnect.
//!
//! Seams with the engine units:
//! - `sql::SqlClient::connect(&ConnectionConfig, &ResolvedSecrets, &Endpoint)`
//! - `redis::RedisClient::connect(&ConnectionConfig, &ResolvedSecrets, &Endpoint)`

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::error::{CoreError, CoreResult};
use crate::model::{
    ConnectionConfig, Endpoint, Engine, ResolvedSecrets, SecretsInput, SessionInfo, TestResult,
};
use crate::redis::RedisClient;
use crate::sql::SqlClient;
use crate::tls;
use crate::tunnel::{known_hosts_path, KnownHosts, Tunnel};
use crate::Core;

/// The engine client behind a session.
#[derive(Clone)]
pub enum EngineClient {
    Sql(Arc<SqlClient>),
    Redis(Arc<RedisClient>),
}

pub struct Session {
    pub info: SessionInfo,
    pub engine: EngineClient,
    /// Kept alive for the session lifetime; dropped on disconnect.
    pub tunnel: Option<Tunnel>,
}

#[derive(Default)]
pub struct SessionManager {
    sessions: Mutex<HashMap<String, Session>>,
}

impl Session {
    /// Closes the engine client, then drops the tunnel.
    pub async fn close(self) {
        if let EngineClient::Sql(c) = &self.engine {
            c.close().await;
        }
        drop(self.engine);
        drop(self.tunnel);
    }
}

impl SessionManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Session ids that belong to one saved connection.
    pub fn ids_for_connection(&self, connection_id: &str) -> Vec<String> {
        let map = self.sessions.lock().expect("sessions lock");
        map.values()
            .filter(|s| s.info.connection_id == connection_id)
            .map(|s| s.info.session_id.clone())
            .collect()
    }

    pub fn list(&self) -> Vec<SessionInfo> {
        let map = self.sessions.lock().expect("sessions lock");
        map.values().map(|s| s.info.clone()).collect()
    }

    pub fn insert(&self, session: Session) {
        let mut map = self.sessions.lock().expect("sessions lock");
        map.insert(session.info.session_id.clone(), session);
    }

    pub fn remove(&self, session_id: &str) -> Option<Session> {
        self.sessions
            .lock()
            .expect("sessions lock")
            .remove(session_id)
    }

    pub fn sql(&self, session_id: &str) -> CoreResult<Arc<SqlClient>> {
        let map = self.sessions.lock().expect("sessions lock");
        match map.get(session_id).map(|s| &s.engine) {
            Some(EngineClient::Sql(c)) => Ok(c.clone()),
            Some(EngineClient::Redis(_)) => {
                Err(CoreError::Invalid("session is a Redis session".into()))
            }
            None => Err(CoreError::NotFound(format!("session {session_id}"))),
        }
    }

    pub fn redis(&self, session_id: &str) -> CoreResult<Arc<RedisClient>> {
        let map = self.sessions.lock().expect("sessions lock");
        match map.get(session_id).map(|s| &s.engine) {
            Some(EngineClient::Redis(c)) => Ok(c.clone()),
            Some(EngineClient::Sql(_)) => {
                Err(CoreError::Invalid("session is a SQL session".into()))
            }
            None => Err(CoreError::NotFound(format!("session {session_id}"))),
        }
    }

    /// Finds the SQL client that owns an open result cursor (`fetch_page` has no session id).
    pub fn sql_for_query(&self, query_id: &str) -> CoreResult<Arc<SqlClient>> {
        let map = self.sessions.lock().expect("sessions lock");
        map.values()
            .find_map(|s| match &s.engine {
                EngineClient::Sql(c) if c.owns_query(query_id) => Some(c.clone()),
                _ => None,
            })
            .ok_or_else(|| CoreError::NotFound(format!("query {query_id}")))
    }
}

/// Opens tunnel (if configured) and the right engine client for `config`.
///
/// `known_hosts` is where SSH host keys are trusted on first use (deviation from the contract
/// signature: the tunnel needs a place to store them).
pub async fn open_session(
    config: &ConnectionConfig,
    secrets: &ResolvedSecrets,
    known_hosts: &KnownHosts,
) -> CoreResult<Session> {
    let mut notice: Option<String> = None;
    let tunnel = match (&config.ssh, config.engine) {
        (_, Engine::Sqlite) => None,
        (ssh, _) => {
            // Reads the certificate files: off the async threads.
            let tls_cfg = config.tls.clone();
            tokio::task::spawn_blocking(move || tls::validate(&tls_cfg))
                .await
                .map_err(|e| CoreError::Other(format!("tls check failed: {e}")))??;
            match ssh {
                Some(ssh) => {
                    if config.engine == Engine::Redis {
                        // Reject before the tunnel opens; `prefer` (plaintext) is reported to the
                        // UI through the session's notice.
                        notice = tls::redis_tunnel_plan(&config.tls)?.map(str::to_string);
                    }
                    tls::check_tunnel_compat(&config.tls, &config.host)?;
                    let target = Endpoint {
                        host: config.host.clone(),
                        port: config.port,
                    };
                    Some(Tunnel::open(ssh, secrets, &target, known_hosts).await?)
                }
                None => None,
            }
        }
    };
    let endpoint = match &tunnel {
        Some(t) => t.local.clone(),
        None => Endpoint {
            host: config.host.clone(),
            port: config.port,
        },
    };

    // If the engine fails to connect, `tunnel` drops here and closes.
    let engine = connect_engine(config, secrets, &endpoint).await?;

    // Engine clients read the version once while connecting.
    let server_version = match &engine {
        EngineClient::Sql(c) => c.server_version().to_string(),
        EngineClient::Redis(c) => c.server_version().to_string(),
    };

    Ok(Session {
        info: SessionInfo {
            session_id: uuid::Uuid::new_v4().to_string(),
            connection_id: config.id.clone(),
            engine: config.engine,
            server_version,
            notice,
        },
        engine,
        tunnel,
    })
}

/// Engine dispatch: the only place that knows which client serves which engine.
pub async fn connect_engine(
    config: &ConnectionConfig,
    secrets: &ResolvedSecrets,
    endpoint: &Endpoint,
) -> CoreResult<EngineClient> {
    match config.engine {
        Engine::Mysql | Engine::Mariadb | Engine::Postgres | Engine::Sqlite => {
            Ok(EngineClient::Sql(Arc::new(
                SqlClient::connect(config, secrets, endpoint).await?,
            )))
        }
        Engine::Redis => Ok(EngineClient::Redis(Arc::new(
            RedisClient::connect(config, secrets, endpoint).await?,
        ))),
    }
}

impl Core {
    fn known_hosts(&self) -> KnownHosts {
        KnownHosts::new(known_hosts_path(&self.paths.config_dir))
    }

    /// Opens and closes a session with the given config; never stores anything.
    /// Failures come back as `ok: false` with the reason, so the UI can show them inline.
    pub async fn test_connection(
        &self,
        config: ConnectionConfig,
        secrets: SecretsInput,
    ) -> CoreResult<TestResult> {
        let started = std::time::Instant::now();
        let outcome = async {
            crate::store::validate(&config)?;
            let (cid, typed) = (config.id.clone(), secrets.clone());
            let resolved = self
                .secrets
                .run(move |s| s.resolve_with(Some(&cid), &typed))
                .await?;
            open_session(&config, &resolved, &self.known_hosts()).await
        }
        .await;
        let result = match outcome {
            Ok(session) => {
                let version = session.info.server_version.clone();
                session.close().await;
                (true, Some(version).filter(|v| !v.is_empty()), None)
            }
            Err(e) => (false, None, Some(e.to_string())),
        };
        Ok(TestResult {
            ok: result.0,
            server_version: result.1,
            message: result.2,
            elapsed_ms: started.elapsed().as_millis() as u64,
        })
    }

    /// Opens a session for a saved connection and keeps it until `disconnect`.
    pub async fn connect(&self, id: &str) -> CoreResult<SessionInfo> {
        let owned = id.to_string();
        let config = self.store.run(move |s| s.get(&owned)).await?;
        let owned = id.to_string();
        let secrets = self.secrets.run(move |s| s.resolve(&owned)).await?;
        let session = open_session(&config, &secrets, &self.known_hosts()).await?;
        let info = session.info.clone();
        self.sessions.insert(session);
        Ok(info)
    }

    pub async fn disconnect(&self, session_id: &str) -> CoreResult<()> {
        let session = self
            .sessions
            .remove(session_id)
            .ok_or_else(|| CoreError::NotFound(format!("session {session_id}")))?;
        session.close().await;
        Ok(())
    }

    pub async fn list_sessions(&self) -> CoreResult<Vec<SessionInfo>> {
        Ok(self.sessions.list())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_session_is_not_found() {
        let m = SessionManager::new();
        assert!(matches!(m.sql("nope"), Err(CoreError::NotFound(_))));
        assert!(matches!(m.redis("nope"), Err(CoreError::NotFound(_))));
        assert!(m.list().is_empty());
    }
}

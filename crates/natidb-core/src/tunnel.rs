//! SSH local port forward (T2), russh, bound to 127.0.0.1:0.
//!
//! `Tunnel::open` connects to the bastion, authenticates (password, key file or ssh-agent),
//! checks the host key (trust on first use, stored in `known_hosts.json`), proves the bastion can
//! reach the target, and then forwards every connection accepted on the local port through a
//! direct-tcpip channel. Dropping the tunnel aborts the listener and every forwarded connection.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::client::{self, Handle};
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::task::{JoinHandle, JoinSet};

use crate::error::{CoreError, CoreResult};
use crate::model::{Endpoint, ResolvedSecrets, SshAuth, SshConfig};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const KEEPALIVE: Duration = Duration::from_secs(30);

/// Location of the trusted host keys inside the config dir.
pub fn known_hosts_path(config_dir: &Path) -> PathBuf {
    config_dir.join("known_hosts.json")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostKeyStatus {
    /// First time this host is seen: its key was stored.
    Recorded,
    /// Same key as the stored one.
    Trusted,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct KnownHostEntry {
    algorithm: String,
    /// "SHA256:<base64>", the format `ssh-keygen -l` prints.
    fingerprint: String,
}

/// Trust-on-first-use store keyed by "host:port".
pub struct KnownHosts {
    path: PathBuf,
}

/// Serializes read-modify-write of the file across tunnels in this process.
static KNOWN_HOSTS_LOCK: Mutex<()> = Mutex::new(());

impl KnownHosts {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        KnownHosts { path: path.into() }
    }

    fn read(&self) -> CoreResult<BTreeMap<String, KnownHostEntry>> {
        match std::fs::read_to_string(&self.path) {
            Ok(t) if t.trim().is_empty() => Ok(BTreeMap::new()),
            Ok(t) => Ok(serde_json::from_str(&t)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(e.into()),
        }
    }

    /// Records an unknown host, accepts a matching key, and fails hard on a changed key.
    pub fn verify(
        &self,
        host: &str,
        port: u16,
        algorithm: &str,
        fingerprint: &str,
    ) -> CoreResult<HostKeyStatus> {
        let _guard = KNOWN_HOSTS_LOCK.lock().expect("known hosts lock");
        let key = format!("{}:{port}", host.to_lowercase());
        let mut all = self.read()?;
        match all.get(&key) {
            Some(known) if known.fingerprint == fingerprint => Ok(HostKeyStatus::Trusted),
            Some(known) => Err(CoreError::HostKeyChanged(format!(
                "SSH host key for {key} has changed: stored {}, server presented {fingerprint}. \
                 This can mean the server was reinstalled or that someone is intercepting the \
                 connection. If the change is expected, remove the \"{key}\" entry from {} and \
                 connect again.",
                known.fingerprint,
                self.path.display()
            ))),
            None => {
                all.insert(
                    key,
                    KnownHostEntry {
                        algorithm: algorithm.to_string(),
                        fingerprint: fingerprint.to_string(),
                    },
                );
                crate::store::write_atomic(&self.path, &serde_json::to_vec_pretty(&all)?)?;
                Ok(HostKeyStatus::Recorded)
            }
        }
    }
}

/// russh handler that applies trust-on-first-use. The reason for a rejection is kept aside because
/// russh only reports "unknown key".
struct Client {
    host: String,
    port: u16,
    known_hosts: KnownHosts,
    rejection: Arc<Mutex<Option<CoreError>>>,
}

impl client::Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let (algorithm, fingerprint) = match key {
            PublicKeyOrCertificate::PublicKey { key, .. } => (
                key.algorithm().to_string(),
                key.fingerprint(HashAlg::Sha256).to_string(),
            ),
            PublicKeyOrCertificate::Certificate(cert) => (
                cert.algorithm().to_string(),
                cert.public_key().fingerprint(HashAlg::Sha256).to_string(),
            ),
        };
        // The trust file is read and rewritten synchronously: keep it off the async threads.
        let known_hosts = KnownHosts::new(&self.known_hosts.path);
        let (host, port) = (self.host.clone(), self.port);
        let verdict = tokio::task::spawn_blocking(move || {
            known_hosts.verify(&host, port, &algorithm, &fingerprint)
        })
        .await
        .unwrap_or_else(|e| Err(CoreError::Other(format!("known hosts task failed: {e}"))));
        match verdict {
            Ok(_) => Ok(true),
            Err(e) => {
                *self.rejection.lock().expect("rejection lock") = Some(e);
                Ok(false)
            }
        }
    }
}

/// A live forward. Dropping it closes the tunnel.
pub struct Tunnel {
    /// Local end the engine client must connect to (always 127.0.0.1:<port>).
    pub local: Endpoint,
    /// Accept loop; owns the SSH session and every forwarded connection.
    task: JoinHandle<()>,
}

fn expand_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(path),
    }
}

impl Tunnel {
    /// Opens the SSH session and forwards a local port to `target` as seen from the bastion.
    /// Agent auth uses `SSH_AUTH_SOCK`.
    pub async fn open(
        ssh: &SshConfig,
        secrets: &ResolvedSecrets,
        target: &Endpoint,
        known_hosts: &KnownHosts,
    ) -> CoreResult<Tunnel> {
        let agent = std::env::var_os("SSH_AUTH_SOCK").map(PathBuf::from);
        Self::open_with_agent(ssh, secrets, target, known_hosts, agent.as_deref()).await
    }

    /// Like `open` with an explicit ssh-agent socket (None when no agent is available).
    pub async fn open_with_agent(
        ssh: &SshConfig,
        secrets: &ResolvedSecrets,
        target: &Endpoint,
        known_hosts: &KnownHosts,
        agent_socket: Option<&Path>,
    ) -> CoreResult<Tunnel> {
        let bastion = format!("{}:{}", ssh.host, ssh.port);
        let rejection = Arc::new(Mutex::new(None));
        let handler = Client {
            host: ssh.host.clone(),
            port: ssh.port,
            known_hosts: KnownHosts::new(&known_hosts.path),
            rejection: rejection.clone(),
        };
        let config = Arc::new(client::Config {
            keepalive_interval: Some(KEEPALIVE),
            keepalive_max: 3,
            nodelay: true,
            ..Default::default()
        });

        let connected = tokio::time::timeout(
            CONNECT_TIMEOUT,
            client::connect(config, (ssh.host.as_str(), ssh.port), handler),
        )
        .await;
        let mut handle = match connected {
            Err(_) => {
                return Err(CoreError::Tunnel(format!(
                    "SSH connection to {bastion} timed out after {}s",
                    CONNECT_TIMEOUT.as_secs()
                )))
            }
            Ok(Err(e)) => {
                if let Some(reason) = rejection.lock().expect("rejection lock").take() {
                    return Err(reason);
                }
                return Err(CoreError::Tunnel(format!(
                    "could not connect to SSH server {bastion}: {e}"
                )));
            }
            Ok(Ok(h)) => h,
        };

        authenticate(&mut handle, ssh, secrets, &bastion, agent_socket).await?;

        // Prove now that the bastion reaches the target, so the user gets one clear error here
        // instead of an opaque connection reset from the database driver later.
        let probe = handle
            .channel_open_direct_tcpip(target.host.clone(), target.port.into(), "127.0.0.1", 0)
            .await
            .map_err(|e| {
                CoreError::Tunnel(format!(
                    "SSH server {bastion} could not reach {}:{}: {e}",
                    target.host, target.port
                ))
            })?;
        let _ = probe.close().await;

        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let handle = Arc::new(handle);
        let target = target.clone();
        let task = tokio::spawn(async move {
            let mut forwards = JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        let Ok((socket, peer)) = accepted else { break };
                        let handle = handle.clone();
                        let target = target.clone();
                        forwards.spawn(async move {
                            if let Err(e) = forward(&handle, socket, peer, &target).await {
                                tracing::warn!("tunnel forward to {}:{} failed: {e}", target.host, target.port);
                            }
                        });
                    }
                    Some(_) = forwards.join_next(), if !forwards.is_empty() => {}
                }
            }
        });

        Ok(Tunnel {
            local: Endpoint {
                host: "127.0.0.1".into(),
                port,
            },
            task,
        })
    }

    pub fn local_port(&self) -> u16 {
        self.local.port
    }

    /// False once the accept loop has ended.
    pub fn is_alive(&self) -> bool {
        !self.task.is_finished()
    }
}

impl Drop for Tunnel {
    // Aborting the accept loop drops the SSH handle and the JoinSet, which aborts every forward.
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Pumps one local socket through a direct-tcpip channel until either side closes.
async fn forward(
    handle: &Handle<Client>,
    mut socket: tokio::net::TcpStream,
    peer: std::net::SocketAddr,
    target: &Endpoint,
) -> Result<(), String> {
    let channel = handle
        .channel_open_direct_tcpip(
            target.host.clone(),
            target.port.into(),
            peer.ip().to_string(),
            peer.port().into(),
        )
        .await
        .map_err(|e| e.to_string())?;
    let mut stream = channel.into_stream();
    tokio::io::copy_bidirectional(&mut socket, &mut stream)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn auth_failed(ssh: &SshConfig, bastion: &str, method: &str, hint: &str) -> CoreError {
    CoreError::Tunnel(format!(
        "SSH authentication failed for {}@{bastion} using {method}. {hint}",
        ssh.username
    ))
}

async fn authenticate(
    handle: &mut Handle<Client>,
    ssh: &SshConfig,
    secrets: &ResolvedSecrets,
    bastion: &str,
    agent_socket: Option<&Path>,
) -> CoreResult<()> {
    let wire = |e: russh::Error| {
        CoreError::Tunnel(format!("SSH authentication with {bastion} broke: {e}"))
    };
    match &ssh.auth {
        SshAuth::Password => {
            let password = secrets.ssh_password.clone().ok_or_else(|| {
                CoreError::Tunnel(format!(
                    "no SSH password is stored for {}@{bastion}; enter it in the connection settings",
                    ssh.username
                ))
            })?;
            let res = handle
                .authenticate_password(ssh.username.clone(), password)
                .await
                .map_err(wire)?;
            if res.success() {
                Ok(())
            } else {
                Err(auth_failed(
                    ssh,
                    bastion,
                    "a password",
                    "Check the username and password.",
                ))
            }
        }
        SshAuth::KeyFile { path } => {
            let key_path = expand_home(path);
            // Reading and decrypting the key is blocking work (KDF rounds can take a while).
            let (path, passphrase) = (key_path.clone(), secrets.ssh_key_passphrase.clone());
            let key = tokio::task::spawn_blocking(move || {
                russh::keys::load_secret_key(&path, passphrase.as_deref())
            })
            .await
            .map_err(|e| CoreError::Tunnel(format!("SSH key loading failed: {e}")))?
            .map_err(|e| {
                let hint = if secrets.ssh_key_passphrase.is_none() {
                    " (if the key is encrypted, set its passphrase)"
                } else {
                    " (check the passphrase)"
                };
                CoreError::Tunnel(format!(
                    "cannot load SSH key {}: {e}{hint}",
                    key_path.display()
                ))
            })?;
            let hash = handle
                .best_supported_rsa_hash()
                .await
                .map_err(wire)?
                .flatten();
            let res = handle
                .authenticate_publickey(
                    ssh.username.clone(),
                    PrivateKeyWithHashAlg::new(Arc::new(key), hash),
                )
                .await
                .map_err(wire)?;
            if res.success() {
                Ok(())
            } else {
                Err(auth_failed(
                    ssh,
                    bastion,
                    &format!("key {}", key_path.display()),
                    "The server did not accept this key.",
                ))
            }
        }
        SshAuth::Agent => authenticate_agent(handle, ssh, bastion, agent_socket).await,
    }
}

#[cfg(unix)]
async fn authenticate_agent(
    handle: &mut Handle<Client>,
    ssh: &SshConfig,
    bastion: &str,
    agent_socket: Option<&Path>,
) -> CoreResult<()> {
    use russh::keys::agent::{client::AgentClient, AgentIdentity};

    let socket = agent_socket.ok_or_else(|| {
        CoreError::Tunnel("ssh-agent is not available: SSH_AUTH_SOCK is not set".into())
    })?;
    let mut agent = AgentClient::connect_uds(socket).await.map_err(|e| {
        CoreError::Tunnel(format!(
            "cannot reach ssh-agent at {}: {e}",
            socket.display()
        ))
    })?;
    let identities = agent
        .request_identities()
        .await
        .map_err(|e| CoreError::Tunnel(format!("ssh-agent refused to list its keys: {e}")))?;
    let keys: Vec<_> = identities
        .into_iter()
        .filter_map(|i| match i {
            AgentIdentity::PublicKey { key, .. } => Some(key),
            _ => None,
        })
        .collect();
    if keys.is_empty() {
        return Err(CoreError::Tunnel(
            "ssh-agent holds no keys; add one with ssh-add".into(),
        ));
    }
    let hash = handle
        .best_supported_rsa_hash()
        .await
        .map_err(|e| CoreError::Tunnel(format!("SSH negotiation with {bastion} broke: {e}")))?
        .flatten();
    for key in keys {
        match handle
            .authenticate_publickey_with(ssh.username.clone(), key, hash, &mut agent)
            .await
        {
            Ok(res) if res.success() => return Ok(()),
            Ok(_) | Err(_) => continue,
        }
    }
    Err(auth_failed(
        ssh,
        bastion,
        "ssh-agent",
        "None of the agent's keys was accepted.",
    ))
}

#[cfg(not(unix))]
async fn authenticate_agent(
    _handle: &mut Handle<Client>,
    _ssh: &SshConfig,
    _bastion: &str,
    _agent_socket: Option<&Path>,
) -> CoreResult<()> {
    Err(CoreError::Tunnel(
        "ssh-agent authentication is only supported on Unix in this version".into(),
    ))
}

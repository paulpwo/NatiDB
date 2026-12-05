//! SSH tunnel: trust-on-first-use host keys, error reporting, and (with NATIDB_IT=1) real
//! forwarding through the dev bastion on 127.0.0.1:12222.

mod common;

use std::path::Path;

use natidb_core::model::{Endpoint, ResolvedSecrets, SshAuth, SshConfig};
use natidb_core::tunnel::{HostKeyStatus, KnownHosts, Tunnel};
use natidb_core::CoreError;
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;

use common::{dev_dir, skip_without_it};

#[test]
fn host_keys_are_recorded_then_trusted() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("known_hosts.json");
    let kh = KnownHosts::new(&path);
    assert_eq!(
        kh.verify("Bastion.Example", 22, "ssh-ed25519", "SHA256:aaa")
            .unwrap(),
        HostKeyStatus::Recorded
    );
    assert_eq!(
        kh.verify("bastion.example", 22, "ssh-ed25519", "SHA256:aaa")
            .unwrap(),
        HostKeyStatus::Trusted
    );
    // Same host on another port is a different entry.
    assert_eq!(
        kh.verify("bastion.example", 2222, "ssh-ed25519", "SHA256:bbb")
            .unwrap(),
        HostKeyStatus::Recorded
    );
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(json["bastion.example:22"]["fingerprint"], "SHA256:aaa");
    assert_eq!(json["bastion.example:22"]["algorithm"], "ssh-ed25519");
    assert!(json["bastion.example:2222"].is_object());
}

#[test]
fn changed_host_key_is_a_hard_error_naming_host_and_both_fingerprints() {
    let tmp = tempfile::tempdir().unwrap();
    let kh = KnownHosts::new(tmp.path().join("known_hosts.json"));
    kh.verify("bastion.example", 22, "ssh-ed25519", "SHA256:old")
        .unwrap();
    let err = kh
        .verify("bastion.example", 22, "ssh-ed25519", "SHA256:new")
        .unwrap_err();
    assert!(matches!(err, CoreError::HostKeyChanged(_)), "{err:?}");
    let msg = err.to_string();
    assert!(msg.contains("bastion.example:22"), "{msg}");
    assert!(
        msg.contains("SHA256:old") && msg.contains("SHA256:new"),
        "{msg}"
    );
    // The stored key is not silently replaced.
    assert!(kh
        .verify("bastion.example", 22, "ssh-ed25519", "SHA256:old")
        .is_ok());
}

fn password_ssh(port: u16) -> SshConfig {
    SshConfig {
        host: "127.0.0.1".into(),
        port,
        username: "natidb".into(),
        auth: SshAuth::Password,
    }
}

fn secrets_pw(pw: &str) -> ResolvedSecrets {
    ResolvedSecrets {
        ssh_password: Some(pw.into()),
        ..Default::default()
    }
}

fn target(host: &str, port: u16) -> Endpoint {
    Endpoint {
        host: host.into(),
        port,
    }
}

#[tokio::test]
async fn unreachable_ssh_server_names_the_address() {
    let tmp = tempfile::tempdir().unwrap();
    let kh = KnownHosts::new(tmp.path().join("kh.json"));
    // Port 1 on loopback refuses immediately.
    let err = match Tunnel::open(&password_ssh(1), &secrets_pw("x"), &target("db", 3306), &kh).await
    {
        Ok(_) => panic!("must not open"),
        Err(e) => e,
    };
    assert!(matches!(err, CoreError::Tunnel(_)), "{err:?}");
    assert!(err.to_string().contains("127.0.0.1:1"), "{err}");
}

// ---- integration tests against the dev bastion ----

/// OpenSSH 10 penalizes a source address after failed logins, and every client reaches the
/// bastion from the same docker NAT address, so a connection can be refused ("Disconnected")
/// because of failures elsewhere. Wait that out instead of flaking; any other error returns.
async fn open_patient(
    ssh: &SshConfig,
    secrets: &ResolvedSecrets,
    target: &Endpoint,
    kh: &KnownHosts,
) -> natidb_core::CoreResult<Tunnel> {
    let agent = std::env::var_os("SSH_AUTH_SOCK").map(std::path::PathBuf::from);
    open_agent_patient(ssh, secrets, target, kh, agent.as_deref()).await
}

async fn open_agent_patient(
    ssh: &SshConfig,
    secrets: &ResolvedSecrets,
    target: &Endpoint,
    kh: &KnownHosts,
    agent: Option<&Path>,
) -> natidb_core::CoreResult<Tunnel> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
    loop {
        match Tunnel::open_with_agent(ssh, secrets, target, kh, agent).await {
            Err(CoreError::Tunnel(m))
                if m.ends_with("Disconnected") && std::time::Instant::now() < deadline =>
            {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
            other => return other,
        }
    }
}

const BASTION: u16 = 12222;

fn key_ssh(file: &str) -> SshConfig {
    SshConfig {
        host: "127.0.0.1".into(),
        port: BASTION,
        username: "natidb".into(),
        auth: SshAuth::KeyFile {
            path: dev_dir()
                .join("ssh")
                .join(file)
                .to_string_lossy()
                .into_owned(),
        },
    }
}

fn scratch_known_hosts() -> (tempfile::TempDir, KnownHosts) {
    let tmp = tempfile::tempdir().unwrap();
    let kh = KnownHosts::new(tmp.path().join("known_hosts.json"));
    (tmp, kh)
}

/// Reads the MySQL server greeting (protocol 10 + version string) through the forwarded port.
async fn mysql_greeting(port: u16) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut buf = vec![0u8; 64];
    let n = tokio::time::timeout(std::time::Duration::from_secs(10), s.read(&mut buf))
        .await
        .expect("greeting timed out")
        .unwrap();
    assert!(n > 5, "short greeting");
    assert_eq!(buf[4], 10, "mysql protocol version");
    let end = buf[5..n].iter().position(|b| *b == 0).unwrap();
    String::from_utf8_lossy(&buf[5..5 + end]).into_owned()
}

#[tokio::test]
async fn it_password_tunnel_forwards_mysql_greeting() {
    if skip_without_it("it_password_tunnel_forwards_mysql_greeting") {
        return;
    }
    let (_tmp, kh) = scratch_known_hosts();
    let t = open_patient(
        &password_ssh(BASTION),
        &secrets_pw("natidb"),
        &target("mysql", 3306),
        &kh,
    )
    .await
    .unwrap();
    assert_eq!(t.local.host, "127.0.0.1");
    assert_ne!(t.local_port(), 0);
    assert!(t.is_alive());
    let version = mysql_greeting(t.local_port()).await;
    assert!(version.starts_with("8.4"), "{version}");
    // The same tunnel serves several connections, also in parallel.
    let (a, b) = tokio::join!(
        mysql_greeting(t.local_port()),
        mysql_greeting(t.local_port())
    );
    assert_eq!(a, b);
}

#[tokio::test]
async fn it_key_tunnel_runs_a_real_postgres_query() {
    if skip_without_it("it_key_tunnel_runs_a_real_postgres_query") {
        return;
    }
    use sqlx::{Connection, Row};
    let (_tmp, kh) = scratch_known_hosts();
    let t = open_patient(
        &key_ssh("id_ed25519"),
        &ResolvedSecrets::default(),
        &target("postgres", 5432),
        &kh,
    )
    .await
    .unwrap();
    let opts = sqlx::postgres::PgConnectOptions::new()
        .host("127.0.0.1")
        .port(t.local_port())
        .username("natidb")
        .password("natidb")
        .database("natidb")
        .ssl_mode(sqlx::postgres::PgSslMode::Disable);
    let mut conn = sqlx::PgConnection::connect_with(&opts).await.unwrap();
    let row = sqlx::query("SELECT 20 + 22 AS answer, current_database() AS db")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(row.get::<i32, _>("answer"), 42);
    assert_eq!(row.get::<String, _>("db"), "natidb");
    // Session-scoped table, prefixed anyway so parallel writers never collide.
    sqlx::query("CREATE TEMP TABLE t2_tunnel_probe (id int)")
        .execute(&mut conn)
        .await
        .unwrap();
    sqlx::query("INSERT INTO t2_tunnel_probe VALUES (1), (2), (3)")
        .execute(&mut conn)
        .await
        .unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM t2_tunnel_probe")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(n, 3);
}

#[tokio::test]
async fn it_key_with_passphrase() {
    if skip_without_it("it_key_with_passphrase") {
        return;
    }
    let (_tmp, kh) = scratch_known_hosts();
    let good = ResolvedSecrets {
        ssh_key_passphrase: Some("natidb".into()),
        ..Default::default()
    };
    let t = open_patient(
        &key_ssh("id_ed25519_pass"),
        &good,
        &target("mysql", 3306),
        &kh,
    )
    .await
    .unwrap();
    assert!(mysql_greeting(t.local_port()).await.starts_with("8.4"));
    drop(t);

    // Missing and wrong passphrases say what is wrong.
    let err = open_patient(
        &key_ssh("id_ed25519_pass"),
        &ResolvedSecrets::default(),
        &target("mysql", 3306),
        &kh,
    )
    .await
    .err()
    .expect("encrypted key without passphrase must fail");
    assert!(err.to_string().contains("passphrase"), "{err}");
    let bad = ResolvedSecrets {
        ssh_key_passphrase: Some("wrong".into()),
        ..Default::default()
    };
    let err = open_patient(
        &key_ssh("id_ed25519_pass"),
        &bad,
        &target("mysql", 3306),
        &kh,
    )
    .await
    .err()
    .expect("wrong passphrase must fail");
    assert!(err.to_string().contains("cannot load SSH key"), "{err}");
}

#[tokio::test]
async fn it_wrong_password_and_missing_password_errors() {
    if skip_without_it("it_wrong_password_and_missing_password_errors") {
        return;
    }
    let (_tmp, kh) = scratch_known_hosts();
    let err = open_patient(
        &password_ssh(BASTION),
        &secrets_pw("nope"),
        &target("mysql", 3306),
        &kh,
    )
    .await
    .err()
    .expect("wrong password must fail");
    let msg = err.to_string();
    assert!(matches!(err, CoreError::Tunnel(_)));
    assert!(
        msg.contains("authentication failed") && msg.contains("natidb@127.0.0.1:12222"),
        "{msg}"
    );

    let err = open_patient(
        &password_ssh(BASTION),
        &ResolvedSecrets::default(),
        &target("mysql", 3306),
        &kh,
    )
    .await
    .err()
    .expect("no password must fail");
    assert!(err.to_string().contains("no SSH password"), "{err}");
}

#[tokio::test]
async fn it_unreachable_target_fails_at_open_with_a_clear_message() {
    if skip_without_it("it_unreachable_target_fails_at_open_with_a_clear_message") {
        return;
    }
    let (_tmp, kh) = scratch_known_hosts();
    for t in [target("mysql", 1), target("t2-no-such-host.invalid", 3306)] {
        let err = open_patient(&password_ssh(BASTION), &secrets_pw("natidb"), &t, &kh)
            .await
            .err()
            .expect("unreachable target must fail");
        let msg = err.to_string();
        assert!(
            msg.contains("could not reach") && msg.contains(&format!("{}:{}", t.host, t.port)),
            "{msg}"
        );
    }
}

#[tokio::test]
async fn it_tofu_records_then_rejects_a_changed_key() {
    if skip_without_it("it_tofu_records_then_rejects_a_changed_key") {
        return;
    }
    let (tmp, kh) = scratch_known_hosts();
    let path = tmp.path().join("known_hosts.json");
    open_patient(
        &password_ssh(BASTION),
        &secrets_pw("natidb"),
        &target("mysql", 3306),
        &kh,
    )
    .await
    .unwrap();
    let mut json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let real = json["127.0.0.1:12222"]["fingerprint"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(real.starts_with("SHA256:"), "{real}");

    // Second connect trusts the stored key.
    open_patient(
        &password_ssh(BASTION),
        &secrets_pw("natidb"),
        &target("mysql", 3306),
        &kh,
    )
    .await
    .unwrap();

    // Simulate a different server key by editing the stored fingerprint.
    json["127.0.0.1:12222"]["fingerprint"] = "SHA256:ThisIsNotTheRealKeyFingerprint".into();
    std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    let err = open_patient(
        &password_ssh(BASTION),
        &secrets_pw("natidb"),
        &target("mysql", 3306),
        &kh,
    )
    .await
    .err()
    .expect("changed key must be rejected");
    assert!(matches!(err, CoreError::HostKeyChanged(_)), "{err:?}");
    let msg = err.to_string();
    assert!(msg.contains("127.0.0.1:12222"), "{msg}");
    assert!(
        msg.contains("SHA256:ThisIsNotTheRealKeyFingerprint") && msg.contains(&real),
        "{msg}"
    );
}

#[tokio::test]
async fn it_drop_closes_the_listener() {
    if skip_without_it("it_drop_closes_the_listener") {
        return;
    }
    let (_tmp, kh) = scratch_known_hosts();
    let t = open_patient(
        &password_ssh(BASTION),
        &secrets_pw("natidb"),
        &target("mysql", 3306),
        &kh,
    )
    .await
    .unwrap();
    let port = t.local_port();
    // Hold a live forwarded connection while dropping.
    let mut held = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut greeting = [0u8; 16];
    held.read_exact(&mut greeting).await.unwrap();
    drop(t);
    // The listener goes away shortly after the abort lands.
    let mut closed = false;
    for _ in 0..50 {
        if TcpStream::connect(("127.0.0.1", port)).await.is_err() {
            closed = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(closed, "listener still accepting after drop");
    // And the held forwarded connection ends (EOF or reset) instead of hanging.
    let mut rest = Vec::new();
    let ended = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        held.read_to_end(&mut rest),
    )
    .await;
    assert!(ended.is_ok(), "forwarded connection survived the tunnel");
}

/// ssh-agent child that is killed on drop.
struct Agent {
    child: std::process::Child,
    sock: std::path::PathBuf,
}

impl Agent {
    fn start(dir: &Path) -> Agent {
        let sock = dir.join("agent.sock");
        let child = std::process::Command::new("ssh-agent")
            .args(["-D", "-a"])
            .arg(&sock)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("ssh-agent");
        for _ in 0..100 {
            if sock.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(sock.exists(), "ssh-agent socket missing");
        Agent { child, sock }
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[tokio::test]
async fn it_agent_auth() {
    if skip_without_it("it_agent_auth") {
        return;
    }
    let (tmp, kh) = scratch_known_hosts();
    let ssh = SshConfig {
        host: "127.0.0.1".into(),
        port: BASTION,
        username: "natidb".into(),
        auth: SshAuth::Agent,
    };

    // No agent socket at all: clear error.
    let err = open_agent_patient(
        &ssh,
        &ResolvedSecrets::default(),
        &target("mysql", 3306),
        &kh,
        None,
    )
    .await
    .err()
    .expect("no agent");
    assert!(err.to_string().contains("SSH_AUTH_SOCK"), "{err}");

    // Agent without keys.
    let agent = Agent::start(tmp.path());
    let err = open_agent_patient(
        &ssh,
        &ResolvedSecrets::default(),
        &target("mysql", 3306),
        &kh,
        Some(&agent.sock),
    )
    .await
    .err()
    .expect("empty agent");
    assert!(err.to_string().contains("no keys"), "{err}");

    // Agent holding the dev key.
    let status = std::process::Command::new("ssh-add")
        .arg(dev_dir().join("ssh/id_ed25519"))
        .env("SSH_AUTH_SOCK", &agent.sock)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("ssh-add");
    assert!(status.success(), "ssh-add failed");
    let t = open_agent_patient(
        &ssh,
        &ResolvedSecrets::default(),
        &target("mysql", 3306),
        &kh,
        Some(&agent.sock),
    )
    .await
    .unwrap();
    assert!(mysql_greeting(t.local_port()).await.starts_with("8.4"));
}

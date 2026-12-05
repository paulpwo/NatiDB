//! Redis client (T4): async redis-rs ConnectionManager, SCAN browsing, typed value reads and a
//! redis-cli style command console.

use std::time::Duration;

use redis::aio::{ConnectionManager, ConnectionManagerConfig};
use redis::{
    Client, ClientTlsConfig, Cmd, ConnectionAddr, IntoConnectionInfo, RedisConnectionInfo,
    RedisError, TlsCertificates, Value,
};
use serde_json::json;

use crate::error::{CoreError, CoreResult};
use crate::model::{
    ConnectionConfig, Endpoint, RedisKey, RedisScan, RedisValue, ResolvedSecrets, StreamEntry,
    TlsConfig, TlsMode,
};
use crate::tls;
use crate::Core;

/// Collections returned to the UI are capped; `total` carries the real size.
const COLLECTION_CAP: usize = 1000;
/// String values above this many bytes are cut; the UI gets the real length.
const STRING_CAP: u64 = 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_SCAN_COUNT: u32 = 200;
const MAX_SCAN_COUNT: u32 = 10_000;

/// Commands that turn the shared connection into a stream; the console cannot serve them.
const STREAMING_COMMANDS: [&str; 6] = [
    "SUBSCRIBE",
    "PSUBSCRIBE",
    "SSUBSCRIBE",
    "MONITOR",
    "SYNC",
    "PSYNC",
];

/// Reads allowed on a read-only connection. A command with subcommands lists the allowed ones.
const READ_COMMANDS: &[&str] = &[
    "GET",
    "MGET",
    "STRLEN",
    "GETRANGE",
    "EXISTS",
    "TYPE",
    "TTL",
    "PTTL",
    "EXPIRETIME",
    "SCAN",
    "KEYS",
    "DBSIZE",
    "INFO",
    "PING",
    "ECHO",
    "TIME",
    "HGET",
    "HMGET",
    "HGETALL",
    "HKEYS",
    "HVALS",
    "HLEN",
    "HEXISTS",
    "HSCAN",
    "HSTRLEN",
    "LRANGE",
    "LLEN",
    "LINDEX",
    "LPOS",
    "SMEMBERS",
    "SISMEMBER",
    "SMISMEMBER",
    "SCARD",
    "SSCAN",
    "SRANDMEMBER",
    "ZRANGE",
    "ZRANGEBYSCORE",
    "ZREVRANGE",
    "ZCARD",
    "ZSCORE",
    "ZMSCORE",
    "ZRANK",
    "ZREVRANK",
    "ZCOUNT",
    "ZSCAN",
    "XRANGE",
    "XREVRANGE",
    "XLEN",
    "XINFO",
    "SELECT",
    "COMMAND",
    "PEXPIRETIME",
    "ZREVRANGEBYSCORE",
];

/// Allowed subcommands for commands that mix reads and writes.
const READ_SUBCOMMANDS: [(&str, &[&str]); 4] = [
    (
        "OBJECT",
        &["ENCODING", "FREQ", "IDLETIME", "REFCOUNT", "HELP"],
    ),
    ("MEMORY", &["USAGE"]),
    ("CLIENT", &["INFO", "LIST"]),
    ("CONFIG", &["GET"]),
];

/// True when the parsed command only reads data. Everything not listed is treated as a write.
pub fn is_read_command(args: &[Vec<u8>]) -> bool {
    let upper = |a: &[u8]| String::from_utf8_lossy(a).to_uppercase();
    let Some(first) = args.first() else {
        return false;
    };
    let name = upper(first);
    if let Some((_, allowed)) = READ_SUBCOMMANDS.iter().find(|(n, _)| *n == name) {
        return args
            .get(1)
            .is_some_and(|s| allowed.contains(&upper(s).as_str()));
    }
    match name.as_str() {
        // Defensive: reject a STORE option on the range reads (ZRANGESTORE is not listed anyway).
        "ZRANGE" | "ZRANGEBYSCORE" | "ZREVRANGE" | "ZREVRANGEBYSCORE" => {
            !args.iter().any(|a| upper(a) == "STORE")
        }
        // SELECT only switches the logical database; COMMAND only describes commands.
        n => READ_COMMANDS.contains(&n),
    }
}

pub struct RedisClient {
    pub db: u8,
    read_only: bool,
    manager: ConnectionManager,
    version: String,
}

fn db_err(e: RedisError) -> CoreError {
    CoreError::Database(e.to_string())
}

/// Bytes as UTF-8 when valid, else `0x` + hex.
pub fn display_bytes(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => format!("0x{}", hex::encode(bytes)),
    }
}

/// Splits a redis-cli style line into binary-safe arguments: whitespace separated, double quotes
/// with `\n \r \t \b \a \xHH` escapes, single quotes with `\'`.
pub fn parse_command_line(line: &str) -> CoreResult<Vec<Vec<u8>>> {
    #[derive(PartialEq)]
    enum Mode {
        Bare,
        Double,
        Single,
    }
    let unbalanced = || CoreError::Invalid("unbalanced quotes in request".into());
    let b = line.as_bytes();
    let n = b.len();
    let is_space = |c: u8| c.is_ascii_whitespace();
    let hex_val = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut args = Vec::new();
    let mut i = 0;
    loop {
        while i < n && is_space(b[i]) {
            i += 1;
        }
        if i >= n {
            break;
        }
        let mut cur = Vec::new();
        let mut mode = Mode::Bare;
        loop {
            match mode {
                Mode::Double => {
                    if i >= n {
                        return Err(unbalanced());
                    }
                    if b[i] == b'\\' && i + 3 < n && b[i + 1] == b'x' {
                        if let (Some(h), Some(l)) = (hex_val(b[i + 2]), hex_val(b[i + 3])) {
                            cur.push(h * 16 + l);
                            i += 4;
                            continue;
                        }
                    }
                    if b[i] == b'\\' && i + 1 < n {
                        cur.push(match b[i + 1] {
                            b'n' => b'\n',
                            b'r' => b'\r',
                            b't' => b'\t',
                            b'b' => 8,
                            b'a' => 7,
                            other => other,
                        });
                        i += 2;
                    } else if b[i] == b'"' {
                        if i + 1 < n && !is_space(b[i + 1]) {
                            return Err(unbalanced());
                        }
                        i += 1;
                        break;
                    } else {
                        cur.push(b[i]);
                        i += 1;
                    }
                }
                Mode::Single => {
                    if i >= n {
                        return Err(unbalanced());
                    }
                    if b[i] == b'\\' && i + 1 < n && b[i + 1] == b'\'' {
                        cur.push(b'\'');
                        i += 2;
                    } else if b[i] == b'\'' {
                        if i + 1 < n && !is_space(b[i + 1]) {
                            return Err(unbalanced());
                        }
                        i += 1;
                        break;
                    } else {
                        cur.push(b[i]);
                        i += 1;
                    }
                }
                Mode::Bare => {
                    if i >= n || is_space(b[i]) {
                        break;
                    }
                    match b[i] {
                        b'"' => mode = Mode::Double,
                        b'\'' => mode = Mode::Single,
                        c => cur.push(c),
                    }
                    i += 1;
                }
            }
        }
        args.push(cur);
    }
    if args.is_empty() {
        return Err(CoreError::Invalid("empty command".into()));
    }
    Ok(args)
}

/// Maps a RESP reply to JSON: nil -> null, arrays, maps, ints, strings (hex when binary),
/// server errors -> `{ "error": "..." }`.
pub fn reply_to_json(value: &Value) -> serde_json::Value {
    match value {
        Value::Nil => json!(null),
        Value::Int(i) => json!(i),
        Value::BulkString(b) => json!(display_bytes(b)),
        Value::SimpleString(s) => json!(s),
        Value::Okay => json!("OK"),
        Value::Boolean(b) => json!(b),
        Value::Double(d) => serde_json::Number::from_f64(*d)
            .map(serde_json::Value::Number)
            .unwrap_or_else(|| json!(d.to_string())),
        Value::VerbatimString { text, .. } => json!(text),
        Value::BigNumber(n) => json!(format!("{n:?}")),
        Value::Array(items) | Value::Set(items) => {
            serde_json::Value::Array(items.iter().map(reply_to_json).collect())
        }
        Value::Push { data, .. } => {
            serde_json::Value::Array(data.iter().map(reply_to_json).collect())
        }
        Value::Map(pairs) => {
            let mut map = serde_json::Map::new();
            for (k, v) in pairs {
                let key = match reply_to_json(k) {
                    serde_json::Value::String(s) => s,
                    other => other.to_string(),
                };
                map.insert(key, reply_to_json(v));
            }
            serde_json::Value::Object(map)
        }
        Value::Attribute { data, .. } => reply_to_json(data),
        Value::ServerError(e) => json!({ "error": server_error_text(e.code(), e.details()) }),
        _ => json!(null),
    }
}

fn server_error_text(code: &str, detail: Option<&str>) -> String {
    match detail {
        Some(d) => format!("{code} {d}"),
        None => code.to_string(),
    }
}

fn read_pem(path: &str) -> CoreResult<Vec<u8>> {
    std::fs::read(path)
        .map_err(|e| CoreError::Io(std::io::Error::new(e.kind(), format!("{path}: {e}"))))
}

/// CA and optional client certificate/key from the config, read from disk.
fn tls_certificates(tls: &TlsConfig) -> CoreResult<TlsCertificates> {
    let client_tls = match (&tls.client_cert_path, &tls.client_key_path) {
        (Some(cert), Some(key)) => Some(ClientTlsConfig {
            client_cert: read_pem(cert)?,
            client_key: read_pem(key)?,
        }),
        (None, None) => None,
        _ => {
            return Err(CoreError::Invalid(
                "client certificate and client key must be set together".into(),
            ))
        }
    };
    let root_cert = tls.ca_cert_path.as_deref().map(read_pem).transpose()?;
    Ok(TlsCertificates {
        client_tls,
        root_cert,
    })
}

fn build_client(
    config: &ConnectionConfig,
    secrets: &ResolvedSecrets,
    endpoint: &Endpoint,
    use_tls: bool,
) -> CoreResult<Client> {
    let mut redis_info =
        RedisConnectionInfo::default().set_db(i64::from(config.redis_db.unwrap_or(0)));
    if let Some(user) = config.username.as_deref().filter(|u| !u.is_empty()) {
        redis_info = redis_info.set_username(user);
    }
    if let Some(pass) = secrets.password.as_deref().filter(|p| !p.is_empty()) {
        redis_info = redis_info.set_password(pass);
    }
    if use_tls {
        let certs = tls_certificates(&config.tls)?;
        let info = ConnectionAddr::TcpTls {
            host: endpoint.host.clone(),
            port: endpoint.port,
            insecure: false,
            tls_params: None,
        }
        .into_connection_info()
        .map_err(db_err)?
        .set_redis_settings(redis_info);
        Client::build_with_tls(info, certs).map_err(db_err)
    } else {
        let info = ConnectionAddr::Tcp(endpoint.host.clone(), endpoint.port)
            .into_connection_info()
            .map_err(db_err)?
            .set_redis_settings(redis_info);
        Client::open(info).map_err(db_err)
    }
}

/// `build_client` on the blocking pool: it reads the PEM files from disk.
async fn build_client_blocking(
    config: &ConnectionConfig,
    secrets: &ResolvedSecrets,
    endpoint: &Endpoint,
    use_tls: bool,
) -> CoreResult<Client> {
    let (config, secrets, endpoint) = (config.clone(), secrets.clone(), endpoint.clone());
    tokio::task::spawn_blocking(move || build_client(&config, &secrets, &endpoint, use_tls))
        .await
        .map_err(|e| CoreError::Other(format!("TLS setup failed: {e}")))?
}

async fn open_manager(client: Client) -> CoreResult<ConnectionManager> {
    let cfg = ConnectionManagerConfig::new()
        .set_connection_timeout(Some(CONNECT_TIMEOUT))
        .set_response_timeout(Some(RESPONSE_TIMEOUT))
        .set_number_of_retries(2);
    match tokio::time::timeout(
        CONNECT_TIMEOUT,
        ConnectionManager::new_with_config(client, cfg),
    )
    .await
    {
        Ok(r) => r.map_err(db_err),
        Err(_) => Err(CoreError::Database(
            "connection timed out after 10 s".into(),
        )),
    }
}

fn value_text(v: &Value) -> String {
    match v {
        Value::SimpleString(s) => s.clone(),
        Value::BulkString(b) => display_bytes(b),
        Value::Okay => "OK".into(),
        _ => String::new(),
    }
}

fn value_int(v: &Value) -> i64 {
    match v {
        Value::Int(i) => *i,
        _ => -2,
    }
}

impl RedisClient {
    /// Seam used by `session::connect_engine`. `endpoint` is where to dial (tunnel or direct).
    ///
    /// TLS: `prefer` tries TLS and falls back to plain; every other mode except `disable` requires
    /// TLS and verifies the server certificate against the configured CA (or the system roots).
    /// redis-rs is built without its insecure verifier, so `require` cannot skip verification.
    pub async fn connect(
        config: &ConnectionConfig,
        secrets: &ResolvedSecrets,
        endpoint: &Endpoint,
    ) -> CoreResult<RedisClient> {
        // Through an SSH tunnel the certificate cannot be verified against 127.0.0.1: plaintext only.
        let via_tunnel = config.ssh.is_some();
        let tunnel_warning = if via_tunnel {
            tls::redis_tunnel_plan(&config.tls)?
        } else {
            None
        };
        if let Some(w) = tunnel_warning {
            tracing::warn!("{w}");
        }
        let manager = match config.tls.mode {
            _ if via_tunnel => {
                open_manager(build_client_blocking(config, secrets, endpoint, false).await?)
                    .await
                    .map_err(|e| match tunnel_warning {
                        Some(w) => CoreError::Database(format!("{e} ({w})")),
                        None => e,
                    })?
            }
            TlsMode::Disable => {
                open_manager(build_client_blocking(config, secrets, endpoint, false).await?).await?
            }
            TlsMode::Prefer => {
                // Bad certificate files are a config error, not a reason to fall back.
                let tls_client = build_client_blocking(config, secrets, endpoint, true).await?;
                match open_manager(tls_client).await {
                    Ok(m) => m,
                    Err(e) if is_auth_error(&e) => return Err(e),
                    Err(_) => {
                        open_manager(build_client_blocking(config, secrets, endpoint, false).await?)
                            .await?
                    }
                }
            }
            _ => {
                open_manager(build_client_blocking(config, secrets, endpoint, true).await?).await?
            }
        };
        let mut conn = manager.clone();
        let info: String = redis::cmd("INFO")
            .arg("server")
            .query_async(&mut conn)
            .await
            .map_err(db_err)?;
        let version = info
            .lines()
            .find_map(|l| l.strip_prefix("redis_version:"))
            .unwrap_or("")
            .trim()
            .to_string();
        Ok(RedisClient {
            db: config.redis_db.unwrap_or(0),
            read_only: config.read_only,
            manager,
            version,
        })
    }

    pub fn server_version(&self) -> &str {
        &self.version
    }

    /// One SCAN page; TYPE and PTTL for the page travel in a single pipeline.
    pub async fn scan(&self, pattern: &str, cursor: &str, count: u32) -> CoreResult<RedisScan> {
        if cursor.is_empty() || !cursor.bytes().all(|c| c.is_ascii_digit()) {
            return Err(CoreError::Invalid(format!(
                "invalid SCAN cursor: {cursor:?}"
            )));
        }
        let pattern = if pattern.is_empty() { "*" } else { pattern };
        let count = if count == 0 {
            DEFAULT_SCAN_COUNT
        } else {
            count.min(MAX_SCAN_COUNT)
        };
        let mut conn = self.manager.clone();
        let (next, raw_keys): (String, Vec<Vec<u8>>) = redis::cmd("SCAN")
            .arg(cursor)
            .arg("MATCH")
            .arg(pattern)
            .arg("COUNT")
            .arg(count)
            .query_async(&mut conn)
            .await
            .map_err(db_err)?;
        // SCAN may repeat a key inside one page.
        let mut keys_raw: Vec<Vec<u8>> = Vec::with_capacity(raw_keys.len());
        let mut seen = std::collections::HashSet::new();
        for k in raw_keys {
            if seen.insert(k.clone()) {
                keys_raw.push(k);
            }
        }
        let mut keys = Vec::with_capacity(keys_raw.len());
        if !keys_raw.is_empty() {
            let mut pipe = redis::pipe();
            for k in &keys_raw {
                pipe.cmd("TYPE").arg(k.as_slice());
                pipe.cmd("PTTL").arg(k.as_slice());
            }
            let replies: Vec<Value> = pipe.query_async(&mut conn).await.map_err(db_err)?;
            for (k, pair) in keys_raw.iter().zip(replies.chunks(2)) {
                let pttl = value_int(&pair[1]);
                keys.push(RedisKey {
                    key: String::from_utf8_lossy(k).into_owned(),
                    kind: value_text(&pair[0]),
                    // Round up so a key with 400 ms left still reads as 1 s, not as expired.
                    ttl: if pttl < 0 { pttl } else { (pttl + 999) / 1000 },
                });
            }
        }
        Ok(RedisScan { cursor: next, keys })
    }

    /// Reads a key as a typed value; collections are capped at 1000 items with their real total.
    pub async fn get(&self, key: &str) -> CoreResult<RedisValue> {
        let mut c = self.manager.clone();
        let kind: String = redis::cmd("TYPE")
            .arg(key)
            .query_async(&mut c)
            .await
            .map_err(db_err)?;
        let cap = COLLECTION_CAP as i64 - 1;
        match kind.as_str() {
            "none" => Ok(RedisValue::None),
            "string" => {
                let len: u64 = redis::cmd("STRLEN")
                    .arg(key)
                    .query_async(&mut c)
                    .await
                    .map_err(db_err)?;
                let truncated = len > STRING_CAP;
                let v: Option<Vec<u8>> = if truncated {
                    redis::cmd("GETRANGE")
                        .arg(key)
                        .arg(0)
                        .arg(STRING_CAP - 1)
                        .query_async(&mut c)
                        .await
                        .map_err(db_err)?
                } else {
                    redis::cmd("GET")
                        .arg(key)
                        .query_async(&mut c)
                        .await
                        .map_err(db_err)?
                };
                Ok(match v {
                    Some(b) => RedisValue::String {
                        value: display_bytes(&b),
                        truncated,
                        total_len: truncated.then_some(len),
                    },
                    None => RedisValue::None,
                })
            }
            "list" => {
                let (total, items): (u64, Vec<Vec<u8>>) = redis::pipe()
                    .cmd("LLEN")
                    .arg(key)
                    .cmd("LRANGE")
                    .arg(key)
                    .arg(0)
                    .arg(cap)
                    .query_async(&mut c)
                    .await
                    .map_err(db_err)?;
                Ok(RedisValue::List {
                    items: items.iter().map(|b| display_bytes(b)).collect(),
                    total,
                })
            }
            "hash" => {
                let total: u64 = redis::cmd("HLEN")
                    .arg(key)
                    .query_async(&mut c)
                    .await
                    .map_err(db_err)?;
                let flat = collect_scan(&mut c, "HSCAN", key, COLLECTION_CAP * 2).await?;
                let mut entries: Vec<(String, String)> = flat
                    .chunks(2)
                    .filter(|p| p.len() == 2)
                    .map(|p| (display_bytes(&p[0]), display_bytes(&p[1])))
                    .collect();
                entries.sort();
                Ok(RedisValue::Hash { entries, total })
            }
            "set" => {
                let total: u64 = redis::cmd("SCARD")
                    .arg(key)
                    .query_async(&mut c)
                    .await
                    .map_err(db_err)?;
                let raw = collect_scan(&mut c, "SSCAN", key, COLLECTION_CAP).await?;
                let mut members: Vec<String> = raw.iter().map(|b| display_bytes(b)).collect();
                members.sort();
                Ok(RedisValue::Set { members, total })
            }
            "zset" => {
                let (total, members): (u64, Vec<(Vec<u8>, f64)>) = redis::pipe()
                    .cmd("ZCARD")
                    .arg(key)
                    .cmd("ZRANGE")
                    .arg(key)
                    .arg(0)
                    .arg(cap)
                    .arg("WITHSCORES")
                    .query_async(&mut c)
                    .await
                    .map_err(db_err)?;
                Ok(RedisValue::ZSet {
                    members: members
                        .iter()
                        .map(|(m, s)| (display_bytes(m), *s))
                        .collect(),
                    total,
                })
            }
            "stream" => {
                let (total, raw): (u64, Value) = redis::pipe()
                    .cmd("XLEN")
                    .arg(key)
                    .cmd("XRANGE")
                    .arg(key)
                    .arg("-")
                    .arg("+")
                    .arg("COUNT")
                    .arg(COLLECTION_CAP)
                    .query_async(&mut c)
                    .await
                    .map_err(db_err)?;
                Ok(RedisValue::Stream {
                    entries: parse_stream_entries(&raw),
                    total,
                })
            }
            other => Err(CoreError::Invalid(format!("unsupported key type: {other}"))),
        }
    }

    /// Runs one console line and returns the RESP reply as JSON. Server errors are returned as
    /// `{ "error": "..." }`; only transport failures and bad input are `Err`.
    pub async fn command(&self, line: &str) -> CoreResult<serde_json::Value> {
        let args = parse_command_line(line)?;
        let name = String::from_utf8_lossy(&args[0]).to_uppercase();
        if STREAMING_COMMANDS.contains(&name.as_str()) {
            return Err(CoreError::Invalid(format!(
                "{name} is not supported in the console"
            )));
        }
        if self.read_only && !is_read_command(&args) {
            return Err(CoreError::ReadOnly(format!(
                "{name} is blocked on a read-only connection"
            )));
        }
        let mut cmd = Cmd::new();
        for a in &args {
            cmd.arg(a.as_slice());
        }
        let mut c = self.manager.clone();
        match cmd.query_async::<Value>(&mut c).await {
            Ok(v) => Ok(reply_to_json(&v)),
            Err(e) => match e.code() {
                Some(code) => Ok(json!({ "error": server_error_text(code, e.detail()) })),
                None => Err(db_err(e)),
            },
        }
    }
}

fn is_auth_error(e: &CoreError) -> bool {
    let s = e.to_string().to_lowercase();
    s.contains("auth") || s.contains("noauth") || s.contains("wrongpass")
}

/// HSCAN / SSCAN until `cap` flat items are collected or the cursor wraps.
async fn collect_scan(
    c: &mut ConnectionManager,
    command: &str,
    key: &str,
    cap: usize,
) -> CoreResult<Vec<Vec<u8>>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut cursor = "0".to_string();
    loop {
        let (next, mut items): (String, Vec<Vec<u8>>) = redis::cmd(command)
            .arg(key)
            .arg(&cursor)
            .arg("COUNT")
            .arg(COLLECTION_CAP)
            .query_async(c)
            .await
            .map_err(db_err)?;
        out.append(&mut items);
        cursor = next;
        if cursor == "0" || out.len() >= cap {
            break;
        }
    }
    out.truncate(cap);
    Ok(out)
}

/// XRANGE reply: array of [id, [field, value, ...]].
fn parse_stream_entries(raw: &Value) -> Vec<StreamEntry> {
    let Value::Array(entries) = raw else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|e| {
            let Value::Array(parts) = e else { return None };
            let id = value_text(parts.first()?);
            let fields = match parts.get(1) {
                Some(Value::Array(flat)) => flat
                    .chunks(2)
                    .filter(|p| p.len() == 2)
                    .map(|p| (value_text(&p[0]), value_text(&p[1])))
                    .collect(),
                _ => Vec::new(),
            };
            Some(StreamEntry { id, fields })
        })
        .collect()
}

impl Core {
    pub async fn redis_scan(
        &self,
        session_id: &str,
        pattern: &str,
        cursor: &str,
        count: u32,
    ) -> CoreResult<RedisScan> {
        self.sessions
            .redis(session_id)?
            .scan(pattern, cursor, count)
            .await
    }

    pub async fn redis_get(&self, session_id: &str, key: &str) -> CoreResult<RedisValue> {
        self.sessions.redis(session_id)?.get(key).await
    }

    pub async fn redis_command(
        &self,
        session_id: &str,
        line: &str,
    ) -> CoreResult<serde_json::Value> {
        self.sessions.redis(session_id)?.command(line).await
    }
}

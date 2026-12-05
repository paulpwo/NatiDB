/*
 * Pure logic of the connection dialog: defaults per engine, draft <-> config mapping,
 * validation and the SecretsInput payload. The Svelte dialog only binds to a draft.
 */
import type { ConnectionConfig, Engine, SecretsInput, TlsMode } from "../api/types";

export const ENGINES: { id: Engine; label: string; port: number }[] = [
  { id: "postgres", label: "PostgreSQL", port: 5432 },
  { id: "mysql", label: "MySQL", port: 3306 },
  { id: "mariadb", label: "MariaDB", port: 3306 },
  { id: "sqlite", label: "SQLite", port: 0 },
  { id: "redis", label: "Redis", port: 6379 },
];

export const TLS_MODES: { id: TlsMode; label: string }[] = [
  { id: "disable", label: "Disable" },
  { id: "prefer", label: "Prefer" },
  { id: "require", label: "Require" },
  { id: "verifyCa", label: "Verify CA" },
  { id: "verifyFull", label: "Verify full" },
];

export type SshAuthKind = "password" | "keyFile" | "agent";

export interface SecretField {
  value: string;
  /** The user typed in the field. */
  touched: boolean;
  /** The user asked to delete the stored secret. */
  clear: boolean;
}

export interface Draft {
  config: ConnectionConfig;
  ssh: { enabled: boolean; host: string; port: number; username: string; authKind: SshAuthKind; keyPath: string | null };
  secrets: { password: SecretField; sshPassword: SecretField; sshKeyPassphrase: SecretField };
}

export type FormErrors = Partial<
  Record<
    | "name"
    | "host"
    | "port"
    | "sqlitePath"
    | "redisDb"
    | "color"
    | "sshHost"
    | "sshPort"
    | "sshUser"
    | "sshKeyPath"
    | "tlsCa"
    | "tlsClientCert"
    | "tlsClientKey",
    string
  >
>;

/** Deep copy that also works on Svelte state proxies (structuredClone does not). */
const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v));

const defaultPort = (engine: Engine) => ENGINES.find((e) => e.id === engine)!.port;
const emptySecret = (): SecretField => ({ value: "", touched: false, clear: false });

export function isValidHex(value: string): boolean {
  return /^#[0-9a-fA-F]{6}$/.test(value);
}

export function newDraft(engine: Engine = "postgres"): Draft {
  const draft: Draft = {
    config: {
      id: "",
      name: "",
      engine,
      color: null,
      folder: null,
      host: "localhost",
      port: defaultPort(engine),
      database: null,
      username: null,
      sqlitePath: null,
      redisDb: null,
      ssh: null,
      tls: { mode: "prefer", caCertPath: null, clientCertPath: null, clientKeyPath: null },
      readOnly: false,
      createdAt: "",
      updatedAt: "",
    },
    ssh: { enabled: false, host: "", port: 22, username: "", authKind: "password", keyPath: null },
    secrets: { password: emptySecret(), sshPassword: emptySecret(), sshKeyPassphrase: emptySecret() },
  };
  changeEngine(draft, engine, "postgres");
  return draft;
}

export function draftFromConfig(config: ConnectionConfig): Draft {
  const draft = newDraft(config.engine);
  draft.config = clone(config);
  if (config.ssh) {
    const { auth } = config.ssh;
    draft.ssh = {
      enabled: true,
      host: config.ssh.host,
      port: config.ssh.port,
      username: config.ssh.username,
      authKind: auth.kind,
      keyPath: auth.kind === "keyFile" ? auth.path : null,
    };
  }
  return draft;
}

/** Applies the defaults of a new engine. The port follows only while it is still a default. */
export function changeEngine(draft: Draft, engine: Engine, from: Engine = draft.config.engine): void {
  const c = draft.config;
  if (c.port === 0 || c.port === defaultPort(from)) c.port = defaultPort(engine);
  c.engine = engine;
  if (engine === "sqlite") {
    c.host = "";
    c.port = 0;
    c.redisDb = null;
    c.tls.mode = "disable";
    draft.ssh.enabled = false;
    return;
  }
  if (!c.host) c.host = "localhost";
  if (engine === "redis") {
    c.redisDb ??= 0;
    if (c.tls.mode === "prefer") c.tls.mode = "disable";
  } else {
    c.redisDb = null;
    if (c.tls.mode === "disable" && from === "sqlite") c.tls.mode = "prefer";
  }
}

export function validate(draft: Draft): FormErrors {
  const { config: c, ssh } = draft;
  const e: FormErrors = {};
  if (!c.name.trim()) e.name = "Give the connection a name.";
  if (c.engine === "sqlite") {
    if (!c.sqlitePath?.trim()) e.sqlitePath = "Choose a database file.";
  } else {
    if (!c.host.trim()) e.host = "Host is required.";
    if (!Number.isInteger(c.port) || c.port < 1 || c.port > 65535) e.port = "Port must be 1-65535.";
  }
  if (c.engine === "redis" && c.redisDb !== null) {
    if (!Number.isInteger(c.redisDb) || c.redisDb < 0 || c.redisDb > 255) e.redisDb = "Database index must be 0-255.";
  }
  if (c.color && !isValidHex(c.color)) e.color = "Use a color like #e5484d.";
  if (c.engine !== "sqlite" && ssh.enabled) {
    if (!ssh.host.trim()) e.sshHost = "SSH host is required.";
    if (!Number.isInteger(ssh.port) || ssh.port < 1 || ssh.port > 65535) e.sshPort = "Port must be 1-65535.";
    if (!ssh.username.trim()) e.sshUser = "SSH user is required.";
    if (ssh.authKind === "keyFile" && !ssh.keyPath?.trim()) e.sshKeyPath = "Choose a private key file.";
  }
  if (c.engine !== "sqlite") {
    if (c.tls.clientCertPath && !c.tls.clientKeyPath) e.tlsClientKey = "A client certificate needs its key.";
    if (c.tls.clientKeyPath && !c.tls.clientCertPath) e.tlsClientCert = "A client key needs its certificate.";
    if (c.tls.mode === "verifyCa" && !c.tls.caCertPath) e.tlsCa = "Verify CA needs a CA certificate.";
  }
  return e;
}

const orNull = (v: string | null | undefined) => (v && v.trim() ? v.trim() : null);

/** Normalized config ready for save_connection. */
export function toConfig(draft: Draft): ConnectionConfig {
  const c = clone(draft.config);
  const sqlite = c.engine === "sqlite";
  c.name = c.name.trim();
  c.host = sqlite ? "" : c.host.trim();
  c.port = sqlite ? 0 : c.port;
  c.database = sqlite || c.engine === "redis" ? null : orNull(c.database);
  c.username = sqlite ? null : orNull(c.username);
  c.sqlitePath = sqlite ? orNull(c.sqlitePath) : null;
  c.redisDb = c.engine === "redis" ? (c.redisDb ?? 0) : null;
  c.folder = orNull(c.folder);
  c.color = orNull(c.color);
  c.tls = {
    mode: sqlite ? "disable" : c.tls.mode,
    caCertPath: sqlite ? null : orNull(c.tls.caCertPath),
    clientCertPath: sqlite ? null : orNull(c.tls.clientCertPath),
    clientKeyPath: sqlite ? null : orNull(c.tls.clientKeyPath),
  };
  const s = draft.ssh;
  c.ssh =
    !sqlite && s.enabled
      ? {
          host: s.host.trim(),
          port: s.port,
          username: s.username.trim(),
          auth:
            s.authKind === "keyFile"
              ? { kind: "keyFile", path: (s.keyPath ?? "").trim() }
              : { kind: s.authKind },
        }
      : null;
  return c;
}

function secretValue(field: SecretField): string | undefined {
  if (field.clear) return "";
  return field.touched && field.value !== "" ? field.value : undefined;
}

/** SecretsInput: omitted keeps the stored secret, "" deletes it. */
export function buildSecrets(draft: Draft): SecretsInput {
  const out: SecretsInput = {};
  const { config, ssh, secrets } = draft;
  const set = <K extends keyof SecretsInput>(key: K, field: SecretField) => {
    const v = secretValue(field);
    if (v !== undefined) out[key] = v;
  };
  if (config.engine !== "sqlite") {
    set("password", secrets.password);
    if (ssh.enabled && ssh.authKind === "password") set("sshPassword", secrets.sshPassword);
    if (ssh.enabled && ssh.authKind === "keyFile") set("sshKeyPassphrase", secrets.sshKeyPassphrase);
  }
  return out;
}

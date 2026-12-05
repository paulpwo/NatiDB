// TypeScript mirror of crates/natidb-core/src/model.rs. Keep both in sync; see docs/ARCHITECTURE.md.

export type Engine = "mysql" | "mariadb" | "postgres" | "sqlite" | "redis";

export type SshAuth = { kind: "password" } | { kind: "keyFile"; path: string } | { kind: "agent" };

export interface SshConfig {
  host: string;
  port: number;
  username: string;
  auth: SshAuth;
}

export type TlsMode = "disable" | "prefer" | "require" | "verifyCa" | "verifyFull";

export interface TlsConfig {
  mode: TlsMode;
  caCertPath: string | null;
  clientCertPath: string | null;
  clientKeyPath: string | null;
}

export interface ConnectionConfig {
  /** UUID v4; empty on save means "assign one". */
  id: string;
  name: string;
  engine: Engine;
  /** "#rrggbb" */
  color: string | null;
  folder: string | null;
  host: string;
  port: number;
  database: string | null;
  username: string | null;
  sqlitePath: string | null;
  redisDb: number | null;
  ssh: SshConfig | null;
  tls: TlsConfig;
  readOnly: boolean;
  /** RFC 3339 */
  createdAt: string;
  /** RFC 3339 */
  updatedAt: string;
}

/** Write-only. Missing/null keeps the stored value, "" deletes it. */
export interface SecretsInput {
  password?: string | null;
  sshPassword?: string | null;
  sshKeyPassphrase?: string | null;
}

export interface SecretsPresence {
  password: boolean;
  sshPassword: boolean;
  sshKeyPassphrase: boolean;
}

export interface SessionInfo {
  sessionId: string;
  connectionId: string;
  engine: Engine;
  serverVersion: string;
  /** Warning to show once when the session opens (for example an insecure fallback). */
  notice?: string;
}

export interface TestResult {
  ok: boolean;
  serverVersion: string | null;
  message: string | null;
  elapsedMs: number;
}

export interface Column {
  name: string;
  typeName: string;
}

/** null | boolean | number | string. Bytes arrive as "0x..." hex. */
export type Cell = null | boolean | number | string;

export interface Page {
  rows: Cell[][];
  done: boolean;
  /** True when a value over 64 KiB was cut. */
  truncated: boolean;
}

export interface TableSort {
  column: string;
  desc: boolean;
}

/** One page of a table, read with LIMIT/OFFSET on the session's metadata pool. */
export interface TablePageRequest {
  object: DbObjectRef;
  /** The user's WHERE text; the backend refuses statement terminators. */
  filter: string | null;
  sort: TableSort[];
  offset: number;
  limit: number;
}

export interface TablePage {
  columns: Column[];
  rows: Cell[][];
  hasMore: boolean;
  /** True when a value over 64 KiB was cut. */
  truncated: boolean;
  elapsedMs: number;
  /** True when no total order was available (no primary key / row identifier). */
  unstableOrder?: boolean;
}

/** A save dialog the user confirmed; chunks are appended to this file by id. */
export interface ExportHandle {
  id: string;
  path: string;
}

export type StatementResult =
  | { kind: "rows"; queryId: string; sql: string; columns: Column[]; firstPage: Page; elapsedMs: number }
  | { kind: "affected"; sql: string; rowsAffected: number; elapsedMs: number }
  | { kind: "error"; sql: string; message: string };

export interface DbObjectRef {
  database: string | null;
  schema: string | null;
  name: string;
}

export type ObjectKind =
  | "database"
  | "schema"
  | "table"
  | "view"
  | "materializedView"
  | "function"
  | "procedure"
  | "sequence";

export interface DbObject {
  kind: ObjectKind;
  name: string;
  schema: string | null;
  database: string | null;
  comment: string | null;
}

export interface ColumnInfo {
  name: string;
  typeName: string;
  nullable: boolean;
  default: string | null;
  primaryKey: boolean;
  comment: string | null;
}

export interface IndexInfo {
  name: string;
  columns: string[];
  unique: boolean;
  primary: boolean;
}

export interface TableInfo {
  object: DbObjectRef;
  columns: ColumnInfo[];
  indexes: IndexInfo[];
  rowEstimate: number | null;
  ddl: string | null;
}

export interface ColumnValue {
  column: string;
  value: Cell;
}

export interface RowUpdate {
  key: ColumnValue[];
  set: ColumnValue[];
}

export interface RowInsert {
  values: ColumnValue[];
}

export interface RowDelete {
  key: ColumnValue[];
}

/** Pending changes of the table viewer; applied updates first, then inserts, then deletes. */
export interface TableEdits {
  updates: RowUpdate[];
  inserts: RowInsert[];
  deletes: RowDelete[];
}

export interface StatementFailure {
  /** Position in the statement list: updates, then inserts, then deletes, each in pending order. */
  index: number;
  /** Statements that ran before this one (= index); saved only on non-transactional engines. */
  applied: number;
  /** The statement with its values rendered for reading. */
  statement: string;
  message: string;
}

export interface ApplyResult {
  ok: boolean;
  statements: number;
  rowsAffected: number;
  failure: StatementFailure | null;
}

export interface CompletionTable {
  schema: string | null;
  name: string;
  columns: string[];
}

export interface CompletionSchema {
  tables: CompletionTable[];
}

export interface RedisKey {
  key: string;
  kind: string;
  /** Seconds; -1 = no expiry, -2 = missing. */
  ttl: number;
}

export interface RedisScan {
  cursor: string;
  keys: RedisKey[];
}

export interface StreamEntry {
  id: string;
  fields: [string, string][];
}

/** Collections are capped at 1000 items; `total` is the real size. */
export type RedisValue =
  | { kind: "string"; value: string; truncated?: boolean; totalLength?: number }
  | { kind: "hash"; entries: [string, string][]; total: number }
  | { kind: "list"; items: string[]; total: number }
  | { kind: "set"; members: string[]; total: number }
  | { kind: "zset"; members: [string, number][]; total: number }
  | { kind: "stream"; entries: StreamEntry[]; total: number }
  | { kind: "none" };

export interface ScriptFile {
  path: string;
  name: string;
  connectionId: string | null;
  /** Database (MySQL/MariaDB) or schema (Postgres) the script runs in. */
  database?: string;
  modifiedAt: string;
}

export interface TabState {
  id: string;
  kind: "sql" | "table" | "redis";
  path: string | null;
  connectionId: string | null;
  cursor: number | null;
  scrollTop: number | null;
  object: DbObjectRef | null;
  /** Database or schema of a "sql" tab; absent in workspaces saved before it existed. */
  database?: string;
}

export interface WorkspaceState {
  tabs: TabState[];
  activeTab: string | null;
  sidebarWidth: number;
  theme: string;
}

export interface ThemeDef {
  id: string;
  name: string;
  kind: "dark" | "light";
  colors: Record<string, string>;
}

export interface HistoryEntry {
  id: string;
  connectionId: string;
  sql: string;
  executedAt: string;
  elapsedMs: number;
  ok: boolean;
  rows: number | null;
}

/** Every command rejects with this shape. */
export interface AppError {
  code: string;
  message: string;
}

// ---------------------------------------------------------------------------
// AI query assistant (mirror of model.rs). Nothing the agent produces is run.
// ---------------------------------------------------------------------------

/** "compatible" = any OpenAI-compatible endpoint with a custom base URL. */
export type AiProvider = "anthropic" | "openai" | "xai" | "compatible";
/** Keychain slots; "groq" is only used for voice transcription. */
export type AiKeyName = "anthropic" | "openai" | "xai" | "compatible" | "groq";

export interface AiKeyPresence {
  anthropic: boolean;
  openai: boolean;
  xai: boolean;
  compatible: boolean;
  groq: boolean;
}

/** Empty model = provider default; baseUrl is required for "compatible". */
export interface AiConfig {
  provider: AiProvider;
  model: string;
  baseUrl: string | null;
}

export interface AiTestResult {
  ok: boolean;
  message: string;
}

export interface AiGenerateRequest {
  requestId: string;
  sessionId: string;
  database: string | null;
  prompt: string;
  config: AiConfig;
  allowSamples: boolean;
}

export interface AiQuery {
  title: string;
  description: string;
  sql: string;
  tables: string[];
  assumptions: string[];
  /** True for a data change (INSERT/UPDATE/DELETE); its header carries a warning. Never run. */
  writes: boolean;
}

export interface AiRejectedQuery {
  title: string;
  reason: string;
}

export interface AiResult {
  queries: AiQuery[];
  rejected: AiRejectedQuery[];
  /** Ready-to-insert SQL: each accepted query under its header comment block. */
  text: string;
  notes: string | null;
}

/** Payload of the "ai-progress" event. */
export interface AiProgress {
  requestId: string;
  message: string;
}

export type TranscriptionProvider = "openai" | "groq";

export interface AiTranscribeRequest {
  provider: TranscriptionProvider;
  audioBase64: string;
  mime: string;
  language: string | null;
}

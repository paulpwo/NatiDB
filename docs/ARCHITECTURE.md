# NatiDB architecture contract (v1)

This file is the contract every unit codes against. Changing a signature here is a parent decision.

## Layout

```
Cargo.toml                 workspace: crates/natidb-core, src-tauri
crates/natidb-core/        all logic, no Tauri dependency
  src/lib.rs               pub mod ...; pub struct Core; pub use error::*
  src/error.rs             CoreError (thiserror) + serializable AppError {code, message}
  src/model.rs             shared serde types (camelCase on the wire)
  src/paths.rs             AppPaths {config_dir, data_dir, scripts_dir, themes_dir}
  src/store.rs        T2   connections.json CRUD (atomic write: tmp + rename)
  src/secrets.rs      T2   keyring wrapper (service "NatiDB", account "<conn-id>:<kind>")
  src/tunnel.rs       T2   SSH local port forward (russh), 127.0.0.1:0
  src/tls.rs          T2   TlsConfig -> driver options helpers
  src/session.rs      T2   SessionManager: connect/disconnect, owns tunnels + EngineClient
  src/sql/            T3   SqlClient (sqlx Any-free: one enum over MySqlPool/PgPool/SqlitePool), cursors, cancel, metadata
  src/redis.rs        T4   RedisClient
  src/files.rs        T6   scripts dir, open/save, recent list, workspace session state
  src/themes.rs       T5   user theme JSON discovery/validation
  src/history.rs      T8   query history (JSON lines per connection)
src-tauri/src/lib.rs       builds Core, manage(Core), registers EVERY command (T1 registers all, units never edit lib.rs)
src-tauri/src/commands/{connections,query,meta,redis,files,themes,history}.rs   one owner each
src/lib/api/types.ts       TS mirror of model.rs (T1; later changes by parent only)
src/lib/api/*.ts           typed invoke wrappers, one file per command area, same owners as commands/*.rs
src/lib/theme/  T5   src/lib/shell/  T5   src/lib/connections/  T5   src/lib/navigator/  T5
src/lib/editor/ T6   src/lib/grid/  T6   src/lib/workspace/  T6   src/lib/redis/  T4 (UI for Redis browser)
src/App.svelte             T1 layout: <Shell> with sidebar slot (Navigator) and main slot (Workspace)
dev/docker-compose.yml     T1: mysql:8.4 :13306, mariadb:11 :13307, postgres:17 :15432, redis:7 :16379, openssh bastion :12222 (reaches the others by service name); TLS-enabled postgres :15433 with generated certs in dev/certs
```

## Model (Rust, serde rename_all = "camelCase"; TS mirror identical)

```rust
enum Engine { Mysql, Mariadb, Postgres, Sqlite, Redis }           // "mysql" | "mariadb" | ...
struct ConnectionConfig {
  id: String /* uuid v4 */, name: String, engine: Engine,
  color: Option<String> /* "#rrggbb" */, folder: Option<String>,
  host: String, port: u16, database: Option<String>, username: Option<String>,
  sqlite_path: Option<String>, redis_db: Option<u8>,
  ssh: Option<SshConfig>, tls: TlsConfig, read_only: bool,
  created_at: String, updated_at: String /* RFC3339 */ }
struct SshConfig { host: String, port: u16, username: String, auth: SshAuth }
enum SshAuth { Password, KeyFile { path: String }, Agent }         // serde tag = "kind"
struct TlsConfig { mode: TlsMode, ca_cert_path: Option<String>, client_cert_path: Option<String>, client_key_path: Option<String> }
enum TlsMode { Disable, Prefer, Require, VerifyCa, VerifyFull }
struct SecretsInput { password: Option<String>, ssh_password: Option<String>, ssh_key_passphrase: Option<String> } // write-only; None = keep stored, Some("") = delete
struct SecretsPresence { password: bool, ssh_password: bool, ssh_key_passphrase: bool }
struct SessionInfo { session_id: String, connection_id: String, engine: Engine, server_version: String }
struct Column { name: String, type_name: String }
type Cell = serde_json::Value  // null|bool|number|string; bytes -> "0x..." hex; values > 64 KiB truncated, see Page.truncated
struct Page { rows: Vec<Vec<Cell>>, done: bool, truncated: bool }
enum StatementResult {                                              // serde tag = "kind"
  Rows { query_id: String, sql: String, columns: Vec<Column>, first_page: Page, elapsed_ms: u64 },
  Affected { sql: String, rows_affected: u64, elapsed_ms: u64 },
  Error { sql: String, message: String } }
struct DbObjectRef { database: Option<String>, schema: Option<String>, name: String }
enum ObjectKind { Database, Schema, Table, View, MaterializedView, Function, Procedure, Sequence }
struct DbObject { kind: ObjectKind, name: String, schema: Option<String>, database: Option<String>, comment: Option<String> }
struct ColumnInfo { name: String, type_name: String, nullable: bool, default: Option<String>, primary_key: bool, comment: Option<String> }
struct IndexInfo { name: String, columns: Vec<String>, unique: bool, primary: bool }
struct TableInfo { object: DbObjectRef, columns: Vec<ColumnInfo>, indexes: Vec<IndexInfo>, row_estimate: Option<i64>, ddl: Option<String> }
struct ColumnValue { column: String, value: Cell }
struct RowUpdate { key: Vec<ColumnValue>, set: Vec<ColumnValue> }   // key = every primary key column of the loaded row
struct RowInsert { values: Vec<ColumnValue> }                       // omitted columns take their default
struct RowDelete { key: Vec<ColumnValue> }
struct TableEdits { updates: Vec<RowUpdate>, inserts: Vec<RowInsert>, deletes: Vec<RowDelete> }   // run in that order
struct StatementFailure { index: u32, statement: String, message: String }
struct ApplyResult { ok: bool, statements: u32, rows_affected: u64, failure: Option<StatementFailure> }
struct CompletionSchema { tables: Vec<CompletionTable> }  struct CompletionTable { schema: Option<String>, name: String, columns: Vec<String> }
struct RedisKey { key: String, kind: String, ttl: i64 }
struct RedisScan { cursor: String, keys: Vec<RedisKey> }
enum RedisValue { String{value}, Hash{entries: Vec<(String,String)>}, List{items}, Set{members}, ZSet{members: Vec<(String,f64)>}, Stream{entries: Vec<StreamEntry>}, None }  // tag = "kind"; collections capped at 1000 items with "total"
struct ScriptFile { path: String, name: String, connection_id: Option<String>, database: Option<String> /* omitted when unset */, modified_at: String }
struct WorkspaceState { tabs: Vec<TabState>, active_tab: Option<String>, sidebar_width: u32, theme: String }
struct TabState { id: String, kind: String /* "sql" | "table" | "redis" */, path: Option<String>, connection_id: Option<String>, cursor: Option<u32>, scroll_top: Option<u32>, object: Option<DbObjectRef>, database: Option<String> /* sql tabs: database/schema; omitted when unset, old files load */ }
struct ThemeDef { id: String, name: String, kind: String /* "dark" | "light" */, colors: BTreeMap<String,String> }
struct HistoryEntry { id: String, connection_id: String, sql: String, executed_at: String, elapsed_ms: u64, ok: bool, rows: Option<u64> }
struct AppError { code: String, message: String }   // every command returns Result<T, AppError>
```

## Commands (Tauri, snake_case in Rust; JS calls with camelCase args)

| Area (owner) | Command | Signature |
|---|---|---|
| connections (T2) | list_connections | () -> Vec<ConnectionConfig> |
| | save_connection | (config, secrets: SecretsInput) -> ConnectionConfig (assigns id/timestamps when id empty) |
| | delete_connection | (id) -> () (also deletes its secrets) |
| | secrets_presence | (id) -> SecretsPresence |
| | test_connection | (config, secrets) -> SessionInfo-like TestResult { ok, serverVersion?, message?, elapsedMs } (opens and closes) |
| | connect | (id) -> SessionInfo |
| | disconnect | (session_id) -> () |
| | list_sessions | () -> Vec<SessionInfo> |
| query (T3) | execute | (session_id, sql, page_size: u32, continue_on_error?, database?: String) -> Vec<StatementResult> (splits script into statements; stops at first Error unless continue_on_error; see Script context) |
| | fetch_page | (query_id, page_size) -> Page |
| | close_query | (query_id) -> () |
| | apply_table_edits | (session_id, object: DbObjectRef, edits: TableEdits) -> ApplyResult (S11 inline editing: parameterized UPDATE/INSERT/DELETE in one transaction on the session pool; refuses read-only connections and tables without a primary key with `invalid`; every UPDATE/DELETE must hit exactly one row; the first failing statement rolls everything back and comes back as `ApplyResult { ok: false, failure: { index, statement, message } }`) |
| | preview_table_edits | (session_id, object, edits) -> Vec<String> (the same statements with values rendered inline, for the confirmation dialog; never executed) |
| | cancel | (session_id) -> () (cancels the running statement: KILL QUERY / pg_cancel_backend / sqlite interrupt) |
| meta (T3) | list_objects | (session_id, parent: Option<DbObjectRef>, kind_filter: Option<ObjectKind>) -> Vec<DbObject> (lazy: databases/schemas at root, then tables/views...) |
| | describe_table | (session_id, object: DbObjectRef) -> TableInfo |
| | completion_schema | (session_id, database: Option<String>) -> CompletionSchema (MySQL: that database, or with none given and none configured every non-system database's tables with `schema` set to the database, capped at 50k columns; Postgres: `database` is a schema, included next to `current_schemas(false)`) |
| redis (T4) | redis_scan | (session_id, pattern, cursor, count) -> RedisScan |
| | redis_get | (session_id, key) -> RedisValue |
| | redis_command | (session_id, line) -> serde_json::Value (RESP reply as JSON) |
| files (T6) | list_recent_scripts | (limit) -> Vec<ScriptFile> |
| | new_script | (connection_id: Option<String>, database?: String) -> ScriptFile (scripts_dir/<conn-name>/Script-N.sql, bound to the connection and database) |
| | set_script_context | (path, connection_id: Option<String>, database: Option<String>) -> ScriptFile (stores the binding in the recent list; a plain `write_script` keeps it) |
| | read_script | (path) -> String |
| | write_script | (path, content) -> ScriptFile (atomic write) |
| | rename_script / delete_script | (path, new_name) / (path) |
| | load_workspace / save_workspace | () -> WorkspaceState / (state) -> () |
| themes (T5) | list_user_themes | () -> Vec<ThemeDef> ; themes_dir() -> String |
| history (T8) | history_list / history_add | (connection_id, limit) / (entry) |

Async commands only (`async fn`), no blocking the main thread. Long work runs on tokio.

## UI rules (S7, S12)

- Every color comes from CSS custom properties defined by the active theme (`--bg`, `--bg-elevated`, `--bg-sunken`, `--fg`, `--fg-muted`, `--border`, `--accent`, `--accent-fg`, `--danger`, `--warning`, `--success`, `--selection`, `--grid-stripe`, `--grid-header`, syntax tokens `--syn-keyword`, `--syn-string`, `--syn-number`, `--syn-comment`, `--syn-function`, `--syn-operator`, `--syn-type`). No hard-coded colors in components.
- Fonts bundled locally (no CDN): Inter Variable for UI, JetBrains Mono Variable for editor and grid (OFL, via @fontsource-variable). Base UI size 13px, line-height 1.5, editor 13.5px; contrast of text on background >= 4.5:1 in every built-in theme.
- Modern, calm look: 6-8 px radii, 1px hairline borders, subtle elevation, compact density with generous hit targets, icons from lucide (ISC license, `lucide-svelte` or inline SVG).
- Connection color (S5): 3px left stripe on navigator rows and editor tabs, 2px top border on the editor, colored dot + name in the status bar.


## Auto-update (S14)

- Plugins: `tauri-plugin-updater` (desktop only, registered in `setup`) and `tauri-plugin-process` (relaunch). Capabilities: `updater:default`, `process:allow-restart`.
- `tauri.conf.json`: `bundle.createUpdaterArtifacts = true`; `plugins.updater` holds the minisign **public** key and the endpoint `https://github.com/paulpwo/NatiDB/releases/latest/download/latest.json`. The private key lives outside the repo; CI reads `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` from secrets, and tauri-action uploads `latest.json` with the (draft) release. `latest/download` only resolves once the release is published.
- UI (`src/lib/updater/`): `UpdateService` holds the logic behind a small `UpdaterAdapter` (`adapter.ts` is the only file touching the plugins). `UpdatePrompt` is mounted once in `App.svelte`. Flow: check (auto 10 s after start, or manual) -> prompt -> user clicks "Download and install" -> progress -> "Restart now" (flushes scripts with `workspace.saveNow()`, then `relaunch()`).
- Automatic checks are silent on network errors; manual checks always report up to date / available / error. A manual check ignores the throttle and the skipped version.
- localStorage keys: `natidb.update.auto` ("off" disables, default on), `natidb.update.lastCheck` (epoch ms, 6 h throttle), `natidb.update.skip` (version string).
- Palette actions: "Check for updates…" and "Toggle automatic update checks".

## Contract changes from Judgment Day round 1

| Area | Command | Signature / behavior |
|---|---|---|
| query | table_page | (session_id, request: TablePageRequest {object, filter?, sort: [{column, desc}], offset, limit ≤ 50,000}) -> TablePage {columns, rows, hasMore, truncated, elapsedMs}. Runs on the metadata pool with LIMIT limit+1 OFFSET offset, ordered by the user sort, else the primary key. The table viewer uses it (lazy: one page on open, more on scroll). Filters with `;`, unbalanced parentheses or unterminated strings are rejected (`invalid`). |
| files | pick_external_script | () -> ScriptFile \| null. Native open dialog in Rust; only the picked path is allowlisted. Replaces `open_external_script`. |
| files | export_begin / export_append / export_finish / export_abort | (default_name, format) -> {id, path} \| null; (id, chunk); (id); (id, deletes the partial file). Native save dialog in Rust; exports stream in chunks. Replaces `export_text`. |
| history | history_list | (connection_id, limit, query?) newest first; recorded by the backend on every executed statement, passwords masked. |

- **Read-only** connections: SQL statements pass a lexer guard (`sql/guard.rs`) before anything is sent; Redis commands pass an allowlist. Refusals carry code `read_only`.
- **Postgres transactions**: a cursor set aside inside an explicit transaction is drained, never cancelled; an error inside a transaction says the transaction is aborted.
- **Editor connection** is reopened once after it dies, with a notice that session state was reset (a leading `Error` result with empty `sql`).
- **Inline edits**: Postgres binds cast to the base type (no silent truncation); MyISAM tables get a non-transactional warning in the preview; binary and truncated cells are not editable.
- **Redis**: strings above 1 MiB return the first 1 MiB with `truncated` and `totalLen`; verifying TLS modes through an SSH tunnel are rejected (the certificate cannot match 127.0.0.1).


## Contract changes from Judgment Day round 2

- `SessionInfo.notice?: string`: a warning the UI shows once as a toast (today: Redis TLS `prefer` through an SSH tunnel runs in plaintext).
- `table_page` always uses a total order: user sort columns, then the primary key columns not already used; without a primary key it appends every orderable column position. Rows are streamed and truncated per row.
- A Postgres cursor set aside inside a transaction is drained for at most 10 s; past that it is cancelled and the next `execute` starts with an `Error` result with empty `sql` saying the transaction was aborted and must be rolled back. `COMMIT/ROLLBACK AND CHAIN` keep the transaction open.
- The read-only guard reads quoted identifiers by their unquoted text; `REPLACE(...)`/`TRUNCATE(...)` function calls in `WITH` queries are allowed.
- Binary-like cells (blob/binary/bytea, BIT, spatial types, hex values in untyped SQLite columns) are not editable.


## T11: results toolbar (S13)

Both result views (table viewer, SQL results) share one bottom toolbar (`src/lib/grid/ResultsToolbar.svelte`) with a status line under it.

- `table_count(session_id, object: DbObjectRef, filter: Option<String>) -> u64`: `SELECT COUNT(*)` on the metadata pool, with exactly the filter validation and read-only guard of `table_page` (`invalid` for terminators or unbalanced text, `read_only` for writing filters on read-only connections). It is never called automatically: only when the user presses Last, "calculate total" on the row-count badge, or confirms a fetch-all with an unknown total (fetch-all never counts on its own; the confirmation shows the total only when it is already known).
- `TablePage.unstableOrder?: boolean` (omitted when false): no total order was available. `table_page` orders by the user sort, then the primary key; without a primary key it appends the engine's row identifier: Postgres `ctid` (ordinary tables only), SQLite `rowid` (not WITHOUT ROWID tables or views). MySQL/MariaDB tables and views without a primary key get no extra ORDER BY and report `unstableOrder: true`; the toolbar then shows "No primary key: page order may change between pages". This replaces the previous "order by every column position" tiebreaker, which failed on types without an ordering operator.
- `StatementFailure.applied: number` (always equal to `index`): statements that ran before the failing one, in the order updates, then inserts, then deletes, each in pending order. They stay saved only on a non-transactional engine (the message says so); elsewhere everything was rolled back. The viewer then drops exactly those pending edits, keeps the failed one and every later one pending, reloads, and reports "N changes saved, M still pending".
- Read-only connections refuse any Postgres Unicode-escaped identifier or string (`U&"..."`, `U&'...'`) outside comments with code `read_only`, for statements and for table filters.
- BIT and spatial cells are binary (not editable) on MySQL/MariaDB only; on Postgres (text-rendered) and SQLite they stay editable. Blob, binary and bytea are binary everywhere.

Toolbar behaviour:

- Fetch size: number field, default 500, min 1, max 50,000, kept in localStorage `natidb.fetchSize`; used for `table_page` limits and `execute`/`fetch_page` page sizes.
- Table viewer navigation moves the window: first = offset 0, previous = offset - fetch size, next = after the loaded rows, last = start of the last page (needs the total). Row numbers show absolute positions; scrolling still loads further pages lazily. SQL results: next = `fetch_page`, fetch-all after confirmation, first scrolls to the top, previous and last are disabled (the cursor only moves forward).
- Auto-refresh (Off, 5, 10, 30, 60 s) re-reads the current window in place (table) or re-executes the last script (SQL). It is cleared while the tab is hidden, skipped while edits are pending or a cell is being edited, and for SQL it is only offered when every statement is SELECT-like (SELECT, SHOW, DESCRIBE, EXPLAIN, VALUES, TABLE).
- Status line: "N row(s) fetched - X.XXXs (Y.YYYs fetch), on YYYY-MM-DD at HH:MM:SS" (total = request start until rows are rendered, fetch = backend `elapsedMs`), or "N row(s) affected - X.XXXs".

## Native menu (S16)

The menu is built in Rust (`src-tauri/src/menu.rs`, desktop only) and installed in `setup`. Layout: on macOS an app menu (About, Check for Updates…, Settings…, Services, Hide/Hide Others/Show All, Quit) first, then File, Edit, View, Window, Help. On Windows and Linux Settings… and Exit live in File and Check for Updates… in Help. Edit holds only predefined items (needed for copy/paste in the macOS webview).

Event contract: every custom item emits the Tauri event `menu` with the item id (a string) as payload; predefined items (Quit, Copy, ...) never emit. `src/lib/menu/menuEvents.ts` maps each id to the action the command palette uses (`rootActions()`) or to the same store call the in-app shortcut makes:

| id | accelerator | action |
|---|---|---|
| `settings` | CmdOrCtrl+, | open the settings screen (palette action `settings`) |
| `check-updates` | | palette action `check-updates` |
| `new-connection` | CmdOrCtrl+Shift+N | palette action `new-connection` |
| `new-script` | CmdOrCtrl+T | palette action `new-script` |
| `open-script` | CmdOrCtrl+O | `pick_external_script`, then `workspace.openScript` |
| `save` | CmdOrCtrl+S | `workspace.saveNow(active)` |
| `close-tab` | CmdOrCtrl+W | closes the active tab; nothing without a tab; the window is never closed |
| `command-palette` | CmdOrCtrl+K | toggle the palette |
| `toggle-sidebar` | CmdOrCtrl+B | palette action `toggle-sidebar` |
| `query-history` | CmdOrCtrl+Shift+H | toggle the history panel |
| `run-statement` / `run-script` | CmdOrCtrl+Enter / +Shift+Enter | the active SQL tab's editor, through `editorBridge` |
| `zoom-in` / `zoom-out` / `zoom-reset` | CmdOrCtrl+= / CmdOrCtrl+- / CmdOrCtrl+0 | step the UI, editor and grid font sizes together by 1px within their ranges, or restore the defaults (`src/lib/settings/zoom.ts`); Cmd/Ctrl + `+` (Shift+=) and the numpad keys are handled in-app |
| `help-github` / `help-issue` | | open the repository / new-issue page |

No double handling: in the desktop shell (`window.__TAURI_INTERNALS__` present) the menu accelerator is the only owner of the shared shortcuts. `ownedByMenu(event)` (`src/lib/menu/ownership.ts`) is true for them there, and the in-app handlers (App, Workspace, HistoryPanel and the CodeMirror keymap) ignore or swallow those events. In a plain browser the in-app handlers keep the keys.

External links use `tauri-plugin-opener`. The capability `opener:allow-open-url` is scoped to `https://github.com/paulpwo/NatiDB` and `https://github.com/paulpwo/NatiDB/**`, and `openExternal` also refuses any other URL on the frontend.

Settings wiring: `applySettings()` runs once at startup (before the first paint), the autosave delay is `settings.values.autosaveMs` read when a save is scheduled, and the results toolbar and table viewer read `settings.values.fetchSize` reactively (a change in the settings screen reloads the open table window with the new page size and sets the page size of open SQL results).

## Script context (connection + database per script)

Each script remembers the connection and database (MySQL/MariaDB) or schema (Postgres) it runs against, like DBeaver's "connection | database" toolbar.

- Binding: the recent list record (`recent.json`) and the workspace tab (`TabState.database`) carry an optional `database`; both stay loadable without it. `set_script_context` rewrites the record when the user picks another connection or database; `new_script` accepts it for scripts created from a database, schema or table node. Without a stored value the script uses the connection's configured database (MySQL family), else none.
- `execute(..., database?)`: all scripts of a session share ONE editor connection, so the core compares the script's `database` with the context it last set on that connection (kept in the editor task, reset when the connection is reopened) and, when they differ, issues `USE \`db\`` (MySQL/MariaDB) or `SET search_path TO "schema", public` (Postgres; plain `"public"` for public), quoting the identifier and doubling embedded quote characters, then remembers it so the next run skips it. SQLite never gets one. The switch is internal (not user SQL, so the read-only guard does not see it) and does not commit or cancel an open transaction.
  - Lazy: the switch is sent right before the first statement that needs it, not at the start of the run, so a leading `COMMIT`/`ROLLBACK`/`ABORT` still runs first; it is skipped while an aborted Postgres transaction is open (the statement then fails with its own error).
  - A script bound to no database does not inherit the previous script's context: Postgres runs `SET search_path TO DEFAULT`; MySQL/MariaDB `USE` the connection's configured database. Limitation: a MySQL connection with no configured database cannot unselect a database (the server has no such statement), so such a script keeps the last database in use.
  - The remembered context is dropped after a user statement that may move it (first keyword read with the SQL lexer, so leading comments do not hide it: `USE`, `SET`, `RESET`, `DISCARD`, `set_config`), and for the rest of that run the script keeps its own context. A switch made inside a Postgres transaction is forgotten when the transaction ends (ROLLBACK undoes it) and re-sent before the next statement. A failing switch comes back as a single `Error` result carrying the switch statement.
- Toolbar (`SqlTab.svelte`): a connection picker (color dot, engine icon, name) and, for MySQL/MariaDB/Postgres, a database or schema picker fed by `list_objects` (databases at the root; for Postgres the schemas of the connected database). SQL tab titles show the connection name in its color before the script name.
- Autocomplete is cached per session and database (`src/lib/editor/completion.ts`) and loaded for the script's database.

## AI query assistant (odd/tasks/ai-query-assistant.md)

Reads the schema of the script's bound connection and writes SQL into the script: queries, and data changes when the request asks for them. Nothing it produces is executed.

- Settings (UI store, `natidb.settings`): `aiProvider` (anthropic | openai | xai | compatible), `aiModel` ("" = provider default), `aiBaseUrl` (compatible only), `aiTranscription` (openai | groq | off), `aiSampleConnections` (connection ids allowed to share sample values; empty by default).
- Keys: OS keychain, service "NatiDB", account `ai:<keyName>` (anthropic, openai, xai, compatible, groq). Never in settings, logs, events or errors.
- Model: anthropic defaults to `claude-opus-5-5` when `aiModel` is empty; other providers need a model id (Settings lists them with `ai_list_models`), else `ai_generate` fails with a hint.
- Endpoints: anthropic (https://api.anthropic.com/v1/messages); openai (https://api.openai.com/v1); xai (https://api.x.ai/v1); compatible = `aiBaseUrl`. OpenAI, xAI and compatible share one OpenAI-compatible chat-completions client.
- Agent tools (host side, metadata only): `list_tables`, `find_columns`, `describe_table`, and `sample_values` only when `allowSamples` is true (the app builds `SELECT DISTINCT` on validated identifiers, max 50 values, values truncated). The agent finishes by calling `submit_queries`.
- Gate: every submitted statement goes through the SQL lexer, one statement per query. Queries (SELECT / WITH / SHOW / EXPLAIN / DESCRIBE) must pass the read-only guard. Data changes (INSERT / UPDATE / DELETE / REPLACE, and a WITH holding one) pass with `AiQuery.writes = true`, and their header in `text` carries a warning that NatiDB never runs them and running them is the user's responsibility. Schema and permission changes, multiple statements, EXPLAIN over a data change and MySQL executable comments land in `rejected` and never in `text`.
- `text`: each accepted query under a header comment (request, title, description, tables, assumptions), ready to insert at the cursor as one undoable edit.

| Command | Args | Returns |
|---|---|---|
| `ai_key_presence` | - | `AiKeyPresence` |
| `ai_set_key` | `name: AiKeyName, value: string \| null` (null or "" deletes) | - |
| `ai_list_models` | `config: AiConfig` | `string[]` model ids offered for that key |
| `ai_test` | `config: AiConfig` | `AiTestResult` |
| `ai_generate` | `request: AiGenerateRequest` | `AiResult`; emits `ai-progress` (`AiProgress`) while it works |
| `ai_cancel` | `requestId: string` | - (the pending `ai_generate` rejects with code `cancelled`; an unknown or finished id is a no-op) |
| `ai_transcribe` | `request: AiTranscribeRequest` | transcript `string` |

<p align="center">
  <img src="docs/brand/natidb.svg" alt="NatiDB logo" width="128">
</p>

<h1 align="center">NatiDB</h1>

<p align="center">A fast, low-memory database client for MySQL, MariaDB, PostgreSQL, SQLite and Redis.</p>

A fast, low-memory database client with a native Rust core and a light web UI. Think DBeaver's workflow without the wait: it opens in about 0.4 seconds, idles around 120 MB and ships as a single 11.7 MB binary.

![NatiDB editor with the Graphite code colors and query results](docs/screenshots/editor-results.png)

## Features

- **Engines:** MySQL, MariaDB, PostgreSQL, SQLite and Redis.
- **Many connections at once**, each with its own color, organized in folders you can create (empty ones too), rename, color and delete from the sidebar. A step-by-step dialog (engine cards, connection, security, appearance) creates them, and failed tests show the full error with a hint when a port speaks another protocol.
- **SSH tunnels** with password, key or agent authentication and host-key pinning.
- **TLS modes** for the engines that support them.
- **OS keychain secrets:** passwords and passphrases never touch `connections.json`, logs or the UI.
- **`.sql` scripts that reopen exactly as you left them:** real files, with cursor, scroll position and tabs restored on every launch.
- **Each script remembers its connection and database:** two pickers in the editor toolbar (connection, then database or schema), so a develop script and a production script can sit side by side. Tabs show the connection name in its color.
- **Schema-aware autocomplete**: table names right after FROM/JOIN/UPDATE/INTO, the columns of the tables the statement uses (by name or alias) in SELECT, WHERE, ON and SET, and `table.` / `alias.` / `schema.` paths, also for database-qualified tables. The visible script connects on its own (like DBeaver), so suggestions work before the first run. "Refresh schema" reloads it after DDL.
- **Code colors**: tables, columns, aliases and schemas get their own colors, not just keywords. Pick "Graphite" (dark gray, classic SQL IDE look) or "Paper" in Settings > Editor > Code colors, or let the code follow the app theme.
- **Lazy table paging and a virtualized grid:** opening a table loads the first page only and fetches more as you scroll, so a 150k-row result keeps the DOM at a few dozen rows.
- **Inline edits with a reviewed SQL preview:** double-click a cell, change it, and confirm the generated statement before anything is saved.
- **Keyboard navigation:** arrow keys move the selected cell like a spreadsheet (Shift+arrow extends the selection); in the record (form) view, left/right go to the previous/next record. A grid that cannot be edited says why in a highlighted read-only badge.
- **Read-only connections, enforced** by the engine layer rather than by the UI.
- **Query history** per connection.
- **7 built-in themes**, including the modern "Nebula" (night blue with the logo's lavender accent), plus your own JSON themes.
- **Settings screen**: font sizes and families, grid density, editor behavior (tab size, wrap, line numbers, autosave delay), results (fetch size, NULL text, date format) and updates, applied live and searchable.
- **Ask AI** (Cmd/Ctrl+I): describe the query you need and the assistant writes SQL into the script for the connection and database the script is bound to. It only writes text and never runs anything. Every statement must be one query (SELECT, WITH, SHOW, EXPLAIN or DESCRIBE) or, when you ask to change data, one INSERT, UPDATE or DELETE, which arrives with a preview query and a warning that running it is your responsibility; schema and permission changes are refused. Providers: Anthropic, OpenAI, xAI and any OpenAI-compatible endpoint such as Ollama (no key needed). API keys are kept in the OS keychain, never in settings. **Sample values** are off by default and enabled per connection in Settings > AI; when on, the assistant can ask for up to 50 distinct values of a column, and those values are sent to the third-party provider. **Voice notes** record from the microphone and are transcribed through OpenAI or Groq (using that service's key) into the prompt for you to review before sending.
- **Native menu** (NatiDB, File, Edit, View, Window, Help): Settings… (Cmd/Ctrl+,), Check for Updates…, New Connection…, Open Script…, the editor actions and Zoom In / Zoom Out / Actual Size (Cmd/Ctrl + plus, minus, 0: scales the UI, editor and grid text together), each with its shortcut. On Windows and Linux Settings… is under File.
- **Command palette** (Cmd/Ctrl+K) for connections, scripts, themes and actions.

| Autocomplete | New connection |
|---|---|
| ![Column suggestions for an alias of a database-qualified table](docs/screenshots/autocomplete.png) | ![Step-by-step connection dialog with engine cards](docs/screenshots/connection-stepper.png) |
| **Table viewer** | **Editor and results** |
| ![Table viewer with lazy paging and the results toolbar](docs/screenshots/table-viewer.png) | ![Script bound to a connection and database, Graphite code colors](docs/screenshots/editor-results.png) |

All screenshots use fake demo data.

## Why Tauri

NatiDB keeps all database, tunnel and file work in Rust and uses the operating system's webview only to draw the UI. Measured on the same Mac (M2 Pro), release build, memory as Activity Monitor reports it (physical footprint):

| | NatiDB | DBeaver 26.2.2 |
|---|---|---|
| Idle memory | ~119 MB (Rust 33 + WebKit 86) | 414 MB |
| On disk | 11.7 MB binary | 200 MB app |
| Time to main window | ~0.4 s | 2.2-2.6 s cold |

Query speed on the dev databases:

| Scenario | Result |
|---|---|
| First page of a 150k-row JOIN | 143 ms |
| First page of a table | 3 ms |
| Paging memory in the core | flat, ~10 MB |

Honest notes: the system webview is the main fixed cost (the 86 MB WebKit share above), and it is not free of surprises. On Windows, WebView2 uses more memory than WebKit does on macOS. The Rust process stays small because the worker pool is capped and results are streamed in pages instead of loaded whole. Details and how to reproduce the numbers are in [docs/PERFORMANCE.md](docs/PERFORMANCE.md).

## Install

Pre-built installers are attached to each draft release on GitHub (macOS, Windows, Linux). They are unsigned, so your OS may ask for confirmation the first time you open them. Unsigned development builds may also show macOS keychain prompts for items they did not create.

To build from source you need Rust (stable), Node 22+, pnpm and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your OS.

```sh
pnpm install
pnpm tauri dev      # run the app with hot reload
pnpm tauri build    # produce installers in src-tauri/target/release/bundle
```

## Menu and shortcuts

Open the settings from the menu: NatiDB > Settings… on macOS, File > Settings… on Windows and Linux, or press Cmd/Ctrl+,.

| Action | Shortcut |
|---|---|
| Settings… | Cmd/Ctrl+, |
| New Connection… | Cmd/Ctrl+Shift+N |
| New Script | Cmd/Ctrl+T |
| Open Script… | Cmd/Ctrl+O |
| Save | Cmd/Ctrl+S |
| Close Tab (the active tab, never the window) | Cmd/Ctrl+W |
| Command Palette | Cmd/Ctrl+K |
| Toggle Sidebar | Cmd/Ctrl+B |
| Query History | Cmd/Ctrl+Shift+H |
| Run Statement | Cmd/Ctrl+Enter |
| Run Script | Cmd/Ctrl+Shift+Enter |

Help > NatiDB on GitHub and Report an Issue open the project pages in your default browser.

## Updates

NatiDB checks GitHub Releases for a newer version about 10 seconds after launch, at most once every 6 hours. Turn that off with "Toggle automatic update checks" in the command palette, or check on demand with "Check for updates…".

When a newer version exists you get a small prompt with the release notes. Nothing downloads until you choose "Download and install"; "Later" closes it and "Skip this version" silences that version. Updates are downloaded from the GitHub release and verified against the minisign public key embedded in the app before they are installed, then you pick when to restart (unsaved scripts are written first).

The first install comes from a GitHub download of an unsigned macOS app, so right-click the app and choose Open, or run `xattr -dr com.apple.quarantine /Applications/NatiDB.app`. Later updates arrive through the updater and do not repeat that step.

## Development

```
crates/natidb-core   engines, tunnels, store, secrets and file logic (no Tauri dependency)
src-tauri            thin Tauri command layer
src                  Svelte 5 + TypeScript UI
dev                  docker-compose test databases
```

```sh
pnpm check && pnpm test    # UI checks
cargo test --workspace     # Rust unit tests
```

Integration tests run against throwaway databases and an SSH bastion and are skipped unless `NATIDB_IT=1` is set. Start the services with `docker compose -f dev/docker-compose.yml up -d`; see [dev/README.md](dev/README.md) for ports, credentials and TLS fixtures. The shared model and every command are documented in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Status

Alpha. It is usable day to day, but expect rough edges and breaking changes to stored files.

## License

[MIT](LICENSE)

---

Developed by **Paul Osinga** ([@paulpwo](https://github.com/paulpwo)).

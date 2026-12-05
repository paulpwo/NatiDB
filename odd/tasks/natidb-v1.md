# NatiDB v1 — feature document

Objective: a DBeaver-style database client with very low RAM and high speed. Tauri 2 (Rust core) + Svelte 5 UI. Branch: `main` for the scaffold, then `feat/v1`.
Delivery strategy: ask-on-risk. Test runners: `cargo test --workspace` (Rust, integration tests against `dev/docker-compose.yml`), `pnpm check` + `pnpm test` (Vitest) for the UI.

## Specs

- **S1 Multiple connections.** "que puede tener multiples conexiones": save many connections (name, engine, host, port, user, database, folder, color) and keep several open at the same time, each with its own navigator tree and editor tabs.
- **S2 SQL file memory.** "memoria de archivo de consultas .sql que al abrir siempre cargue los ultimos editados": every editor tab is a real `.sql` file on disk (autosaved); on launch the app reopens the files that were open/last edited, in the same order, each bound to its connection, with the active tab and cursor restored. A recent-files list lists the last edited scripts.
- **S3 Engines.** "multi bds" — user decision 2026-12-04: "MySQL / MariaDB, PostgreSQL, SQLite,  Reids" (Redis). SQL engines: run statements and scripts, results grid, schema navigator, autocomplete from schema. Redis: key browser (SCAN with pattern, type, TTL), value viewer per type (string, hash, list, set, zset, stream), command console.
- **S4 Tunnel and SSL.** "conexion por tunel o certificado SSL": SSH tunnel (host, port, user; password, private key file with optional passphrase, or ssh-agent) and TLS (modes disable/prefer/require/verify-ca/verify-full; CA certificate, client certificate and key) for MySQL, PostgreSQL and Redis. Secrets (passwords, passphrases) live in the OS keychain, never in the plain config file.
- **S5 Connection colors.** "colores en las conexiones": each connection has a color shown in the navigator, on its editor tabs, the editor border and the status bar (e.g. red for production).
- **S6 Performance.** "altisimo performance y bajisimo consumo de ram", "altisima velocidad": results stream from Rust in pages (first page fast, more on scroll; never load an unbounded result into memory), a virtualized results grid that stays smooth at 100k+ rows, query cancel, lazy navigator loading. Assumption (targets to measure, not user-stated numbers): cold start under 1 s to first window, idle memory of all app processes well under DBeaver's; the README reports measured numbers.
- **S7 Themes.** "quiero soporte de themes tambien": built-in light and dark themes plus several more, switchable live; the editor, grid and chrome all follow the theme; user themes loaded from JSON files in the app's themes folder.
- **S8 Stack.** "interfaz web y codigo nativo debajo tipo Tauri" — user decision 2026-12-04: "Tauri 2 + Svelte 5 (Recomendado)". All database, tunnel and file I/O happens in Rust; the webview only renders. Editor: CodeMirror 6.
- **S9 Repository.** "crea un repo en mi cuenta publico licencia opensource" — user decisions 2026-12-04: name "NatiDB", license "MIT". Public repo `paulpwo/NatiDB`.
- **S10 Process.** "orquestas tu, programa sonet pasas jueces": the orchestrator plans and integrates, Sonnet workers write the code, Judgment Day (two blind judges) reviews before delivery.
- **S13 Results toolbar.** "esto seria intersante para tenerlo" (DBeaver results bottom bar): refresh with optional auto-refresh, save/cancel pending edits, row actions (add, duplicate, delete), page navigation (first, previous, next, last; fetch all with confirmation), export, editable fetch size, row count with "+" while more remain, and a status line "N row(s) fetched - <total>s (<fetch>s fetch), on <date> at <time>".
- **S14 Auto-update.** User goal (2026-12-05, verbatim): "luego de publicado, haz que detecte nuevas releases, y que te pida bajar opcionalmente y descargue la ultima release para instlara desde github". The app checks GitHub Releases for a newer version, asks the user (optional download), and downloads and installs the latest release from GitHub; updates are signature-verified (Tauri updater, minisign key kept outside the repo in ~/.tauri/natidb.key, CI secrets TAURI_SIGNING_PRIVATE_KEY[_PASSWORD]).
- **S15 Settings screen.** User request (2026-12-05, verbatim): "agrega una panmtalla de settings para configurar cosas como el tamano de fuentes por ejemplo". A settings screen to configure appearance and behavior, starting with font sizes.
- **S16 Native menu.** User (2026-12-05, verbatim, with a screenshot of the default NatiDB app menu): "como se abre desde el menu" → Settings must open from the app menu (Settings… ⌘,) like a native Mac app; also Check for Updates… there.
- **S12 Look.** "interfaz linda y moderna, con buena legibilidad": modern, polished UI with high readability (clear type scale, adequate contrast in every theme, comfortable spacing).
- **S11 Core client workflows (assumption from "toda su funcionabilidad").** Navigator (databases/schemas → tables, views, columns, indexes), table data viewer with sort/filter/paging, inline cell edit with explicit commit for tables with a primary key, export results to CSV/JSON, query history per connection, execute current statement or whole script.

## Architecture (contract for every worker)

Full contract with types, commands and UI rules: `docs/ARCHITECTURE.md`. Summary:

- Repo root is a Cargo workspace: `crates/natidb-core` (no Tauri dependency, fully unit/integration tested) and `src-tauri` (thin Tauri command layer). Frontend in `src/` (Svelte 5 + TypeScript + Vite), package manager pnpm.
- Core modules: `model` (shared types, serde, mirrored in `src/lib/api/types.ts`), `store` (connections JSON in the app config dir, no secrets), `secrets` (keyring crate), `tunnel` (russh local port forward on 127.0.0.1:0), `tls`, `sql` (sqlx MySQL/Postgres/SQLite: execute, paged cursor, cancel, metadata), `redis`, `files` (scripts dir, session state, recent files), `history`.
- Results travel as pages: `{columns: [{name, type}], rows: [[cell...]], done: bool}` with cells as JSON scalars (null, bool, number, string; binary as hex string, large values truncated with a flag).
- Tauri commands live in `src-tauri/src/commands/<area>.rs`, one file per area, each owned by one unit. The UI calls only typed wrappers in `src/lib/api/`.

## Tasks

| ID | Specs | Route | Status | Evidence |
|---|---|---|---|---|
| T1 | S8 S9 | delegated (sequential base: everything depends on it) | done | fmt/clippy/14 tests/svelte-check/vitest/build green; docker stack + ssh -L verified; commit on main |
| T2 | S1 S4 | delegated (parallel batch A) — core store, secrets, SSH tunnel, TLS | done (branch feat/t2-connections) | clippy clean; unit + NATIDB_IT integration green (tunnel pwd/key/passphrase/agent, TOFU, TLS) |
| T3 | S3 S6 S11 | delegated (parallel batch A) — SQL engines, paging, cancel, metadata | done (branch feat/t3-sql) | 41 unit + 20 IT tests, cancel < 2 s, 1M rows paged with < 60 MiB RSS growth |
| T4 | S3 S4 | delegated (parallel batch A) — Redis | done (branch feat/t4-redis) | clippy clean; 22 Rust tests incl. NATIDB_IT + TLS redis; 26 vitest; svelte-check clean |
| T5 | S1 S5 S7 S12 | delegated (parallel batch A) — UI shell, themes, connection manager, navigator | done (branch feat/t5-ui-shell) | svelte-check clean, 99 vitest incl. WCAG contrast, build ok, themes.rs tests + clippy |
| T6 | S2 S6 S11 S12 | delegated (parallel batch A) — editor tabs, .sql file memory, results grid, export | done (branch feat/t6-editor) | svelte-check clean, 56 vitest, build ok, 24 Rust tests, clippy clean (own target) |
| T7 | S1-S6 | delegated (seam check) — e2e Core tests, mysql-rsa | done | 149 Rust tests green on feat/v1 incl. IT; 171 vitest; live app run (release) |
| T8 | S6 S11 S12 | delegated (two parallel units: g grid perf + inline edit, h history + F5) | done | 232 vitest, 172 Rust tests green after merge; DOM bounded to 37 rows at 150k; lazy paging proven; core paging RSS flat ~10 MB |
| T9 | S10 | Judgment Day + 2 bounded fix rounds | done — APPROVED (86557dc52ebd) | 3 confirmed CRITICAL fixed; 212 Rust + 286 vitest green; warnings → T11 F-1..F-4 |
| T11 | S13 | delegated — results bottom toolbar + review follow-ups F-1..F-4 | done | 357 vitest, 221 Rust green on feat/v1 |
| T12 | S14 | delegated — updater; v0.1.0 and v0.1.1 published | done | verified in the installed app 0.1.0 → 0.1.1 (L17) |
| T13 | S15 | delegated — settings screen | done (merged) | 394 vitest |
| T14 | S15 S16 | delegated — native menu + settings wiring | done (merged) | 439 vitest, 225 Rust |
| T10 | S6 S9 S12 | delegated — optimizations, README, release workflow | done | initial JS 641→194 kB, latin fonts, 2-worker tokio, opt-level 3 + fat LTO by data, README + PERFORMANCE.md + release.yml |

Route evidence: the user asked explicitly for Sonnet writers ("programa sonet"); batch A units have disjoint edit surfaces and each is several hundred lines.

## Judgment Day ledger (round 1, target 215d180d40d3cfd98cf076f279f219e913d5c359)

Confirmed by both judges (severe): 
- JD-C1 Redis read-only flag not enforced (crates/natidb-core/src/redis.rs:504-525) — both CRITICAL.
- JD-C2 Postgres inline edit CAST($n AS varchar(n)) silently truncates (crates/natidb-core/src/sql/edit.rs:130) — both CRITICAL.
- JD-C3 Postgres abandon() pg_cancel_backend aborts an open transaction; later COMMIT silently rolls back (crates/natidb-core/src/sql/driver.rs:237-249) — B CRITICAL, A WARNING.
Confirmed by both (warning): JD-W1 read-only overridable by SET on MySQL/Postgres; JD-W2 Redis TLS through tunnel verifies 127.0.0.1 / prefer falls back to plaintext; JD-W3 files.rs allowlist + export_text accept any path from the webview; JD-W4 blocking keychain/file I/O on tokio workers.
Suspect (one judge; parent asks writers to prove with RED before fixing): JD-S1 truncated-cell edit guard uses UTF-16 length (A, CRITICAL); JD-S2 frontend splitter lacks DELIMITER/block bodies/E'' (A, CRITICAL); JD-S3 shared session: cancel in one tab kills another, other tab's execute breaks paging (A); JD-S4 SQLite edit "database is locked" with parked cursor (A); JD-S5 MyISAM partial save reported as nothing saved (A); JD-S6 export loads everything (A); JD-S7 binary cells editable and corrupted (A); JD-S8 editor connection never reconnects (B); JD-S9 open cursor holds table locks (B); JD-S10 Redis string GET unbounded (B); JD-S11 SQLite invalid UTF-8 fails whole result (B); JD-S12 Postgres DateStyle differences between editor and pool connections can target the wrong row (B).
Parent decision: the user asked for the judge loop ("orquestas tu, programa sonet pasas jueces"), taken as authorization for round-one correction. Table viewer moves to LIMIT/OFFSET pages on the metadata pool (DBeaver-like, still lazy per L9), which removes the root of S3 (table viewer part), S4, S9 and S12.

### Round 1 re-judgment (target 621eb8b54944): no CRITICAL left. JD-C1, JD-C2 fixed (both); JD-C3 fixed for BEGIN/START (both). Residuals → round 2:
- R2-1 (both) guard.rs: quoted identifiers bypass the read-only SET/set_config check; (A) WITH ... REPLACE()/TRUNCATE() function names falsely refused.
- R2-2 (both) tx_effect: COMMIT/ROLLBACK AND CHAIN keep a transaction open.
- R2-3 (B, fix-caused) Postgres drain inside a transaction is unbounded.
- R2-4 (both) edit.rs prepare_edits sync store.get; (A) Redis PEM reads and SSH key decrypt inline.
- R2-5 (both) MySQL BIT/GEOMETRY (and SQLite BLOB values in untyped columns) editable as hex text.
- R2-6 (both, fix-caused) table_page has no unique tiebreaker (user sort without PK, no-PK tables without ORDER BY).
- R2-7 (A, fix-caused) table_page fetch_all holds full raw values of a page before the 64 KiB cut.
- R2-8 (A) Redis prefer-through-tunnel plaintext warning never reaches the UI.
- R2-9 (A) MyISAM partial save: UI still says "nothing was saved" and keeps pending edits without reload.
- Known limitation, not fixed: SQL tabs of one connection share one editor connection, so a statement in tab B retires tab A's open cursor (shown as "Result closed by another query"); a separate connection per editor is a later option.

### Final verdict (round 2 re-judgment, target 86557dc52ebd): JUDGMENT: APPROVED — no CRITICAL remains; JD-C1/C2/C3 fixed per both judges.
Info (WARNING/SUGGESTION, both judges unless noted), handled as ordinary follow-up in T11 (F-1..F-4): U&"..." identifiers bypass the read-only guard; no-PK ORDER BY all columns fails on json[]/domains/xid and forces full sorts; Postgres BIT/POINT/POLYGON wrongly blocked from editing; MyISAM partial save clears edits that were never sent. (B only, suggestion) SQLite BLOB in text-typed columns remains editable as hex.

## Log

- L1 (2026-12-04, user request verbatim):

```
becesito replicar una app tipo dbeaver, no hay equivalentes con toda su funcionabilidad pero de caracter 100% nativo y de altisimo performance y bajisimo consumo de ram, esa app
  es tremendamente buena pero en un monilito de recursos, come demaciado. no se si es esta https://github.com/dbeaver/dbeaver quizas programarla en rust seria genia. que puede
  tener multiples conexiones, memoria de archivo de consultas .sql que al abrir siempre cargue los ultimos editados, multi bds conexion por tunel o certificado SSL, colores en las
  conexiones, altisima velocidad. usa de nombre algo como NatiBD que creo que no existe nada similar. orquestas tu, programa sonet pasas jueces, crea un repo en mi cuenta publico licencia opensource imagino glp segun los p[aquetes de 3ros que eligas, no se si es mejora interfaz web y codigo nativo debajo tipo Tauri en lugar de hacer una interfaz nativa nativa, ojo es una idea que sea Tauri, para que sea construccion rapida https://v2.tauri.app/es/start/ ya que front nativo consume mas tiempo de desarrollo y es menos flexible para themes, quiero soporte de themes tambien. Pregunta lo que no sepas o tengas dudas
```

- L2 (2026-12-04) User answers: stack "Tauri 2 + Svelte 5 (Recomendado)"; engines "MySQL / MariaDB, PostgreSQL, SQLite,  Reids"; license "MIT"; name "NatiDB".
- L3 (2026-12-04) Environment: Rust 1.99.1, Node 26, pnpm 12, Xcode, OrbStack docker 29.8. RDD global off (no native review); Judgment Day covers review per S10.
- L4 (2026-12-04, user, verbatim): "interfaz linda y moderna, con buena legibilidad" → added S12.
- L6 T1 done. Contract notes accepted: TlsMode wire names camelCase (verifyCa/verifyFull), ZSet tag "zset", execute(continueOnError?), keyring@3, TypeScript 6 pinned. Parent added frontend seams: src/lib/state/sessions.svelte.ts (T5), src/lib/state/workspace.svelte.ts (T6), src/lib/redis/RedisView.svelte (T4). Batch A runs in isolated worktrees under /Users/developer/Documents/NatiDB-worktrees/ (one crate shared by T2-T4 would break each other's builds mid-edit).
- L7 Shared CARGO_TARGET_DIR across worktrees links the wrong natidb-core rlib (metadata hash ignores the path); running writers told to use .target-<wt>. Every unit's cargo checks are re-run after merge in T7.
- L8 (2026-12-05) Seam fix: server_version is sync on both engine clients. sqlx mysql-rsa enabled (RED/GREEN by T7). Live release run: startup ~133 MB total (Rust 48 + WebKit 85); JOIN on 150k rows 143 ms; table first page 3 ms. Findings: F1 grid header text truncated (auto width ignores header), F2 datetimes shown with ISO "T", F3 row counter stuck at "500+", F4 WebContent grows ~24 KB/row while scrolling (234 MB at 7.5k rows) — violates S6, F5 Rust RSS 103 MB with two sessions (check), F6 unsigned builds trigger keychain prompts for items the app did not create (document), F7 first click on an inactive window is swallowed (acceptFirstMouse).
- L9 (2026-12-05, user, verbatim): "pilas dbeaver abre las tablas con paginacion lazy" / "nop carga todo d1, al hacer scroll va cargando mas" → S6/S11: first page on open, more only on scroll, never eager full load; passed to T8G. Batch B launched in worktrees g (T8G grid perf F1-F4 F7 + inline edit) and h (T8H history + F5).
- L10 (2026-12-05, user, verbatim): "tambien al hacer doble click en un campo deja editar el valor y luego pide confirmar para guardar, con unas acciones que aparecen abajo" → S11 inline edit: double-click edits, bottom action bar while changes are pending, Save confirms with a statement preview; passed to T8G.
- L11 (2026-12-05, user, verbatim): "revisas recursos que consume y si fue buena idea hacerlo asi con tauri y si aguanta optimizaciones para que pese lo menos posible y sea lo mas optimo posible" and "salvando distancias por que DBeaver es relento no solo por consumo si no por ser lento como tal". Measured on this Mac (release build, footprint metric): NatiDB idle ~119 MB (Rust 33 + WebKit 86) vs DBeaver 26.2.2 idle 414 MB; disk 11.7 MB binary vs 200 MB app; time to main window ~0.4 s vs 2.2-2.6 s cold. Pending optimizations (T10): JS code splitting (601 KB single chunk), unmount heavy state of hidden tabs, fewer tokio workers, latin-only font subsets, opt-level 3 vs s. F4 live re-measure pending (screen locked during the run).
- L12 (2026-12-05, user, verbatim): "esto seria intersante para tenerlo" with a screenshot of DBeaver's results bottom toolbar: Refresh (dropdown), Save, Cancel, row edit actions (edit, add, duplicate, delete), page navigation first/previous/next/last, Export data, settings, fetch size field "200", row count "200+", and the status line "200 row(s) fetched - 0.498s (0.028s fetch), on 2026-12-04 at 20:32:16". → new S13 / T11, scheduled after T10 and review round 2 (same grid files).
- L13 (2026-12-05) Judgment Day APPROVED after 2 rounds; T10 and T11 merged. feat/v1: 221 Rust + 357 vitest green, initial JS chunk 216 kB. Pending: live GUI re-check of F4 scroll memory and the new toolbar (screen was locked), and the user's decision on merging feat/v1 into main / opening a PR / tagging a release.
- L14 (2026-12-05, user): "manda a main" → main fast-forwarded to feat/v1 (efb8ea9) and pushed. "me lo instalas para verificarlo" → NatiDB.app 0.1.0 (ad-hoc signed, 12 MB) installed in /Applications. New goal S14 (auto-update). Signing keypair generated at ~/.tauri/natidb.key (+ .password, 0600), secrets set in the repo.
- L15 (2026-12-05) v0.1.0 published (all platforms, signed latest.json, /releases/latest resolves); official v0.1.0 DMG installed in /Applications. Removed duplicate NatiDB.app from the build folder (Spotlight indexed it). v0.1.1 = settings screen + native menu, tagged to test the update end to end.
- L16 (2026-12-05) v0.1.1 published (settings + native menu); releases/latest/download/latest.json returns 0.1.1; the aarch64 update package verifies against the pubkey embedded in the installed 0.1.0 (minisign-verify 0.3.0) and a one-byte tamper is rejected. Pending: user clicks through the in-app update (screen locked for the agent): ⌘K → "Check for updates…" in 0.1.0 (auto-check throttled 6 h after the first launch).
- L17 (2026-12-05 04:18) S14 verified end to end in the installed app: 0.1.0 → palette "Check for updates…" → prompt "NatiDB 0.1.1 is available / You have 0.1.0" with Download and install / Later / Skip this version → download + signature check + install ("The update is installed. Restart to start using it.") → Restart now → new process, Info.plist 0.1.1, native menu (Check for Updates…, Settings…) present, Settings opens from the menu, File → Close Tab closes the tab, not the window. Note: the prompt shows the release body captured at build time (latest.json notes), so write the release notes before tagging or set releaseBody in the workflow.
- L5 Engram MCP session is bound to project "documents"; mirror written with the `engram save --project natidb` CLI instead.

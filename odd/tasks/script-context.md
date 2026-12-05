# Script context: each script remembers its connection and database
Branch: feat/ux-round. Delivery: ask-on-risk. Runners: pnpm test, pnpm check, cargo test --workspace, NATIDB_IT=1 cargo test --workspace (dev docker up).

## Specs

- **S1** Each script opens with the connection and database it was last run against, so a develop script and a production script can be open side by side. User (verbatim): "Y Diviver tiene un modo, que no sé cómo lo hacen, pero el script que yo abro preselecciona la base de datos donde se estaba ejecutando. Entonces puedo tener un script abierto para develop y otro script abierto para producción. por defecto él lo detecta. Entonces necesitamos que esa barrita arriba como que predetecte eso."
  - The binding (connectionId + database/schema) is persisted per script file and restored on relaunch and when the script is reopened from the recent list.
  - Running a statement uses the script's database (MySQL/MariaDB: that database is the current one; PostgreSQL: that schema is first in search_path), even when another script on the same connection uses a different database.
  - Autocomplete loads the tables of the script's database.
- **S2** The editor toolbar shows the context like DBeaver's "talethpitch-prod | interacpedia" instead of the single dropdown. User (verbatim): "en lugar el desplegable ahí, ¿sí me entiendes?" (screenshot: NatiDB toolbar with one select "interacpedia"; DBeaver toolbar with a connection picker "talethpitch-prod" and a database picker "interacpedia").
  - Two pickers: connection (color dot + engine icon + name) and database/schema (lists the server's databases or schemas, current one checked). SQLite and connections without databases show only the connection.
  - The SQL tab title shows the connection name in its color before the script name (DBeaver shows "<talethpitch-prod> Script").
  - Assumption: a new script opened from a database or table in the sidebar starts bound to that connection and database.

## Tasks

| ID | Specs | Route | Status | Commit |
|---|---|---|---|---|
| T1 | S1, S2 | delegated (writer: parallel with brand/screenshot work) | done | feat(workspace) commit on feat/ux-round |

## Log

- L1 2026-12-05 user: "Y Diviver tiene un modo, que no sé cómo lo hacen, pero el script que yo abro preselecciona la base de datos donde se estaba ejecutando. Entonces puedo tener un script abierto para develop y otro script abierto para producción. por defecto él lo detecta. Entonces necesitamos que esa barrita arriba como que predetecte eso." + "en lugar el desplegable ahí, ¿sí me entiendes?"
- L2 Existing state: scripts already persist connectionId (files.rs recent list, workspace.setConnection); no per-script database; one editor connection per session, shared by every script of that connection.
- L3 Independent verifier (2026-12-05): S1 PARTIAL, S2 PASS; blockers B1 (comment before USE hid the context change), B2 (unbound script inherited context), B3 (switch blocked ROLLBACK in an aborted Postgres tx). One correction batch fixed all three with probes; 15 script_context integration tests pass.
- L4 Parent changes: Postgres switch keeps public ("schema", public); visible script auto-connects (autocomplete before first run); Script-N numbering unique across connection folders.
- L5 GUI QA on a separate "NatiDB QA" instance (own data dir, demo connections only): two scripts on Local MySQL bound to natidb and natidb_staging each ran against their own database, autocomplete followed the database, bindings and code colors survived a relaunch.

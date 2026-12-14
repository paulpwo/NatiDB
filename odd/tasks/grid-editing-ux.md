# Grid editing UX — feature document

Objective: editable SELECT results, instant save confirmation, record (form) view, connection/database label on table tabs, visible Save button, highlighted DDL; publish a GitHub release.
Branch: `feat/grid-editing-ux`. Delivery strategy: ask-on-risk (user asked to publish: merge to main, tag, release). Test runner: `pnpm test` (vitest), `cargo test --workspace`.

## Specs

- S1 Editable script results. "cuando yo estoy en un script y hago un select, por ejemplo, y hago doble clic en una celda para editarla, no se deja editar. Pero cuando la listo desde la sidebar y le doy doble clic a la tabla, ahí sí se deja editar. Debería poderla editar cuando estoy en un select." Scope: a single-table SELECT whose result includes the table's full primary key becomes editable like a table tab; joins, subqueries, aliases/expressions and unknown shapes stay read-only with a reason (assumption).
- S2 Fast save. "cuando estoy en la tabla y edito una celda, tarda muchísimo en abrir el modal para guardar. En DBeaver no pasa eso, Es más, debí haber guardado una vez sin mostrar nada. Si quieres mostrar algo que sea simplemente una confirmación de que si estoy seguro y bla bla bla. O si me vas a mostrar el modal que no me molesta igual, pero que se muestre rápido. No entiendo por qué tarda tanto si estoy usando un lenguaje de alto performance." Scope: the save dialog opens immediately; preview and apply stop re-describing the table on every save (cached table info).
- S3 Record view. "También debería tener una opción para editar tipo formulario, como lo tiene Dbeaver, que es como no la vista de tabla, sino que si lo quiero editar como una especie de formulario, que me dé esa opción también."
- S4 Tab origin. "cuando yo abro una tabla, no dice desde qué tabla, desde qué base de datos la estoy abriendo. No tengo manera de saberlo, solo dice el título." "No hay un subname que indique que estoy abriendo de tal base de datos, un indicativo o algo." Scope: table tabs show the connection name (connection color) and database, like script tabs.
- S5 Save button. "el botón de guardar casi no se ve en ninguna plantilla. Debería de tener un indicativo de un colorcito un poquito más visual." Scope: with pending changes the Save button uses the theme accent in every theme.
- S6 DDL highlighting. "ahí en DDL debería de tener los colorcitos de sintaxis, no todo en blanco, porque Dbeaver lo hace con colorcitos de sintaxis."
- S8 Sidebar folders. "en la sidebar debería tener una opción para crear carpetas y cambiarles el color de las carpetas y cambiarles el nombre."
- S9 Zoom. "normalmente en las aplicaciones cuando uno presiona Command y el símbolo más aumenta la fuente y comando y el símbolo menos disminuye la fuente. Obviamente si es Windows es control o si es Linux es control más, así sucesivamente. Eso también debería funcionar."
- S7 Release. "Debe publicarlo en GitHub con su release. para yo poder desde el front hacer check update." Plus Rust cleanup: "que no me quede un montón de basura en mi computador porque tengo muy poco espacio" (cargo clean at the end).

## Tasks

- T1 S1 editable SELECT results — route: delegated (writer reason: parallel units) — done (8d95f0c, fix in latest fix commit)
- T2 S2 instant save dialog + cached table info — route: delegated (parallel units) — done (f4ed892, fix commit)
- T3 S3+S5 record view and accent Save button — route: delegated (parallel units) — done (8d95f0c)
- T4 S4+S6 tab origin label and DDL highlighting — route: inline — done (92a593f)
- T6 S8 sidebar folders: create, rename, color — route: delegated (parallel units) — done (463548c)
- T7 S9 Cmd/Ctrl +/- font zoom — route: inline — done (92a593f)
- T5 S7 version bump, merge, tag, release, cargo clean — route: inline — done (5a84d8f, v0.3.0 published)

## Log

- L1 (2026-12-14) User request verbatim: "Necesito hacer de este software. Por ejemplo, cuando yo estoy en un script y hago un select, por ejemplo, y hago doble clic en una celda para editarla, no se deja editar. Pero cuando la listo desde la sidebar y le doy doble clic a la tabla, ahí sí se deja editar. Debería poderla editar cuando estoy en un select. También me noto que cuando estoy en la tabla y edito una celda, tarda muchísimo en abrir el modal para guardar. En DBeaver no pasa eso, Es más, debí haber guardado una vez sin mostrar nada. Si quieres mostrar algo que sea simplemente una confirmación de que si estoy seguro y bla bla bla. O si me vas a mostrar el modal que no me molesta igual, pero que se muestre rápido. No entiendo por qué tarda tanto si estoy usando un lenguaje de alto performance. También debería tener una opción para editar tipo formulario, como lo tiene Dbeaver, que es como no la vista de tabla, sino que si lo quiero editar como una especie de formulario, que me dé esa opción también. Y por último, cuando yo abro una tabla, no dice desde qué tabla, desde qué base de datos la estoy abriendo. No tengo manera de saberlo, solo dice el título. En esta imagen se puede notar que tengo abiertas 2 veces una tabla, pero que en realidad la primera fue en la base de datos de desarrollo y la segunda es en la base de datos de producción, pero no tengo manera de saberlo. No hay un subname que indique que estoy abriendo de tal base de datos, un indicativo o algo. ¿Sí me hago entender? Además de eso, el botón de guardar casi no se ve en ninguna plantilla. Debería de tener un indicativo de un colorcito un poquito más visual."
- L2 (2026-12-14) "Recuerda que sigo reglas de limpieza de rush, que no me quede un montón de basura en mi computador porque tengo muy poco espacio. Debe publicarlo en GitHub con su release. para yo poder desde el front hacer check update."
- L3 (2026-12-14) "Había olvidado decirte que ahí en DDL debería de tener los colorcitos de sintaxis, no todo en blanco, porque Dbeaver lo hace con colorcitos de sintaxis."
- L5 (2026-12-14) "También había olvidado decirte que en la sidebar debería tener una opción para crear carpetas y cambiarles el color de las carpetas y cambiarles el nombre."
- L6 (2026-12-14) "Y también olvidé decirte que normalmente en las aplicaciones cuando uno presiona Command y el símbolo más aumenta la fuente y comando y el símbolo menos disminuye la fuente. Obviamente si es Windows es control o si es Linux es control más, así sucesivamente. Eso también debería funcionar."
- L4 Explorer findings: script ResultsPane never passes `editing` to ResultGrid and Column carries no origin table; save latency comes from preview_table_edits re-running describe_table (4 serial queries on MySQL) + table_engine before the dialog opens (EditBar.save awaits loadPreview); TabStrip shows the connection only for kind "sql"; IconButton has no accent state.
- L7 Verification: pnpm check 0 errors; vitest 796 passed; cargo fmt/clippy -D warnings/test --workspace green. Independent verifier (items 1 data writes, 4 cache concurrency) found B1 unmapped columns writable via record view/set-NULL, B2 stale cache after DDL + load/invalidate race, B3 USE/SET earlier in the script, A1 MySQL "x" strings, A2 /*! */ comments; one correction batch fixed all with regression tests; recheck green. RDD off (global), no native review.
- L8 Commits:
  - 497628e fix(ui,core): never write unmapped columns and drop stale table info
  - 92a593f feat(ui): table tab origin, highlighted DDL and Cmd/Ctrl +/- zoom
  - 463548c feat(ui): create, rename, color and delete sidebar folders
  - 8d95f0c feat(ui): edit single-table SELECT results, record view and accent Save
  - f4ed892 feat(core): open the save dialog at once and cache table info for edits
- L9 (2026-12-14) v0.3.0 tagged and published as latest; latest.json serves 0.3.0. CI macOS job was cancelled because no hosted runner was acquired (infra), rerun requested; ubuntu CI and all release builds passed. cargo clean freed 13.5 GiB.

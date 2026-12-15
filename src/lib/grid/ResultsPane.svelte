<script lang="ts">
  /* Result tabs (Rows / Affected / Error), the grid and the results toolbar with its status line. */
  import { onDestroy, tick, untrack } from "svelte";
  import { toAppError } from "../api/invoke";
  import { describeTable } from "../api/meta";
  import { applyTableEdits, previewTableEdits } from "../api/query";
  import type { DbObjectRef, Engine } from "../api/types";
  import { sessions } from "../state/sessions.svelte";
  import EditBar from "../workspace/EditBar.svelte";
  import { editability, PendingEdits } from "../workspace/edits";
  import type { QueryRunner, ResultView } from "../workspace/runner.svelte";
  import { contextMovedBefore, mapResultColumns, objectRefFor, parseSelectTarget } from "../workspace/selectTarget";
  import { confirmAsk } from "../ui/confirm.svelte";
  import { AutoRefresh } from "./autoRefresh";
  import ResultGrid from "./ResultGrid.svelte";
  import ResultsToolbar, { type StatusNote } from "./ResultsToolbar.svelte";
  import {
    duplicateValues,
    formatStatusLine,
    isReadQuery,
    navState,
    rowActionStates,
    rowCountBadge,
    type NavKind,
  } from "./toolbarLogic";
  import { settings } from "../settings/settings.svelte";

  interface Props {
    runner: QueryRunner;
    /** Shown when nothing ran yet. */
    placeholder?: string;
    /** False while the tab is hidden: auto-refresh stops until it is shown again. */
    visible?: boolean;
  }
  let { runner, placeholder = "Run a statement to see results (Cmd/Ctrl+Enter).", visible = true }: Props = $props();

  const active = $derived(runner.results[Math.min(runner.activeIndex, runner.results.length - 1)]);
  const source = $derived(active?.kind === "rows" ? active.source : null);

  let grid = $state<ResultGrid>();
  /* Record (form) view toggle, shared by the toolbar button and the grid. */
  let recordMode = $state(false);
  let selectedCount = $state(0);
  // The toolbar field and the settings screen share one value (the toolbar's own storage key is synced first).
  settings.syncExternal();
  const fetchSize = $derived(settings.values.fetchSize);
  // A change from the settings screen reaches the open results too: their next page uses the new size.
  $effect(() => {
    const size = fetchSize;
    for (const r of runner.results) if (r.kind === "rows") r.source.pageSize = size;
  });
  let autoSeconds = $state(0);
  let fetchingAll = $state(false);
  let docVisible = $state(typeof document === "undefined" || document.visibilityState !== "hidden");

  // Inline editing of a single-table SELECT: the statement text names the table, its description
  // says whether the rows can be told apart, and the saved edits go through the table commands.
  let pending = $state.raw<PendingEdits | null>(null);
  let pendingCount = $state(0);
  let editHint = $state<string | null>(null);
  let blockedHint = $state<string | null>(null);
  let bar = $state<EditBar>();
  let saving = $state(false);
  let saveError = $state<string | null>(null);
  let editTarget: { object: DbObjectRef; connectionId: string; database?: string; sql: string } | null = null;
  let prepSeq = 0;
  const editing = $derived(pending ? { pending, onSave: () => void bar?.save() } : null);
  const engine = $derived.by(() => {
    try {
      return sessions.connectionById?.(runner.lastRun?.connectionId)?.engine;
    } catch {
      return undefined;
    }
  });

  /** Works out whether the result `a` can be edited; sets `pending` or the reason it cannot. */
  async function prepareEditing(a: ResultView | undefined, run: typeof runner.lastRun) {
    const mine = ++prepSeq;
    pending = null;
    pendingCount = 0;
    editHint = null;
    blockedHint = null;
    saveError = null;
    editTarget = null;
    if (a?.kind !== "rows" || !run?.connectionId) return;
    const columns = a.source.columns;
    let known: { engine: Engine } | undefined;
    try {
      known = sessions.connectionById(run.connectionId);
    } catch {
      known = undefined;
    }
    const parsed = parseSelectTarget(a.sql, known?.engine);
    if (!parsed.ok) {
      editHint = parsed.reason;
      return;
    }
    const mapping = mapResultColumns(parsed.target, columns);
    if (!mapping.ok) {
      editHint = mapping.reason;
      return;
    }
    // An earlier USE / SET in the same run may have moved the context the SELECT resolved its
    // unqualified table in, while the edit would target the script's database: not provable.
    if (!parsed.target.qualifier && contextMovedBefore(run.sql, a.sql, known?.engine)) {
      editHint =
        "Read-only: an earlier statement in this run (USE, SET, ...) may have changed the current database or schema, so the table cannot be identified.";
      return;
    }
    try {
      const conn = sessions.connectionById(run.connectionId);
      if (!conn) throw new Error("unknown connection");
      if (conn.readOnly) {
        editHint = editability(null, columns, true).reason;
        return;
      }
      const object = objectRefFor(conn.engine, parsed.target, run.database);
      const session = await sessions.ensureSession(run.connectionId);
      const info = await describeTable(session.sessionId, object);
      if (mine !== prepSeq) return;
      const e = editability(info, columns, false, mapping.names);
      editHint = e.reason;
      if (!e.editable) return;
      const named = columns.map((c, i) => ({ ...c, name: e.columnNames?.[i] ?? c.name }));
      const next = new PendingEdits(named, e.pkIndexes, e.editableColumns ?? null);
      next.subscribe(() => (pendingCount = next.count));
      editTarget = { object, connectionId: run.connectionId, database: run.database, sql: a.sql };
      pending = next;
    } catch {
      if (mine === prepSeq) editHint = "Read-only: table details are not available.";
    }
  }
  $effect(() => {
    const a = active;
    const run = runner.lastRun;
    untrack(() => void prepareEditing(a, run));
  });

  async function previewEdits(): Promise<string[]> {
    if (!pending || !editTarget) return [];
    const session = await sessions.ensureSession(editTarget.connectionId);
    return previewTableEdits(session.sessionId, editTarget.object, pending.build());
  }

  /** Applies the confirmed changes; resolves to an error message, or null when saved. */
  async function applyEdits(): Promise<string | null> {
    const p = pending;
    const t = editTarget;
    if (!p || !t) return null;
    saving = true;
    try {
      const session = await sessions.ensureSession(t.connectionId);
      const result = await applyTableEdits(session.sessionId, t.object, p.build());
      if (!result.ok && result.failure) {
        const f = result.failure;
        // Non-transactional engine: the first `applied` statements stay saved; keep the rest pending.
        if (/statements before (?:this one|it) stay saved/i.test(f.message)) {
          const saved = p.dropApplied(f.applied);
          return (
            `Statement ${f.index + 1} failed: ${f.message}\n${f.statement}\n` +
            `${saved} change${saved === 1 ? "" : "s"} saved, ${p.count} still pending. Run the statement again to see the saved values.`
          );
        }
        return `Statement ${f.index + 1} failed and nothing was saved: ${f.message}\n${f.statement}`;
      }
    } catch (e) {
      return e instanceof Error ? e.message : toAppError(e).message;
    } finally {
      saving = false;
    }
    p.clear();
    // Read the statement again so the grid shows what the server stored.
    await runner.run(t.connectionId, t.sql, t.database);
    return null;
  }

  function duplicateRow() {
    const r = grid?.selectedRows()[0];
    const row = r === undefined ? undefined : source?.rows[r];
    if (!pending || r === undefined || !row || !source) return;
    const current = row.map((v, c) => pending!.valueAt(r, c, v));
    pending.addRowWith(duplicateValues(current, source.columns, pending.pkIndexes, engine));
  }

  const needPending = "Save or discard the pending changes first.";
  function selectResult(i: number) {
    if (pendingCount > 0 && i !== runner.activeIndex) {
      saveError = needPending;
      return;
    }
    runner.activeIndex = i;
  }
  function refresh() {
    if (pendingCount > 0) {
      saveError = needPending;
      return;
    }
    void runner.rerun();
  }

  function label(kind: string, i: number): string {
    return `${i + 1} ${kind === "rows" ? "Rows" : kind === "affected" ? "Affected" : "Error"}`;
  }

  function snippet(sql: string): string {
    const one = sql.replace(/\s+/g, " ").trim();
    return one.length > 60 ? one.slice(0, 57) + "…" : one;
  }

  const lastSql = $derived(runner.lastRun?.sql ?? "");
  const autoBlocked = $derived(
    !runner.lastRun
      ? "Run a statement first."
      : !isReadQuery(lastSql)
        ? "Auto-refresh only re-runs SELECT-like statements."
        : null,
  );

  /*
   * A result the user ran takes the keyboard (arrows move through the rows without a click). An
   * auto-refresh only gives it back to a grid that had it: it never pulls focus from the editor.
   */
  let quietRun = false;
  function takesFocus(): boolean {
    if (!visible) return false;
    const at = document.activeElement;
    return !quietRun || !at || at === document.body;
  }

  // Auto-refresh re-runs the last script; it waits while a run is in flight and while the tab is hidden.
  const auto = new AutoRefresh({
    run: async () => {
      quietRun = true;
      try {
        await runner.rerun();
        await tick();
      } finally {
        quietRun = false;
      }
    },
    canRun: () =>
      !runner.running && !saving && pendingCount === 0 && !grid?.isEditing() && !!runner.lastRun && isReadQuery(runner.lastRun.sql),
  });
  $effect(() => auto.setActive(visible && docVisible));
  const onVisibility = () => (docVisible = document.visibilityState !== "hidden");
  $effect(() => {
    document.addEventListener("visibilitychange", onVisibility);
    return () => document.removeEventListener("visibilitychange", onVisibility);
  });
  onDestroy(() => auto.dispose());
  function setAuto(s: number) {
    autoSeconds = s;
    auto.setInterval(s);
  }

  async function navigate(action: NavKind | "fetchAll") {
    if (action === "first") return grid?.scrollToTop();
    if (!source || runner.running) return;
    if (action === "next") return source.loadMore();
    if (action === "fetchAll") {
      const ok = await confirmAsk({
        title: "Fetch all rows",
        message: "This loads every remaining row of the result into memory; the total is not known. Continue?",
        confirmLabel: "Fetch all",
      });
      if (!ok) return;
      fetchingAll = true;
      try {
        await source.loadAll();
      } finally {
        fetchingAll = false;
      }
    }
  }

  function changeFetchSize(n: number) {
    // The next page of every open result (see the effect above), and the next run, use the new size.
    settings.set("fetchSize", n);
  }

  const rowActions = $derived.by(() => {
    if (!pending) return rowActionStates({ kind: "sql", editable: false, reason: null, selectedRows: selectedCount, busy: false });
    const states = rowActionStates({ kind: "table", editable: true, reason: null, selectedRows: selectedCount, busy: runner.running || saving });
    // A new row writes table columns by name: it needs every result column to be one.
    if (pending.editable?.every(Boolean) ?? true) return states;
    const off = { disabled: true, reason: "Adding rows needs every result column to be a plain table column." };
    return { ...states, add: off, duplicate: off };
  });
  const nav = $derived(
    navState({
      kind: "sql",
      offset: 0,
      loaded: source?.count ?? 0,
      pageSize: source?.pageSize ?? fetchSize,
      total: null,
      done: source ? source.done : true,
      loading: !!source?.loading || fetchingAll,
      busy: !source || runner.running,
    }),
  );
  const badge = $derived({
    ...rowCountBadge({ count: source?.count ?? 0, offset: 0, done: source?.done ?? true, total: null }),
    // A cursor cannot be counted without reading it all: no "calculate total" for query results.
    canCalculate: false,
  });
  const statusLine = $derived.by(() => {
    if (runner.queued) return "Waiting for another query on this connection…";
    if (runner.running) return "Running…";
    const at = runner.finishedAt ?? new Date();
    if (active?.kind === "rows") {
      return formatStatusLine({ kind: "fetched", rows: active.source.count, totalMs: runner.wallMs ?? active.elapsedMs, fetchMs: active.elapsedMs, at });
    }
    if (active?.kind === "affected") {
      return formatStatusLine({ kind: "affected", rows: active.rowsAffected, totalMs: runner.wallMs ?? active.elapsedMs });
    }
    return active?.kind === "error" ? "Statement failed" : "";
  });
  const notes = $derived.by((): StatusNote[] => {
    const out: StatusNote[] = [];
    if (source?.truncated) out.push({ text: "truncated values", title: "Values over 64 KiB are cut", warn: true });
    if (source?.error) out.push({ text: source.error, warn: true });
    if (editHint) out.push({ text: editHint, title: "Why this result cannot be edited", warn: true });
    if (blockedHint) out.push({ text: blockedHint });
    return out;
  });
</script>

<section class="pane" aria-label="Results">
  {#if runner.results.length > 1}
    <div class="tabs" role="tablist">
      {#each runner.results as r, i (r.id)}
        <button
          class="tab"
          class:on={i === runner.activeIndex}
          class:err={r.kind === "error"}
          role="tab"
          aria-selected={i === runner.activeIndex}
          title={r.sql}
          onclick={() => selectResult(i)}
        >
          {label(r.kind, i)}
          <span class="sql">{snippet(r.sql)}</span>
        </button>
      {/each}
    </div>
  {/if}

  <div class="content">
    {#if runner.running && !active}
      <p class="note">{runner.queued ? "Waiting for another query on this connection…" : "Running…"}</p>
    {:else if !active}
      <p class="note">{placeholder}</p>
    {:else if active.kind === "rows"}
      {#key active.id}
        <ResultGrid
                bind:recordMode
          bind:this={grid}
          source={active.source}
          autofocus={takesFocus()}
          {editing}
          {engine}
          onBlocked={(r) => (blockedHint = r)}
          onSelection={(n) => (selectedCount = n)}
        />
      {/key}
    {:else if active.kind === "affected"}
      <p class="note ok"><strong>{active.rowsAffected.toLocaleString()}</strong> row{active.rowsAffected === 1 ? "" : "s"} affected</p>
    {:else}
      <pre class="error" role="alert">{active.message}</pre>
    {/if}
  </div>

  <ResultsToolbar
    bind:recordMode
    kind={pending ? "table" : "sql"}
    {source}
    refreshing={runner.running}
    onRefresh={refresh}
    {pendingCount}
    {saving}
    {saveError}
    onSave={() => void bar?.save()}
    onCancelChanges={() => pending?.clear()}
    autoRefresh={autoSeconds}
    autoRefreshBlocked={autoBlocked}
    onAutoRefresh={setAuto}
    {rowActions}
    onEdit={() => grid?.editSelected()}
    onAdd={() => pending?.addRow()}
    onDuplicate={duplicateRow}
    onDelete={() => grid?.deleteSelected()}
    {nav}
    onNav={(a) => void navigate(a)}
    {fetchSize}
    onFetchSize={changeFetchSize}
    {badge}
    onCalculate={() => {}}
    {statusLine}
    {notes}
  />

  <EditBar bind:this={bar} count={pendingCount} loadPreview={previewEdits} onConfirm={applyEdits} bind:error={saveError} />
</section>

<style>
  .pane {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    background: var(--bg);
  }
  .tabs {
    display: flex;
    gap: 2px;
    padding: 4px 8px 0;
    overflow-x: auto;
    background: var(--bg-elevated);
    border-bottom: 1px solid var(--border);
  }
  .tab {
    flex: none;
    max-width: 280px;
    padding: 4px 10px;
    border-radius: var(--radius) var(--radius) 0 0;
    color: var(--fg-muted);
    white-space: nowrap;
    display: flex;
    gap: 8px;
    align-items: baseline;
  }
  .tab:hover {
    color: var(--fg);
  }
  .tab.on {
    background: var(--bg);
    color: var(--fg);
    box-shadow: inset 0 2px 0 var(--accent);
  }
  .tab.err {
    color: var(--danger);
  }
  .tab .sql {
    overflow: hidden;
    text-overflow: ellipsis;
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--fg-muted);
  }
  .content {
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }
  .note {
    margin: 0;
    padding: 20px 16px;
    color: var(--fg-muted);
  }
  .note.ok {
    color: var(--fg);
  }
  .error {
    margin: 0;
    padding: 14px 16px;
    height: 100%;
    overflow: auto;
    color: var(--danger);
    font-family: var(--font-mono);
    font-size: 12.5px;
    white-space: pre-wrap;
    user-select: text;
  }
</style>

<script lang="ts">
  /* Result tabs (Rows / Affected / Error), the grid and the results toolbar with its status line. */
  import { onDestroy } from "svelte";
  import type { QueryRunner } from "../workspace/runner.svelte";
  import { confirmAsk } from "../ui/confirm.svelte";
  import { AutoRefresh } from "./autoRefresh";
  import ResultGrid from "./ResultGrid.svelte";
  import ResultsToolbar, { type StatusNote } from "./ResultsToolbar.svelte";
  import {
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

  // Auto-refresh re-runs the last script; it waits while a run is in flight and while the tab is hidden.
  const auto = new AutoRefresh({
    run: () => runner.rerun(),
    canRun: () => !runner.running && !!runner.lastRun && isReadQuery(runner.lastRun.sql),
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

  const rowActions = $derived(rowActionStates({ kind: "sql", editable: false, reason: null, selectedRows: selectedCount, busy: false }));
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
          onclick={() => (runner.activeIndex = i)}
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
        <ResultGrid bind:this={grid} source={active.source} onSelection={(n) => (selectedCount = n)} />
      {/key}
    {:else if active.kind === "affected"}
      <p class="note ok"><strong>{active.rowsAffected.toLocaleString()}</strong> row{active.rowsAffected === 1 ? "" : "s"} affected</p>
    {:else}
      <pre class="error" role="alert">{active.message}</pre>
    {/if}
  </div>

  <ResultsToolbar
    kind="sql"
    {source}
    refreshing={runner.running}
    onRefresh={() => void runner.rerun()}
    autoRefresh={autoSeconds}
    autoRefreshBlocked={autoBlocked}
    onAutoRefresh={setAuto}
    {rowActions}
    onEdit={() => {}}
    onAdd={() => {}}
    onDuplicate={() => {}}
    onDelete={() => {}}
    {nav}
    onNav={(a) => void navigate(a)}
    {fetchSize}
    onFetchSize={changeFetchSize}
    {badge}
    onCalculate={() => {}}
    {statusLine}
    {notes}
  />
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

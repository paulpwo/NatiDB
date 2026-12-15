<script lang="ts">
  /*
   * Table data viewer (S11/S13): paged SELECT (first page on open, more pages only as the user
   * scrolls), sort by header click, WHERE filter, Structure sub-tab, inline editing for tables
   * with a primary key on read-write connections, and the results toolbar: refresh and
   * auto-refresh, save/cancel, row actions, first/previous/next/last page, fetch all, fetch size,
   * row count and the status line.
   */
  import { Lock } from "lucide-svelte";
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { toAppError } from "../api/invoke";
  import { describeTable } from "../api/meta";
  import { applyTableEdits, previewTableEdits, tableCount } from "../api/query";
  import type { TableInfo } from "../api/types";
  import { AutoRefresh } from "../grid/autoRefresh";
  import ResultGrid from "../grid/ResultGrid.svelte";
  import ResultsToolbar, { type StatusNote } from "../grid/ResultsToolbar.svelte";
  import { TablePageSource } from "../grid/tableSource.svelte";
  import {
    duplicateValues,
    formatStatusLine,
    navState,
    navTarget,
    rowActionStates,
    rowCountBadge,
    type NavKind,
  } from "../grid/toolbarLogic";
  import { settings } from "../settings/settings.svelte";
  import { sessions } from "../state/sessions.svelte";
  import { workspace, type WorkspaceTab } from "../state/workspace.svelte";
  import { confirmAsk } from "../ui/confirm.svelte";
  import EditBar from "./EditBar.svelte";
  import { editability, PendingEdits } from "./edits";
  import StructureView from "./StructureView.svelte";
  import { nextSort, validateFilter } from "./tableQuery";

  let { tab }: { tab: WorkspaceTab } = $props();

  /** Rows of the open page window; replaced on sort, filter and navigation, reloaded in place on refresh. */
  let source = $state.raw<TablePageSource | null>(null);
  let loading = $state(false);
  let refreshing = $state(false);
  let fetchingAll = $state(false);
  let loadError = $state<string | null>(null);
  let blockedHint = $state<string | null>(null);
  let loadSeq = 0;
  let view = $state<"data" | "structure">("data");
  let filter = $state("");
  /** The filter the open window was read with (the input may have been edited since). */
  let appliedFilter: string | null = null;
  let sort = $state<{ column: string; dir: "asc" | "desc" } | null>(null);
  let filterError = $state<string | null>(null);

  const engine = $derived(sessions.connectionById(tab.connectionId)?.engine ?? "postgres");

  // Toolbar state: fetch size, counted total, timings of the last request, selection, auto-refresh.
  // The toolbar field and the settings screen share one value (the toolbar's own storage key is synced first).
  settings.syncExternal();
  const fetchSize = $derived(settings.values.fetchSize);
  let appliedFetchSize = settings.values.fetchSize;
  // A change made in the settings screen reloads the window with the new page size.
  $effect(() => {
    const size = fetchSize;
    if (size === appliedFetchSize) return;
    appliedFetchSize = size;
    untrack(() => {
      if (source) void reload(source.offset, true);
    });
  });
  let total = $state<number | null>(null);
  let counting = $state(false);
  let statusInfo = $state<{ totalMs: number; fetchMs: number; at: Date } | null>(null);
  let selectedCount = $state(0);
  let autoSeconds = $state(0);
  let grid = $state<ResultGrid>();
  /* Record (form) view toggle, shared by the toolbar button and the grid. */
  let recordMode = $state(false);
  let docVisible = $state(typeof document === "undefined" || document.visibilityState !== "hidden");

  // Inline editing: table details decide whether the rows can be told apart.
  let info = $state.raw<TableInfo | null>(null);
  let infoLoaded = $state(false);
  /** Why reading the table details failed (they are retried; until then the grid is read-only). */
  let infoError = $state<string | null>(null);
  let infoRetry: ReturnType<typeof setTimeout> | undefined;
  let destroyed = false;
  let pending = $state.raw<PendingEdits | null>(null);
  let pendingCount = $state(0);
  let editHint = $state<string | null>(null);
  let bar = $state<EditBar>();
  let saving = $state(false);
  let saveError = $state<string | null>(null);
  const editing = $derived(pending ? { pending, onSave: () => void bar?.save() } : null);

  /** Builds the pending-edit set for the current result, or explains why the grid is read-only. */
  function refreshEditing() {
    if (!infoLoaded || !source) return;
    const readOnly = sessions.connectionById(tab.connectionId)?.readOnly ?? false;
    const e = editability(info, source.columns, readOnly);
    editHint = e.reason;
    if (!e.editable) {
      pending = null;
      pendingCount = 0;
      return;
    }
    const next = new PendingEdits(source.columns, e.pkIndexes);
    next.subscribe(() => (pendingCount = next.count));
    pending = next;
    pendingCount = 0;
  }

  /*
   * Reads the table details that decide whether rows can be edited. On a restored tab this runs
   * while every other restored tab is connecting too, and a failure there used to leave the tab
   * read-only until it was reopened: now it retries on its own (twice), on every reload, and from
   * the Retry button next to the read-only badge.
   */
  async function loadInfo(attempt = 0) {
    clearTimeout(infoRetry);
    try {
      if (tab.object && tab.connectionId) {
        const session = await sessions.ensureSession(tab.connectionId);
        info = await describeTable(session.sessionId, tab.object);
      }
      infoError = null;
    } catch (e) {
      info = null;
      infoError = toAppError(e).message;
      if (attempt < 2 && !destroyed) infoRetry = setTimeout(() => void loadInfo(attempt + 1), 1500 * (attempt + 1));
    }
    infoLoaded = true;
    refreshEditing();
  }

  /** A reload proves the session works: retry table details that failed earlier. */
  async function retryInfoIfFailed() {
    if (infoError !== null) await loadInfo();
  }

  /** Records how long a request took, from its start to the rows being on screen. */
  async function stamp(started: number, fetchMs: number) {
    await tick();
    statusInfo = { totalMs: performance.now() - started, fetchMs, at: new Date() };
  }

  /** Opens a fresh window at `offset`; the total is forgotten unless this is page navigation. */
  async function reload(offset = 0, keepTotal = false) {
    if (!tab.object || !tab.connectionId) return;
    if (pendingCount > 0) {
      filterError = "Save or discard the pending changes first.";
      return;
    }
    filterError = validateFilter(engine, filter);
    if (filterError) return;
    const mine = ++loadSeq;
    const started = performance.now();
    loading = true;
    loadError = null;
    blockedHint = null;
    try {
      const session = await sessions.ensureSession(tab.connectionId);
      const nextFilter = filter.trim() || null;
      const next = await TablePageSource.open(
        {
          sessionId: session.sessionId,
          object: tab.object,
          filter: nextFilter,
          sort: sort ? [{ column: sort.column, desc: sort.dir === "desc" }] : [],
          offset,
        },
        fetchSize,
      );
      if (mine !== loadSeq) return;
      if (!keepTotal) total = null;
      appliedFilter = nextFilter;
      source = next;
      selectedCount = 0;
      refreshEditing();
      void retryInfoIfFailed();
      await stamp(started, next.elapsedMs);
    } catch (e) {
      if (mine === loadSeq) loadError = toAppError(e).message;
    } finally {
      if (mine === loadSeq) loading = false;
    }
  }

  /** Refresh: re-reads the current window in place, so the grid keeps its scroll position. */
  async function refresh() {
    if (!source) return void reload();
    if (loading || refreshing) return;
    if (pendingCount > 0) {
      filterError = "Save or discard the pending changes first.";
      return;
    }
    const started = performance.now();
    refreshing = true;
    try {
      await source.reload(source.count);
      total = null;
      refreshEditing();
      void retryInfoIfFailed();
      await stamp(started, source.elapsedMs);
    } catch (e) {
      loadError = toAppError(e).message;
    } finally {
      refreshing = false;
    }
  }

  /** After a save: re-read in place; pending edits that survived a partial save are re-pointed at the new rows. */
  async function reloadAfterSave(keepPending = false) {
    try {
      await source?.reload(source.count);
      total = null;
      if (keepPending && pending && source) pending.rebase(source.rows);
      else refreshEditing();
    } catch (e) {
      loadError = toAppError(e).message;
    }
  }

  async function previewEdits(): Promise<string[]> {
    if (!pending || !tab.object || !tab.connectionId) return [];
    const session = await sessions.ensureSession(tab.connectionId);
    return previewTableEdits(session.sessionId, tab.object, pending.build());
  }

  /** Applies the confirmed changes; resolves to an error message, or null when saved. */
  async function applyEdits(): Promise<string | null> {
    if (!pending || !tab.object || !tab.connectionId) return null;
    saving = true;
    try {
      const session = await sessions.ensureSession(tab.connectionId);
      const result = await applyTableEdits(session.sessionId, tab.object, pending.build());
      if (!result.ok && result.failure) {
        const f = result.failure;
        // Non-transactional engine: the first `applied` statements stay saved. Forget exactly those
        // edits, keep the failed one and every later one pending, and re-read the table.
        if (/statements before (?:this one|it) stay saved/i.test(f.message)) {
          const saved = pending.dropApplied(f.applied);
          await reloadAfterSave(true);
          const left = pending?.count ?? 0;
          return (
            `Statement ${f.index + 1} failed: ${f.message}\n${f.statement}\n` +
            `${saved} change${saved === 1 ? "" : "s"} saved, ${left} still pending.`
          );
        }
        return `Statement ${f.index + 1} failed and nothing was saved: ${f.message}\n${f.statement}`;
      }
    } catch (e) {
      return e instanceof Error ? e.message : toAppError(e).message;
    } finally {
      saving = false;
    }
    pending.clear();
    await reloadAfterSave();
    return null;
  }

  function onSort(column: string) {
    sort = nextSort(sort, column);
    void reload();
  }

  // ---- toolbar actions ----

  /** Counts the rows of the table (with the applied filter); only on an explicit user action. */
  async function ensureTotal(): Promise<void> {
    if (total !== null || counting || !tab.object || !tab.connectionId) return;
    counting = true;
    try {
      const session = await sessions.ensureSession(tab.connectionId);
      total = await tableCount(session.sessionId, tab.object, appliedFilter);
    } catch (e) {
      loadError = toAppError(e).message;
    } finally {
      counting = false;
    }
  }

  async function fetchAll() {
    if (!source || source.done) return;
    const known = total !== null ? `This loads all ${total.toLocaleString("en-US")} rows into memory.` : "This loads every remaining row into memory; the total is not known yet.";
    const ok = await confirmAsk({ title: "Fetch all rows", message: `${known} Continue?`, confirmLabel: "Fetch all" });
    if (!ok || !source) return;
    fetchingAll = true;
    try {
      await source.loadAll();
    } finally {
      fetchingAll = false;
    }
  }

  async function navigate(action: NavKind | "fetchAll") {
    if (!source || loading || refreshing || fetchingAll) return;
    if (pendingCount > 0) {
      filterError = "Save or discard the pending changes first.";
      return;
    }
    if (action === "fetchAll") return fetchAll();
    if (action === "first" && source.offset === 0) return grid?.scrollToTop();
    if (action === "last") await ensureTotal();
    const target = navTarget(action, {
      offset: source.offset,
      loaded: source.count,
      pageSize: source.pageSize,
      total,
      done: source.done,
    });
    if (target !== null) await reload(target, true);
  }

  async function changeFetchSize(n: number) {
    appliedFetchSize = settings.set("fetchSize", n);
    await reload(source?.offset ?? 0, true);
  }

  function duplicateRow() {
    const r = grid?.selectedRows()[0];
    const row = r === undefined ? undefined : source?.rows[r];
    if (!pending || r === undefined || !row) return;
    const current = row.map((v, c) => pending!.valueAt(r, c, v));
    pending.addRowWith(duplicateValues(current, source!.columns, pending.pkIndexes, engine));
  }

  const rowActions = $derived(
    rowActionStates({
      kind: "table",
      editable: !!pending,
      reason: infoLoaded ? editHint : "Loading table details…",
      selectedRows: selectedCount,
      busy: loading || refreshing || fetchingAll,
    }),
  );
  const nav = $derived(
    navState({
      kind: "table",
      offset: source?.offset ?? 0,
      loaded: source?.count ?? 0,
      pageSize: source?.pageSize ?? fetchSize,
      total,
      done: source ? source.done : true,
      loading: !!source?.loading || fetchingAll,
      busy: !source || loading || refreshing,
    }),
  );
  const badge = $derived(
    rowCountBadge({ count: source?.count ?? 0, offset: source?.offset ?? 0, done: source?.done ?? true, total }),
  );
  const statusLine = $derived.by(() => {
    if (loading) return "Loading…";
    if (!source) return "";
    return formatStatusLine({
      kind: "fetched",
      rows: source.count,
      totalMs: statusInfo?.totalMs ?? 0,
      fetchMs: statusInfo?.fetchMs ?? source.elapsedMs,
      at: statusInfo?.at ?? new Date(),
    });
  });
  const notes = $derived.by((): StatusNote[] => {
    const out: StatusNote[] = [];
    if (source?.truncated) out.push({ text: "truncated values", title: "Values over 64 KiB are cut", warn: true });
    if (source?.unstableOrder) {
      out.push({ text: "No primary key: page order may change between pages", title: "Without a primary key or row identifier the server cannot keep pages in a fixed order." });
    }
    if (source?.error) out.push({ text: source.error, warn: true });
    return out;
  });

  // Auto-refresh: runs only while this tab is the visible one, and never over pending or open edits.
  const auto = new AutoRefresh({
    run: refresh,
    canRun: () => !!source && !loading && !refreshing && !fetchingAll && !saving && pendingCount === 0 && !grid?.isEditing(),
  });
  const visible = $derived(workspace.activeId === tab.id && docVisible);
  $effect(() => auto.setActive(visible));
  // Showing the tab again hands the keyboard back to its grid (arrows work without a click).
  $effect(() => {
    if (visible) untrack(() => grid?.focus());
  });
  const setAuto = (s: number) => {
    autoSeconds = s;
    auto.setInterval(s);
  };

  function onVisibility() {
    docVisible = document.visibilityState !== "hidden";
  }

  onMount(() => {
    document.addEventListener("visibilitychange", onVisibility);
    void loadInfo();
    void reload();
  });
  onDestroy(() => {
    destroyed = true;
    clearTimeout(infoRetry);
    auto.dispose();
    if (typeof document !== "undefined") document.removeEventListener("visibilitychange", onVisibility);
  });
</script>

<div class="viewer">
  <header class="bar">
    <div class="seg" role="tablist" aria-label="Table views">
      <button role="tab" aria-selected={view === "data"} class:on={view === "data"} onclick={() => (view = "data")}>Data</button>
      <button role="tab" aria-selected={view === "structure"} class:on={view === "structure"} onclick={() => (view = "structure")}>Structure</button>
    </div>
    {#if view === "data"}
      <form
        class="filter"
        onsubmit={(e) => {
          e.preventDefault();
          void reload();
        }}
      >
        <label class="where" for="filter-{tab.id}">WHERE</label>
        <input
          autocorrect="off"
          autocapitalize="off"
          id="filter-{tab.id}"
          type="text"
          placeholder="e.g. status = 'active' AND id > 100"
          spellcheck="false"
          autocomplete="off"
          bind:value={filter}
          aria-invalid={filterError ? "true" : undefined}
        />
        <button type="submit" class="apply" disabled={loading}>Apply</button>
      </form>
      {#if filterError}<span class="ferr" role="alert">{filterError}</span>{/if}
      {#if editHint && !pending}
        <span class="ro" role="status" title={infoError ? `${editHint}\n${infoError}` : editHint}>
          <Lock size={12} />
          <span class="ro-text">{editHint}</span>
          {#if infoError}
            <button type="button" class="ro-retry" onclick={() => void loadInfo()}>Retry</button>
          {/if}
        </span>
      {/if}
      {#if blockedHint}<span class="hint" role="status">{blockedHint}</span>{/if}
    {/if}
  </header>

  <div class="body">
    <div class="pane" class:hidden={view !== "data"}>
      <section class="rows" aria-label="Results">
        <div class="content">
          {#if loadError}
            <pre class="error" role="alert">{loadError}</pre>
          {:else if !source}
            <p class="note">{loading ? "Loading rows…" : "No data."}</p>
          {:else}
            {#key source}
              <ResultGrid
                bind:recordMode
                bind:this={grid}
                {source}
                {sort}
                {onSort}
                {editing}
                {engine}
                rowOffset={source.offset}
                autofocus={visible}
                onSelection={(n) => (selectedCount = n)}
                onBlocked={(r) => (blockedHint = r)}
              />
            {/key}
          {/if}
        </div>
        <ResultsToolbar
    bind:recordMode
          kind="table"
          source={source}
          refreshing={refreshing || loading}
          onRefresh={() => void refresh()}
          autoRefresh={autoSeconds}
          onAutoRefresh={setAuto}
          {pendingCount}
          {saving}
          {saveError}
          onSave={() => void bar?.save()}
          onCancelChanges={() => pending?.clear()}
          {rowActions}
          onEdit={() => grid?.editSelected()}
          onAdd={() => pending?.addRow()}
          onDuplicate={duplicateRow}
          onDelete={() => grid?.deleteSelected()}
          {nav}
          onNav={(a) => void navigate(a)}
          {fetchSize}
          onFetchSize={(n) => void changeFetchSize(n)}
          {badge}
          {counting}
          onCalculate={() => void ensureTotal()}
          {statusLine}
          {notes}
        />
      </section>
    </div>
    {#if view === "structure" && tab.object && tab.connectionId}
      <StructureView connectionId={tab.connectionId} object={tab.object} />
    {/if}
  </div>

  {#if view === "data"}
    <EditBar
      bind:this={bar}
      count={pendingCount}
      loadPreview={previewEdits}
      onConfirm={applyEdits}
      bind:error={saveError}
    />
  {/if}
</div>

<style>
  .viewer {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 6px 10px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-elevated);
  }
  .seg {
    display: flex;
    padding: 2px;
    border-radius: var(--radius);
    background: var(--bg-sunken);
  }
  .seg button {
    padding: 2px 12px;
    border-radius: 4px;
    color: var(--fg-muted);
  }
  .seg button.on {
    background: var(--bg-elevated);
    color: var(--fg);
    box-shadow: var(--shadow);
  }
  .filter {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .where {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--fg-muted);
  }
  input {
    flex: 1;
    min-width: 0;
    height: 26px;
    padding: 0 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-sunken);
    font-family: var(--font-mono);
    font-size: 12.5px;
  }
  input[aria-invalid="true"] {
    border-color: var(--danger);
  }
  .apply {
    padding: 3px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .apply:hover:not(:disabled) {
    background: color-mix(in srgb, var(--fg) 8%, transparent);
  }
  .apply:disabled {
    opacity: 0.5;
  }
  .ferr {
    color: var(--danger);
    font-size: 12px;
  }
  .hint {
    color: var(--fg-muted);
    font-size: 12px;
  }
  /* Read-only badge: it has to be seen, so it uses the warning color, not muted text. */
  .ro {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 6px;
    max-width: 45%;
    padding: 2px 8px;
    border: 1px solid color-mix(in srgb, var(--warning) 60%, transparent);
    border-radius: var(--radius);
    background: color-mix(in srgb, var(--warning) 14%, transparent);
    color: var(--warning);
    font-size: 12px;
    font-weight: 600;
  }
  .ro-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ro-retry {
    flex: none;
    padding: 0 6px;
    border: 1px solid currentColor;
    border-radius: 4px;
    color: inherit;
    font-size: 11px;
  }
  .ro-retry:hover {
    background: color-mix(in srgb, var(--warning) 22%, transparent);
  }
  .body {
    flex: 1;
    min-height: 0;
  }
  .pane {
    height: 100%;
  }
  .rows {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    background: var(--bg);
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
  .hidden {
    display: none;
  }
</style>

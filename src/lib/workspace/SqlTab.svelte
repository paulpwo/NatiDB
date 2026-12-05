<script lang="ts">
  /* One script tab: toolbar, editor, resizable split and results. */
  import { loadCompletionSchema, toSqlSchema } from "../editor/completion";
  import { onMount } from "svelte";
  import type SqlEditor from "../editor/SqlEditor.svelte";
  import ResultsPane from "../grid/ResultsPane.svelte";
  import { registerEditor } from "../menu/editorBridge";
  import { sessions } from "../state/sessions.svelte";
  import { workspace, type WorkspaceTab } from "../state/workspace.svelte";

  let { tab }: { tab: WorkspaceTab } = $props();

  const runner = $derived(workspace.runnerFor(tab.id));
  let editor = $state<SqlEditor | undefined>();
  // CodeMirror is the largest dependency: it loads when the first script tab mounts, not at startup.
  let Editor = $state<typeof SqlEditor | null>(null);
  onMount(() => {
    void import("../editor/SqlEditor.svelte").then((m) => (Editor = m.default));
  });
  let area: HTMLDivElement;
  let split = $state(0.5);
  let schema = $state.raw<Record<string, string[]> | null>(null);
  let schemaError = $state<string | null>(null);

  const connection = $derived(sessions.connectionById(tab.connectionId));
  const engine = $derived(connection?.engine ?? null);
  const sessionId = $derived(sessions.sessionFor(tab.connectionId)?.sessionId ?? null);
  const sqlConnections = $derived(sessions.connections.filter((c) => c.engine !== "redis"));

  // Autocomplete schema follows the open session of the tab's connection.
  $effect(() => {
    const id = sessionId;
    schema = null;
    schemaError = null;
    if (!id) return;
    let stale = false;
    loadCompletionSchema(id)
      .then((s) => {
        if (!stale) schema = toSqlSchema(s);
      })
      .catch((e: unknown) => {
        if (!stale) schemaError = e instanceof Error ? e.message : String((e as { message?: string }).message ?? e);
      });
    return () => {
      stale = true;
    };
  });

  async function refreshSchema() {
    if (!sessionId) return;
    try {
      schema = toSqlSchema(await loadCompletionSchema(sessionId, true));
      schemaError = null;
    } catch (e) {
      schemaError = (e as { message?: string }).message ?? String(e);
    }
  }

  const run = (sql: string) => void runner.run(tab.connectionId, sql);

  // The native menu (Run Statement / Run Script) reaches this tab's editor through the bridge.
  $effect(() =>
    registerEditor(tab.id, {
      runStatement: () => {
        const sql = editor?.currentStatementText();
        if (sql) run(sql);
      },
      runScript: () => {
        const sql = editor?.scriptText();
        if (sql?.trim()) run(sql);
      },
    }),
  );

  function dragSplit(e: PointerEvent) {
    const target = e.currentTarget as HTMLElement;
    target.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => {
      const r = area.getBoundingClientRect();
      split = Math.min(0.85, Math.max(0.15, (ev.clientY - r.top) / r.height));
    };
    const up = () => {
      target.removeEventListener("pointermove", move);
      target.removeEventListener("pointerup", up);
    };
    target.addEventListener("pointermove", move);
    target.addEventListener("pointerup", up);
  }

  function splitKey(e: KeyboardEvent) {
    if (e.key === "ArrowUp") split = Math.max(0.15, split - 0.05);
    if (e.key === "ArrowDown") split = Math.min(0.85, split + 0.05);
  }
</script>

<div class="sqltab">
  <header class="toolbar">
    <label class="conn">
      <span class="dot" style:background={connection?.color ?? "var(--border)"}></span>
      <select
        aria-label="Connection"
        value={tab.connectionId ?? ""}
        onchange={(e) => workspace.setConnection(tab.id, e.currentTarget.value || null)}
      >
        <option value="">No connection</option>
        {#each sqlConnections as c (c.id)}
          <option value={c.id}>{c.name}</option>
        {/each}
      </select>
    </label>
    <button class="btn primary" disabled={runner.running} onclick={() => run(editor?.currentStatementText() ?? "")} title="Run statement (Cmd/Ctrl+Enter)">
      Run
    </button>
    <button class="btn" disabled={runner.running} onclick={() => run(editor?.scriptText() ?? "")} title="Run script (Cmd/Ctrl+Shift+Enter)">
      Run script
    </button>
    {#if runner.running}
      <button class="btn stop" onclick={() => void runner.cancel()} title="Stop (Esc)">Stop</button>
    {/if}
    <span class="spacer"></span>
    {#if schemaError}<span class="warn" title={schemaError}>Autocomplete unavailable</span>{/if}
    <button class="btn ghost" disabled={!sessionId} onclick={refreshSchema} title="Reload tables and columns for autocomplete">
      Refresh schema
    </button>
    {#if tab.saveError}<span class="warn" title={tab.saveError}>Not saved</span>{:else if tab.dirty}<span class="muted">Saving…</span>{:else}<span class="muted">Saved</span>{/if}
  </header>

  <div class="area" bind:this={area} style:grid-template-rows="{split}fr 6px {1 - split}fr">
    <div class="editor" style:border-top="2px solid {connection?.color ?? 'transparent'}">
      {#if Editor}
      <Editor
        bind:this={editor}
        initial={workspace.contentOf(tab.id)}
        {engine}
        {schema}
        running={runner.running}
        cursor={tab.cursor}
        scrollTop={tab.scrollTop}
        onChange={(t) => workspace.setContent(tab.id, t)}
        onCursor={(c, s) => workspace.updateCursor(tab.id, c, s)}
        onRunStatement={run}
        onRunAll={run}
        onCancel={() => void runner.cancel()}
        onSave={() => void workspace.saveNow(tab.id)}
      />
      {/if}
    </div>
    <!-- Focusable separator: the ARIA window-splitter pattern. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class="split"
      role="separator"
      aria-orientation="horizontal"
      aria-label="Resize results"
      aria-valuenow={Math.round(split * 100)}
      aria-valuemin={15}
      aria-valuemax={85}
      tabindex="0"
      onpointerdown={dragSplit}
      onkeydown={splitKey}
    ></div>
    <div class="results"><ResultsPane {runner} visible={workspace.activeId === tab.id} /></div>
  </div>
</div>

<style>
  .sqltab {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 10px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-elevated);
    font-size: 12px;
  }
  .conn {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .dot {
    width: 9px;
    height: 9px;
    border-radius: 50%;
  }
  select {
    height: 26px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-sunken);
    max-width: 220px;
  }
  .btn {
    height: 26px;
    padding: 0 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .btn:hover:not(:disabled) {
    background: color-mix(in srgb, var(--fg) 8%, transparent);
  }
  .btn:disabled {
    opacity: 0.5;
  }
  .btn.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-fg);
    font-weight: 600;
  }
  .btn.primary:hover:not(:disabled) {
    background: color-mix(in srgb, var(--accent) 88%, var(--fg));
  }
  .btn.stop {
    border-color: var(--danger);
    color: var(--danger);
  }
  .btn.ghost {
    border-color: transparent;
    color: var(--fg-muted);
  }
  .spacer {
    flex: 1;
  }
  .muted {
    color: var(--fg-muted);
  }
  .warn {
    color: var(--warning);
  }
  .area {
    flex: 1;
    min-height: 0;
    display: grid;
  }
  .editor,
  .results {
    min-height: 0;
    overflow: hidden;
  }
  .split {
    background: var(--border);
    cursor: row-resize;
    transition: background 120ms;
  }
  .split:hover,
  .split:focus-visible {
    background: var(--accent);
  }
</style>

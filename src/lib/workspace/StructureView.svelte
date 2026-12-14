<script lang="ts">
  /* Columns, indexes and DDL of a table (the "Structure" sub-tab of the table viewer). */
  import { toAppError } from "../api/invoke";
  import { describeTable } from "../api/meta";
  import type { DbObjectRef, TableInfo } from "../api/types";
  import { sessions } from "../state/sessions.svelte";
  import { highlightSql } from "../editor/highlightSql";

  let { connectionId, object }: { connectionId: string; object: DbObjectRef } = $props();

  let info = $state<TableInfo | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(true);

  async function load() {
    loading = true;
    error = null;
    try {
      const session = await sessions.ensureSession(connectionId);
      info = await describeTable(session.sessionId, object);
    } catch (e) {
      error = e instanceof Error ? e.message : toAppError(e).message;
    } finally {
      loading = false;
    }
  }
  $effect(() => {
    void load();
  });

  const ddlSpans = $derived(info?.ddl ? highlightSql(info.ddl, sessions.connectionById(connectionId)?.engine) : []);
</script>

<div class="structure">
  {#if loading}
    <p class="note">Loading structure…</p>
  {:else if error}
    <p class="note err" role="alert">{error}</p>
  {:else if info}
    <h3>Columns</h3>
    <table>
      <thead>
        <tr><th>Name</th><th>Type</th><th>Null</th><th>Default</th><th>Key</th><th>Comment</th></tr>
      </thead>
      <tbody>
        {#each info.columns as c (c.name)}
          <tr>
            <td class="mono">{c.name}</td>
            <td class="mono type">{c.typeName}</td>
            <td>{c.nullable ? "yes" : "no"}</td>
            <td class="mono">{c.default ?? ""}</td>
            <td>{c.primaryKey ? "PK" : ""}</td>
            <td>{c.comment ?? ""}</td>
          </tr>
        {/each}
      </tbody>
    </table>

    <h3>Indexes</h3>
    {#if info.indexes.length === 0}
      <p class="note">No indexes.</p>
    {:else}
      <table>
        <thead><tr><th>Name</th><th>Columns</th><th>Unique</th></tr></thead>
        <tbody>
          {#each info.indexes as ix (ix.name)}
            <tr>
              <td class="mono">{ix.name}{ix.primary ? " (primary)" : ""}</td>
              <td class="mono">{ix.columns.join(", ")}</td>
              <td>{ix.unique ? "yes" : "no"}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}

    {#if info.ddl}
      <h3>DDL</h3>
      <pre class="ddl" data-testid="ddl">{#each ddlSpans as s, i (i)}{#if s.cls}<span class={s.cls}>{s.text}</span>{:else}{s.text}{/if}{/each}</pre>
    {/if}
  {/if}
</div>

<style>
  .structure {
    height: 100%;
    overflow: auto;
    padding: 4px 16px 20px;
    user-select: text;
  }
  h3 {
    margin: 18px 0 6px;
    font-size: 11px;
    font-weight: 650;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--fg-muted);
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    padding: 4px 10px;
    text-align: left;
    border-bottom: 1px solid var(--border);
    white-space: nowrap;
  }
  th {
    font-weight: 600;
    color: var(--fg-muted);
    background: var(--grid-header);
  }
  .type {
    color: var(--syn-type);
  }
  .note {
    color: var(--fg-muted);
    margin: 12px 0;
  }
  .note.err {
    color: var(--danger);
  }
  .ddl {
    margin: 0;
    padding: 12px 14px;
    overflow: auto;
    background: var(--bg-sunken);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    font-family: var(--font-mono);
    font-size: 12.5px;
    line-height: 1.55;
  }
  .ddl :global(.tok-keyword) {
    color: var(--syn-keyword);
    font-weight: var(--syn-keyword-weight, normal);
  }
  .ddl :global(.tok-ident) {
    color: var(--syn-column);
  }
  .ddl :global(.tok-string) {
    color: var(--syn-string);
  }
  .ddl :global(.tok-number) {
    color: var(--syn-number);
  }
  .ddl :global(.tok-comment) {
    color: var(--syn-comment);
    font-style: italic;
  }
  .ddl :global(.tok-type) {
    color: var(--syn-type);
  }
  .ddl :global(.tok-function) {
    color: var(--syn-function);
  }
  .ddl :global(.tok-operator) {
    color: var(--syn-operator);
  }
</style>

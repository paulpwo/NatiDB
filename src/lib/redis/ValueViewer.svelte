<script lang="ts">
  /* Value pane: one view per Redis type, with the key's header (type, TTL, size). */
  import RefreshCw from "lucide-svelte/icons/refresh-cw";
  import type { RedisKey, RedisValue } from "../api/types";
  import { formatTtl, tryPrettyJson } from "./format";
  import TypeBadge from "./TypeBadge.svelte";

  let {
    info,
    value,
    loading,
    error,
    onRefresh,
  }: {
    info: RedisKey | null;
    value: RedisValue | null;
    loading: boolean;
    error: string | null;
    onRefresh: () => void;
  } = $props();

  let pretty = $state(true);

  const shown = $derived(value && value.kind !== "none" ? value : null);
  const json = $derived(shown?.kind === "string" ? tryPrettyJson(shown.value) : null);
  const total = $derived(
    shown && shown.kind !== "string" ? shown.total : shown ? (shown.totalLength ?? shown.value.length) : 0,
  );
  const loaded = $derived.by(() => {
    if (!shown) return 0;
    switch (shown.kind) {
      case "string":
        return shown.value.length;
      case "hash":
      case "stream":
        return shown.entries.length;
      case "list":
        return shown.items.length;
      case "set":
      case "zset":
        return shown.members.length;
    }
  });
  const unit = $derived(shown?.kind === "string" ? "chars" : shown?.kind === "hash" ? "fields" : shown?.kind === "stream" ? "entries" : "items");
</script>

<div class="viewer">
  {#if !info}
    <div class="placeholder">
      <p class="title">Select a key</p>
      <p>Pick a key on the left to inspect its value, or run a command below.</p>
    </div>
  {:else}
    <header>
      <TypeBadge kind={info.kind} />
      <h2 class="mono" title={info.key}>{info.key}</h2>
      <span class="meta">TTL <b>{info.ttl === -1 ? "no expiry" : formatTtl(info.ttl)}</b></span>
      {#if shown}
        <span class="meta"><b>{total.toLocaleString()}</b> {unit}</span>
      {/if}
      <button class="icon" onclick={onRefresh} aria-label="Refresh value" title="Refresh value" disabled={loading}>
        <RefreshCw size={14} />
      </button>
    </header>

    <div class="body">
      {#if error}
        <p class="error" role="alert">{error}</p>
      {:else if !value}
        <p class="muted">Loading\u2026</p>
      {:else if value.kind === "none"}
        <p class="muted">This key no longer exists.</p>
      {:else}
        {#if shown && shown.kind !== "string" && loaded < total}
          <p class="cap">Showing the first {loaded.toLocaleString()} of {total.toLocaleString()} {unit}.</p>
        {/if}

        {#if value.kind === "string"}
          {#if value.truncated}
            <p class="cap" role="status">
              Showing the first 1 MiB of {(value.totalLength ?? value.value.length).toLocaleString()} chars. The rest is not loaded.
            </p>
          {/if}
          {#if json}
            <div class="toggle" role="group" aria-label="String view">
              <button class:on={pretty} aria-pressed={pretty} onclick={() => (pretty = true)}>JSON</button>
              <button class:on={!pretty} aria-pressed={!pretty} onclick={() => (pretty = false)}>Raw</button>
            </div>
          {/if}
          <pre class="text mono">{json && pretty ? json : value.value}</pre>
        {:else if value.kind === "hash"}
          <table>
            <thead><tr><th>Field</th><th>Value</th></tr></thead>
            <tbody>
              {#each value.entries as [field, v] (field)}
                <tr><td class="mono key">{field}</td><td class="mono">{v}</td></tr>
              {/each}
            </tbody>
          </table>
        {:else if value.kind === "zset"}
          <table>
            <thead><tr><th class="num">Score</th><th>Member</th></tr></thead>
            <tbody>
              {#each value.members as [member, score] (member)}
                <tr><td class="mono num">{score}</td><td class="mono">{member}</td></tr>
              {/each}
            </tbody>
          </table>
        {:else if value.kind === "list"}
          <ol class="items">
            {#each value.items as item, i (i)}
              <li><span class="idx">{i}</span><span class="mono">{item}</span></li>
            {/each}
          </ol>
        {:else if value.kind === "set"}
          <ul class="items">
            {#each value.members as m (m)}
              <li><span class="mono">{m}</span></li>
            {/each}
          </ul>
        {:else if value.kind === "stream"}
          <div class="stream">
            {#each value.entries as entry (entry.id)}
              <section>
                <h3 class="mono">{entry.id}</h3>
                <table>
                  <tbody>
                    {#each entry.fields as [f, v], i (i)}
                      <tr><td class="mono key">{f}</td><td class="mono">{v}</td></tr>
                    {/each}
                  </tbody>
                </table>
              </section>
            {/each}
          </div>
        {/if}
      {/if}
    </div>
  {/if}
</div>

<style>
  .viewer {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  header {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 16px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-elevated);
  }
  h2 {
    flex: 1;
    min-width: 0;
    margin: 0;
    font-size: 13.5px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    flex: none;
    color: var(--fg-muted);
    font-size: 12px;
  }
  .meta b {
    color: var(--fg);
    font-weight: 600;
  }
  .icon {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: var(--radius);
    color: var(--fg-muted);
    cursor: pointer;
  }
  .icon:hover:not(:disabled) {
    background: var(--selection);
    color: var(--fg);
  }
  .icon:disabled {
    opacity: 0.5;
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 16px;
    user-select: text;
    -webkit-user-select: text;
  }
  .placeholder {
    height: 100%;
    display: grid;
    place-content: center;
    gap: 4px;
    text-align: center;
    color: var(--fg-muted);
  }
  .placeholder p {
    margin: 0;
  }
  .placeholder .title {
    color: var(--fg);
    font-size: 15px;
    font-weight: 600;
  }
  .muted {
    color: var(--fg-muted);
  }
  .error {
    margin: 0;
    padding: 10px 12px;
    border-radius: var(--radius);
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 12%, transparent);
  }
  .cap {
    margin: 0 0 12px;
    padding: 6px 10px;
    border-radius: var(--radius);
    font-size: 12px;
    color: var(--warning);
    background: color-mix(in srgb, var(--warning) 12%, transparent);
  }
  .toggle {
    display: inline-flex;
    margin-bottom: 10px;
    padding: 2px;
    border-radius: var(--radius);
    background: var(--bg-sunken);
    border: 1px solid var(--border);
  }
  .toggle button {
    padding: 2px 12px;
    border-radius: 4px;
    font-size: 12px;
    color: var(--fg-muted);
    cursor: pointer;
  }
  .toggle button.on {
    background: var(--bg-elevated);
    color: var(--fg);
    box-shadow: 0 0 0 1px var(--border);
  }
  .text {
    margin: 0;
    padding: 12px 14px;
    border-radius: var(--radius);
    background: var(--bg-sunken);
    border: 1px solid var(--border);
    font-size: 12.5px;
    line-height: 1.6;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 12.5px;
  }
  th {
    position: sticky;
    top: -16px;
    padding: 6px 12px;
    text-align: left;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--fg-muted);
    background: var(--grid-header);
    border-bottom: 1px solid var(--border);
  }
  td {
    padding: 6px 12px;
    vertical-align: top;
    overflow-wrap: anywhere;
    border-bottom: 1px solid var(--border);
  }
  tbody tr:nth-child(even) {
    background: var(--grid-stripe);
  }
  td.key {
    color: var(--syn-function);
    white-space: nowrap;
  }
  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    width: 1%;
  }
  .items {
    margin: 0;
    padding: 0;
    list-style: none;
    font-size: 12.5px;
  }
  .items li {
    display: flex;
    gap: 14px;
    padding: 5px 10px;
    border-bottom: 1px solid var(--border);
    overflow-wrap: anywhere;
  }
  .items li:nth-child(even) {
    background: var(--grid-stripe);
  }
  .idx {
    flex: none;
    min-width: 32px;
    color: var(--fg-muted);
    font-variant-numeric: tabular-nums;
    text-align: right;
  }
  .stream {
    display: grid;
    gap: 12px;
  }
  .stream section {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .stream h3 {
    margin: 0;
    padding: 6px 12px;
    font-size: 12px;
    font-weight: 600;
    color: var(--syn-operator);
    background: var(--grid-header);
  }
  .stream td:first-child {
    width: 1%;
  }
</style>

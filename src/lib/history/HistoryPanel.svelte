<script lang="ts">
  import { tick, untrack } from "svelte";
  import { Check, CircleAlert, Search } from "lucide-svelte";
  import { historyList } from "../api/history";
  import { ownedByMenu } from "../menu/ownership";
  import { toAppError } from "../api/invoke";
  import type { HistoryEntry } from "../api/types";
  import { workspace } from "../state/workspace.svelte";
  import { Button } from "../ui";
  import { toast } from "../ui/toast.svelte";
  import { formatElapsed, relativeTime } from "./format";
  import { historyPanel } from "./panel.svelte";

  const LIMIT = 200;
  const DEBOUNCE_MS = 150;

  let query = $state("");
  let entries = $state<HistoryEntry[]>([]);
  let loadError = $state<string | null>(null);
  let index = $state(0);
  let selectedId = $state<string | null>(null);
  let input = $state<HTMLInputElement>();
  let previous: HTMLElement | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let seq = 0;

  const connectionId = $derived(historyPanel.open ? (workspace.active?.connectionId ?? null) : null);
  const selected = $derived(entries.find((e) => e.id === selectedId));

  async function load(id: string | null) {
    const mine = ++seq;
    if (!id) {
      entries = [];
      loadError = null;
      return;
    }
    try {
      const found = await historyList(id, LIMIT, query.trim() || undefined);
      if (mine !== seq) return;
      entries = found;
      loadError = null;
      index = 0;
    } catch (e) {
      if (mine === seq) loadError = toAppError(e).message;
    }
  }

  // Opening (or switching to another connection's tab) starts a fresh search.
  $effect(() => {
    if (!historyPanel.open) return;
    const id = connectionId;
    untrack(() => {
      previous = document.activeElement as HTMLElement | null;
      query = "";
      selectedId = null;
      entries = [];
      loadError = null;
      void load(id);
    });
    tick().then(() => input?.focus());
  });

  function onSearch() {
    clearTimeout(timer);
    timer = setTimeout(() => void load(connectionId), DEBOUNCE_MS);
  }

  function close() {
    clearTimeout(timer);
    historyPanel.close();
    previous?.focus?.();
  }

  async function select(e: HistoryEntry) {
    selectedId = e.id;
    try {
      await navigator.clipboard.writeText(e.sql);
      toast.success("SQL copied to the clipboard.");
    } catch {
      toast.error("Could not copy to the clipboard.");
    }
  }

  async function openInScript(e: HistoryEntry) {
    try {
      await workspace.openNewScript(connectionId, e.sql);
      historyPanel.close();
    } catch (err) {
      toast.error(toAppError(err).message);
    }
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "ArrowDown") index = entries.length ? (index + 1) % entries.length : 0;
    else if (e.key === "ArrowUp") index = entries.length ? (index - 1 + entries.length) % entries.length : 0;
    else if (e.key === "Enter") {
      if (entries[index]) void select(entries[index]);
    } else if (e.key === "Escape") close();
    else return;
    e.preventDefault();
    tick().then(() => document.querySelector('[data-history-active="true"]')?.scrollIntoView?.({ block: "nearest" }));
  }

  function onWindowKey(e: KeyboardEvent) {
    if (ownedByMenu(e)) return;
    if (!(e.metaKey || e.ctrlKey) || !e.shiftKey || e.altKey || e.isComposing) return;
    if (e.key.toLowerCase() !== "h") return;
    e.preventDefault();
    if (historyPanel.open) close();
    else historyPanel.show();
  }
</script>

<svelte:window onkeydown={onWindowKey} />

{#if historyPanel.open}
  <div class="scrim" role="presentation" onpointerdown={(e) => e.target === e.currentTarget && close()}>
    <div class="panel" role="dialog" aria-modal="true" aria-label="Query history">
      <div class="search">
        <Search size={15} />
        <input
          autocorrect="off"
          autocapitalize="off"
          spellcheck="false"
          bind:this={input}
          bind:value={query}
          oninput={onSearch}
          onkeydown={onKey}
          type="search"
          placeholder="Search query history"
          aria-label="Search history"
          disabled={!connectionId}
        />
      </div>
      {#if !connectionId}
        <p class="note">Open a script or table on a connection to see its history.</p>
      {:else if loadError}
        <p class="note error">{loadError}</p>
      {:else}
        <ul role="listbox" aria-label="History entries">
          {#each entries as e, i (e.id)}
            <li
              role="option"
              aria-selected={e.id === selectedId}
              data-history-active={i === index}
              data-ok={e.ok}
              onpointermove={() => (index = i)}
              onclick={() => select(e)}
              onkeydown={() => {}}
            >
              <div class="meta">
                <span class="mark" class:bad={!e.ok} title={e.ok ? "Succeeded" : "Failed"}>
                  {#if e.ok}<Check size={13} />{:else}<CircleAlert size={13} />{/if}
                </span>
                <span>{relativeTime(e.executedAt)}</span>
                <span>{formatElapsed(e.elapsedMs)}</span>
                {#if e.rows !== null}<span>{e.rows} {e.rows === 1 ? "row" : "rows"}</span>{/if}
              </div>
              <code class="sql">{e.sql}</code>
              {#if e.id === selectedId}
                <div class="actions">
                  <Button size="sm" onclick={(ev: MouseEvent) => (ev.stopPropagation(), openInScript(e))}>Open in new script</Button>
                </div>
              {/if}
            </li>
          {:else}
            <li class="none" role="presentation">{query.trim() ? "No matching queries." : "No queries yet."}</li>
          {/each}
        </ul>
        {#if selected}<p class="hint">Copied. Esc closes.</p>{/if}
      {/if}
    </div>
  </div>
{/if}

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 55;
    display: flex;
    justify-content: center;
    align-items: flex-start;
    padding-top: 10vh;
    background: color-mix(in srgb, var(--bg-sunken) 45%, transparent);
  }
  .panel {
    width: min(680px, calc(100vw - 32px));
    max-height: 76vh;
    display: flex;
    flex-direction: column;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-lg);
    overflow: hidden;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 14px;
    height: 46px;
    flex: none;
    border-bottom: 1px solid var(--border);
    color: var(--fg-muted);
  }
  input {
    flex: 1;
    background: none;
    border: 0;
    outline: none;
    box-shadow: none;
    font-size: var(--fs-md);
    color: var(--fg);
  }
  input::placeholder {
    color: var(--fg-subtle);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 6px;
    overflow: auto;
    min-height: 0;
  }
  li {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 8px 10px;
    border-radius: var(--radius);
    cursor: default;
  }
  li[data-history-active="true"] {
    background: var(--bg-hover);
  }
  li[aria-selected="true"] {
    background: var(--accent-soft);
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .meta {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: var(--fs-sm);
    color: var(--fg-muted);
  }
  .mark {
    display: inline-grid;
    color: var(--success);
  }
  .mark.bad {
    color: var(--danger);
  }
  .sql {
    font-family: var(--font-mono);
    font-size: var(--fs-sm);
    color: var(--fg);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    padding-top: 4px;
  }
  .none,
  .note {
    color: var(--fg-muted);
    text-align: center;
    padding: 18px 14px;
    margin: 0;
  }
  .note.error {
    color: var(--danger);
  }
  .hint {
    margin: 0;
    padding: 6px 14px;
    border-top: 1px solid var(--border);
    font-size: var(--fs-xs);
    color: var(--fg-muted);
  }
</style>

<script lang="ts">
  /*
   * Redis browser for one connection: key list, value viewer and command console.
   * Owner: T4. The workspace (T6) renders it inside a "redis" tab with these props only.
   */
  import { untrack } from "svelte";
  import Search from "lucide-svelte/icons/search";
  import RefreshCw from "lucide-svelte/icons/refresh-cw";
  import X from "lucide-svelte/icons/x";
  import { redisCommand, redisGet, redisScan, toAppError } from "../api";
  import type { RedisKey, RedisValue } from "../api/types";
  import { sessions } from "../state/sessions.svelte";
  import Console from "./Console.svelte";
  import { globPattern, isReadOnlyLine } from "./format";
  import KeyList from "./KeyList.svelte";
  import ValueViewer from "./ValueViewer.svelte";

  let { connectionId }: { connectionId: string } = $props();

  const PAGE_SIZE = 500;
  const FILTER_DEBOUNCE_MS = 300;

  let sessionId = $state<string | null>(null);
  let connectError = $state<string | null>(null);

  let filter = $state("");
  let keys = $state<RedisKey[]>([]);
  let cursor = $state("0");
  let scanning = $state(false);
  let scanError = $state<string | null>(null);

  let selected = $state<string | null>(null);
  let value = $state<RedisValue | null>(null);
  let valueLoading = $state(false);
  let valueError = $state<string | null>(null);

  // Responses from superseded requests are dropped by comparing these sequence numbers.
  let scanSeq = 0;
  let valueSeq = 0;
  let debounce: ReturnType<typeof setTimeout> | undefined;

  const selectedInfo = $derived(keys.find((k) => k.key === selected) ?? null);
  const hasMore = $derived(sessionId !== null && cursor !== "0");

  async function connect(id: string) {
    sessionId = null;
    connectError = null;
    keys = [];
    selected = null;
    value = null;
    try {
      const info = await sessions.ensureSession(id);
      if (id !== connectionId) return;
      sessionId = info.sessionId;
      await resetScan();
    } catch (e) {
      connectError = toAppError(e).message;
    }
  }

  $effect(() => {
    const id = connectionId;
    untrack(() => void connect(id));
    return () => clearTimeout(debounce);
  });

  async function loadPage(reset: boolean) {
    if (!sessionId) return;
    const seq = reset ? ++scanSeq : scanSeq;
    scanning = true;
    scanError = null;
    try {
      const page = await redisScan(sessionId, globPattern(filter), reset ? "0" : cursor, PAGE_SIZE);
      if (seq !== scanSeq) return;
      if (reset) {
        keys = page.keys;
      } else {
        const known = new Set(keys.map((k) => k.key));
        keys = keys.concat(page.keys.filter((k) => !known.has(k.key)));
      }
      cursor = page.cursor;
    } catch (e) {
      if (seq !== scanSeq) return;
      scanError = toAppError(e).message;
      // Stop auto-loading on failure; the user retries with Refresh.
      cursor = "0";
    } finally {
      if (seq === scanSeq) scanning = false;
    }
  }

  async function resetScan() {
    cursor = "0";
    await loadPage(true);
  }

  function loadMore() {
    if (!scanning && cursor !== "0") void loadPage(false);
  }

  function onFilterInput() {
    clearTimeout(debounce);
    debounce = setTimeout(() => void resetScan(), FILTER_DEBOUNCE_MS);
  }

  function applyFilterNow() {
    clearTimeout(debounce);
    void resetScan();
  }

  function clearFilter() {
    filter = "";
    applyFilterNow();
  }

  async function loadValue(key: string) {
    if (!sessionId) return;
    const seq = ++valueSeq;
    valueLoading = true;
    valueError = null;
    try {
      const v = await redisGet(sessionId, key);
      if (seq === valueSeq) value = v;
    } catch (e) {
      if (seq === valueSeq) valueError = toAppError(e).message;
    } finally {
      if (seq === valueSeq) valueLoading = false;
    }
  }

  function select(key: string) {
    if (key === selected) return;
    selected = key;
    value = null;
    void loadValue(key);
  }

  async function refreshAll() {
    await resetScan();
    if (selected) await loadValue(selected);
  }

  /** Console runner: after a write the key list and open value are reloaded. */
  async function runCommand(line: string): Promise<unknown> {
    if (!sessionId) throw new Error("Not connected");
    const reply = await redisCommand(sessionId, line);
    if (!isReadOnlyLine(line)) void refreshAll();
    return reply;
  }
</script>

<section class="redis-view" data-connection={connectionId}>
  {#if connectError}
    <div class="state">
      <p class="title">Could not connect to Redis</p>
      <p class="detail" role="alert">{connectError}</p>
      <button class="primary" onclick={() => connect(connectionId)}>Try again</button>
    </div>
  {:else if !sessionId}
    <div class="state"><p class="muted">Connecting\u2026</p></div>
  {:else}
    <aside class="keys">
      <div class="search">
        <Search size={14} />
        <input
          autocorrect="off"
          autocapitalize="off"
          type="text"
          bind:value={filter}
          oninput={onFilterInput}
          onkeydown={(e) => e.key === "Enter" && applyFilterNow()}
          placeholder="Filter keys (user:*)"
          aria-label="Filter keys"
          spellcheck="false"
          autocomplete="off"
        />
        {#if filter}
          <button class="icon" onclick={clearFilter} aria-label="Clear filter"><X size={14} /></button>
        {/if}
        <button class="icon" onclick={refreshAll} aria-label="Refresh keys" title="Refresh keys" disabled={scanning}>
          <RefreshCw size={14} />
        </button>
      </div>
      {#if scanError}
        <p class="scan-error" role="alert">{scanError}</p>
      {/if}
      <KeyList {keys} {selected} {hasMore} loading={scanning} onSelect={select} onLoadMore={loadMore} />
    </aside>
    <main class="value">
      <ValueViewer
        info={selectedInfo}
        {value}
        loading={valueLoading}
        error={valueError}
        onRefresh={() => selected && loadValue(selected)}
      />
    </main>
    <div class="console-pane">
      <Console onRun={runCommand} />
    </div>
  {/if}
</section>

<style>
  .redis-view {
    height: 100%;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(240px, 340px) minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr) minmax(140px, 32%);
    grid-template-areas:
      "keys value"
      "console console";
    background: var(--bg);
  }
  .keys {
    grid-area: keys;
    display: flex;
    flex-direction: column;
    min-height: 0;
    border-right: 1px solid var(--border);
    background: var(--bg);
  }
  .value {
    grid-area: value;
    min-width: 0;
    min-height: 0;
    background: var(--bg);
  }
  .console-pane {
    grid-area: console;
    min-height: 0;
    border-top: 1px solid var(--border);
  }
  .search {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 10px 10px 6px;
    padding: 0 6px 0 10px;
    height: 32px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-sunken);
    color: var(--fg-muted);
  }
  .search:focus-within {
    border-color: var(--accent);
    box-shadow: var(--focus-ring);
  }
  .search input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--fg);
  }
  .search input::placeholder {
    color: var(--fg-muted);
  }
  .icon {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: 4px;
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
  .scan-error {
    margin: 0 10px 6px;
    padding: 6px 10px;
    border-radius: var(--radius);
    font-size: 12px;
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 12%, transparent);
  }
  .state {
    grid-column: 1 / -1;
    grid-row: 1 / -1;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 8px;
    text-align: center;
  }
  .state p {
    margin: 0;
  }
  .title {
    font-size: 15px;
    font-weight: 600;
  }
  .detail {
    max-width: 420px;
    color: var(--danger);
  }
  .muted {
    color: var(--fg-muted);
  }
  .primary {
    margin-top: 4px;
    padding: 6px 16px;
    border-radius: var(--radius);
    background: var(--accent);
    color: var(--accent-fg);
    font-weight: 600;
    cursor: pointer;
  }
</style>

<script lang="ts">
  /*
   * Virtualized key list: only the rows in (or near) the viewport exist in the DOM, so a
   * keyspace of hundreds of thousands of loaded keys stays cheap. Asks for the next SCAN page
   * when the viewport gets close to the end.
   */
  import type { RedisKey } from "../api/types";
  import { formatTtl } from "./format";
  import TypeBadge from "./TypeBadge.svelte";

  let {
    keys,
    selected,
    hasMore,
    loading,
    onSelect,
    onLoadMore,
  }: {
    keys: RedisKey[];
    selected: string | null;
    hasMore: boolean;
    loading: boolean;
    onSelect: (key: string) => void;
    onLoadMore: () => void;
  } = $props();

  const ROW = 32;
  const OVERSCAN = 8;
  const PREFETCH_ROWS = 12;
  // jsdom and hidden panes report 0; assume a tall viewport so rows still render.
  const FALLBACK_VIEWPORT = 640;

  let scroller = $state<HTMLDivElement>();
  let scrollTop = $state(0);
  let viewport = $state(0);

  const height = $derived(viewport || FALLBACK_VIEWPORT);
  const first = $derived(Math.max(0, Math.floor(scrollTop / ROW) - OVERSCAN));
  const last = $derived(Math.min(keys.length, Math.ceil((scrollTop + height) / ROW) + OVERSCAN));
  const visible = $derived(keys.slice(first, last));

  // Keep loading while the viewport is near the end (also fills the pane when SCAN pages are sparse).
  $effect(() => {
    if (hasMore && !loading && last >= keys.length - PREFETCH_ROWS) onLoadMore();
  });

  $effect(() => {
    if (!scroller) return;
    const measure = () => (viewport = scroller?.clientHeight ?? 0);
    measure();
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  });

  function onScroll() {
    scrollTop = scroller?.scrollTop ?? 0;
  }

  function move(delta: number) {
    if (keys.length === 0) return;
    const current = keys.findIndex((k) => k.key === selected);
    const next = Math.min(keys.length - 1, Math.max(0, current < 0 ? 0 : current + delta));
    onSelect(keys[next].key);
    if (!scroller) return;
    const top = next * ROW;
    if (top < scroller.scrollTop) scroller.scrollTop = top;
    else if (top + ROW > scroller.scrollTop + height) scroller.scrollTop = top + ROW - height;
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === "ArrowDown") move(1);
    else if (e.key === "ArrowUp") move(-1);
    else return;
    e.preventDefault();
  }
</script>

<div class="keylist">
  <!-- svelte-ignore a11y_no_noninteractive_element_to_interactive_role -->
  <div
    class="scroller"
    bind:this={scroller}
    onscroll={onScroll}
    onkeydown={onKeydown}
    role="listbox"
    aria-label="Keys"
    tabindex="0"
  >
    {#if keys.length === 0}
      <p class="empty">{loading ? "Scanning\u2026" : "No keys match this filter."}</p>
    {:else}
      <div class="canvas" style:height="{keys.length * ROW}px">
        {#each visible as k, i (k.key)}
          <button
            class="row"
            class:selected={k.key === selected}
            style:top="{(first + i) * ROW}px"
            role="option"
            aria-selected={k.key === selected}
            tabindex="-1"
            title={k.key}
            onclick={() => onSelect(k.key)}
          >
            <TypeBadge kind={k.kind} />
            <span class="name mono">{k.key}</span>
            <span class="ttl" class:expiring={k.ttl >= 0}>{formatTtl(k.ttl)}</span>
          </button>
        {/each}
      </div>
    {/if}
  </div>
  <footer>
    <span>{keys.length.toLocaleString()} {keys.length === 1 ? "key" : "keys"}{hasMore ? " loaded" : ""}</span>
    {#if hasMore}
      <button class="more" onclick={onLoadMore} disabled={loading}>{loading ? "Loading\u2026" : "Load more"}</button>
    {/if}
  </footer>
</div>

<style>
  .keylist {
    display: flex;
    flex-direction: column;
    min-height: 0;
    flex: 1;
  }
  .scroller {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    outline: none;
  }
  .scroller:focus-visible {
    box-shadow: inset var(--focus-ring);
  }
  .canvas {
    position: relative;
  }
  .row {
    position: absolute;
    left: 0;
    right: 0;
    height: 32px;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 12px;
    text-align: left;
    cursor: pointer;
  }
  .row:hover {
    background: color-mix(in srgb, var(--selection) 45%, transparent);
  }
  .row.selected {
    background: var(--selection);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12.5px;
  }
  .ttl {
    flex: none;
    min-width: 28px;
    text-align: right;
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    color: var(--fg-muted);
  }
  .ttl.expiring {
    color: var(--warning);
  }
  .empty {
    margin: 0;
    padding: 24px 16px;
    color: var(--fg-muted);
    text-align: center;
  }
  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 12px;
    border-top: 1px solid var(--border);
    color: var(--fg-muted);
    font-size: 12px;
  }
  .more {
    color: var(--accent);
    font-weight: 500;
    cursor: pointer;
    padding: 2px 6px;
    border-radius: 4px;
  }
  .more:hover:not(:disabled) {
    background: color-mix(in srgb, var(--accent) 14%, transparent);
  }
  .more:disabled {
    color: var(--fg-muted);
  }
</style>

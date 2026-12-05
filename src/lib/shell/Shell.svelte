<script lang="ts">
  import type { Component, Snippet } from "svelte";
  import { historyPanel } from "../history/panel.svelte";

  // App frame: resizable sidebar, main area and a status bar. Content comes in as snippets.
  import { SIDEBAR_MAX, SIDEBAR_MIN, shell } from "./shell-state.svelte";

  let { sidebar, main, status }: { sidebar: Snippet; main: Snippet; status: Snippet } = $props();

  // The history panel loads the first time it opens.
  let History = $state<Component | null>(null);
  $effect(() => {
    if (historyPanel.open && !History) void import("../history/HistoryPanel.svelte").then((m) => (History = m.default));
  });

  const MIN = SIDEBAR_MIN;
  const MAX = SIDEBAR_MAX;
  let sidebarWidth = $derived(shell.sidebarWidth);
  let dragging = $state(false);

  function clamp(v: number) {
    return Math.min(MAX, Math.max(MIN, Math.round(v)));
  }

  function onPointerDown(e: PointerEvent) {
    dragging = true;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function onPointerMove(e: PointerEvent) {
    if (dragging) shell.sidebarWidth = clamp(e.clientX);
  }

  function onPointerUp() {
    dragging = false;
    shell.persistWidth();
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "ArrowLeft") shell.sidebarWidth = clamp(shell.sidebarWidth - 16);
    if (e.key === "ArrowRight") shell.sidebarWidth = clamp(shell.sidebarWidth + 16);
    shell.persistWidth();
  }
</script>

<div class="shell" class:dragging>
  <div class="body" style:grid-template-columns={shell.sidebarVisible ? `${sidebarWidth}px 4px 1fr` : "1fr"}>
    {#if shell.sidebarVisible}
    <aside class="sidebar">{@render sidebar()}</aside>
    <!-- A focusable separator is the ARIA window-splitter pattern. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class="resizer"
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize sidebar"
      aria-valuemin={MIN}
      aria-valuemax={MAX}
      aria-valuenow={sidebarWidth}
      tabindex="0"
      onpointerdown={onPointerDown}
      onpointermove={onPointerMove}
      onpointerup={onPointerUp}
      onkeydown={onKey}
    ></div>
    {/if}
    <main class="main">{@render main()}</main>
  </div>
  <footer class="status">{@render status()}</footer>
</div>

{#if History}<History />{/if}

<style>
  .shell {
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--bg);
  }
  .shell.dragging {
    cursor: col-resize;
  }
  .body {
    flex: 1;
    min-height: 0;
    display: grid;
  }
  .sidebar {
    background: var(--bg-elevated);
    border-right: 0;
    min-width: 0;
    overflow: hidden;
  }
  .resizer {
    background: var(--border);
    width: 1px;
    justify-self: center;
    cursor: col-resize;
    position: relative;
  }
  /* Wider invisible hit area around the 1px line. */
  .resizer::after {
    content: "";
    position: absolute;
    inset: 0 -3px;
  }
  .resizer:hover,
  .resizer:focus-visible,
  .dragging .resizer {
    background: var(--accent);
    box-shadow: none;
  }
  .main {
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    background: var(--bg);
  }
  .status {
    height: 24px;
    flex: none;
    display: flex;
    align-items: center;
    padding: 0 12px;
    gap: 12px;
    background: var(--bg-sunken);
    border-top: 1px solid var(--border);
    color: var(--fg-muted);
    font-size: 12px;
  }
</style>

<script lang="ts">
  /* Tab strip: connection stripe, dirty dot, close, middle-click close, drag reorder. */
  import { sessions } from "../state/sessions.svelte";
  import { workspace, type WorkspaceTab } from "../state/workspace.svelte";

  let { onNew }: { onNew: () => void } = $props();

  let dragFrom = $state<number | null>(null);
  let dragOver = $state<number | null>(null);

  function colorOf(connectionId: string | null): string | undefined {
    return sessions.connectionById(connectionId)?.color ?? undefined;
  }

  function connectionName(connectionId: string | null): string | undefined {
    return sessions.connectionById(connectionId)?.name;
  }

  /** Database (and schema) a table tab was opened from, so the same table from two databases can be told apart. */
  function originOf(tab: WorkspaceTab): string | undefined {
    if (tab.kind !== "table" || !tab.object) return undefined;
    const { database, schema } = tab.object;
    return [database, schema].filter(Boolean).join(".") || undefined;
  }

  function tooltipOf(tab: WorkspaceTab): string {
    if (tab.kind !== "table") return tab.path ?? tab.title;
    return [connectionName(tab.connectionId), originOf(tab), tab.title].filter(Boolean).join(" › ");
  }

  function drop(to: number) {
    if (dragFrom !== null) workspace.reorder(dragFrom, to);
    dragFrom = dragOver = null;
  }

  function keyNav(e: KeyboardEvent, i: number) {
    const last = workspace.tabs.length - 1;
    const go = (to: number) => {
      e.preventDefault();
      workspace.activate(workspace.tabs[Math.max(0, Math.min(last, to))].id);
    };
    if (e.key === "ArrowRight") go(i + 1);
    else if (e.key === "ArrowLeft") go(i - 1);
    else if (e.key === "Home") go(0);
    else if (e.key === "End") go(last);
  }
</script>

<div class="strip" role="tablist" aria-label="Open editors">
  {#each workspace.tabs as tab, i (tab.id)}
    <div
      class="tab"
      class:on={tab.id === workspace.activeId}
      class:over={dragOver === i && dragFrom !== i}
      role="tab"
      tabindex={tab.id === workspace.activeId ? 0 : -1}
      aria-selected={tab.id === workspace.activeId}
      draggable="true"
      style:--tab-color={colorOf(tab.connectionId) ?? "transparent"}
      title={tooltipOf(tab)}
      onclick={() => workspace.activate(tab.id)}
      onkeydown={(e) => keyNav(e, i)}
      onmousedown={(e) => e.button === 1 && e.preventDefault()}
      onauxclick={(e) => {
        if (e.button === 1) workspace.close(tab.id);
      }}
      ondragstart={(e) => {
        dragFrom = i;
        e.dataTransfer?.setData("text/plain", tab.id);
      }}
      ondragover={(e) => {
        e.preventDefault();
        dragOver = i;
      }}
      ondrop={(e) => {
        e.preventDefault();
        drop(i);
      }}
      ondragend={() => (dragFrom = dragOver = null)}
    >
      <span class="kind">{tab.kind === "table" ? "▦" : tab.kind === "redis" ? "◆" : ""}</span>
      {#if connectionName(tab.connectionId)}
        <span class="conn" data-testid="tab-connection" style:color={colorOf(tab.connectionId)}>{connectionName(tab.connectionId)}</span>
      {/if}
      <span class="title">{tab.title}</span>
      {#if originOf(tab)}
        <span class="db" data-testid="tab-database">{originOf(tab)}</span>
      {/if}
      {#if tab.saveError}
        <span class="dirty err" title={tab.saveError} aria-label="Save failed"></span>
      {:else if tab.dirty}
        <span class="dirty" aria-label="Unsaved changes"></span>
      {/if}
      <button
        class="close"
        aria-label="Close {tab.title}"
        tabindex="-1"
        onclick={(e) => {
          e.stopPropagation();
          workspace.close(tab.id);
        }}>×</button
      >
    </div>
  {/each}
  <button class="new" onclick={onNew} aria-label="New script" title="New script (Cmd/Ctrl+T)">+</button>
</div>

<style>
  .strip {
    display: flex;
    align-items: stretch;
    height: 34px;
    overflow-x: auto;
    overflow-y: hidden;
    background: var(--bg-sunken);
    border-bottom: 1px solid var(--border);
  }
  .tab {
    position: relative;
    flex: none;
    display: flex;
    align-items: center;
    gap: 6px;
    max-width: 300px;
    padding: 0 8px 0 14px;
    color: var(--fg-muted);
    border-right: 1px solid var(--border);
    white-space: nowrap;
    user-select: none;
  }
  /* Connection color stripe (S5). */
  .tab::before {
    content: "";
    position: absolute;
    left: 0;
    top: 0;
    bottom: 0;
    width: 3px;
    background: var(--tab-color);
  }
  .tab:hover {
    color: var(--fg);
    background: color-mix(in srgb, var(--fg) 5%, transparent);
  }
  .tab.on {
    background: var(--bg);
    color: var(--fg);
    margin-bottom: -1px;
    border-bottom: 1px solid var(--bg);
  }
  .tab.over {
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .kind {
    font-size: 10px;
    color: var(--fg-muted);
  }
  .kind:empty {
    display: none;
  }
  .conn {
    flex: none;
    max-width: 90px;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: 11px;
    font-weight: 600;
  }
  .title {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .db {
    flex: none;
    max-width: 110px;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: 11px;
    color: var(--fg-muted);
  }
  .dirty {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent);
  }
  .dirty.err {
    background: var(--danger);
  }
  .close {
    flex: none;
    width: 20px;
    height: 20px;
    border-radius: 4px;
    line-height: 1;
    font-size: 15px;
    color: var(--fg-muted);
    opacity: 0;
  }
  .tab:hover .close,
  .tab.on .close {
    opacity: 1;
  }
  .close:hover {
    background: color-mix(in srgb, var(--fg) 12%, transparent);
    color: var(--fg);
  }
  .new {
    flex: none;
    width: 34px;
    font-size: 17px;
    color: var(--fg-muted);
  }
  .new:hover {
    color: var(--fg);
    background: color-mix(in srgb, var(--fg) 8%, transparent);
  }
</style>

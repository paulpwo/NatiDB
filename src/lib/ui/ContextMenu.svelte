<script lang="ts">
  import { tick } from "svelte";
  import { contextMenu } from "./context-menu.svelte";

  // Host for the shared context menu: keyboard (arrows, Enter, Esc), outside click closes it.
  let menu = $state<HTMLElement>();
  let left = $state(0);
  let top = $state(0);
  let previous: HTMLElement | null = null;

  $effect(() => {
    if (!contextMenu.visible) return;
    previous = document.activeElement as HTMLElement | null;
    left = contextMenu.x;
    top = contextMenu.y;
    tick().then(() => {
      if (!menu) return;
      const r = menu.getBoundingClientRect();
      left = Math.max(4, Math.min(contextMenu.x, window.innerWidth - r.width - 4));
      top = Math.max(4, Math.min(contextMenu.y, window.innerHeight - r.height - 4));
      menu.querySelector<HTMLElement>('[role="menuitem"]:not(:disabled)')?.focus();
    });
  });

  function close(restore = true) {
    contextMenu.close();
    if (restore) previous?.focus?.();
  }

  function onKey(e: KeyboardEvent) {
    const items = [...(menu?.querySelectorAll<HTMLElement>('[role="menuitem"]:not(:disabled)') ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    if (e.key === "Escape") close();
    else if (e.key === "ArrowDown") items[(at + 1) % items.length]?.focus();
    else if (e.key === "ArrowUp") items[(at - 1 + items.length) % items.length]?.focus();
    else if (e.key === "Home") items[0]?.focus();
    else if (e.key === "End") items[items.length - 1]?.focus();
    else if (e.key === "Tab") close();
    else return;
    e.preventDefault();
  }

  function choose(fn?: () => void) {
    close();
    fn?.();
  }
</script>

<svelte:window onpointerdown={(e) => contextMenu.visible && !menu?.contains(e.target as Node) && close(false)} onblur={() => close(false)} />

{#if contextMenu.visible}
  <div class="menu" role="menu" tabindex="-1" bind:this={menu} style:left="{left}px" style:top="{top}px" onkeydown={onKey}>
    {#each contextMenu.items as item, i (i)}
      {#if item.separator}
        <div class="sep" role="separator"></div>
      {:else}
        <button type="button" role="menuitem" class:danger={item.danger} disabled={item.disabled} onclick={() => choose(item.onselect)}>
          <span class="ico">{#if item.icon}<item.icon size={14} />{/if}</span>
          {item.label}
        </button>
      {/if}
    {/each}
  </div>
{/if}

<style>
  .menu {
    position: fixed;
    z-index: 70;
    min-width: 188px;
    padding: 4px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-lg);
    outline: none;
  }
  button {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    height: 28px;
    padding: 0 10px 0 6px;
    border-radius: var(--radius-sm);
    text-align: left;
    color: var(--fg);
  }
  button:hover:not(:disabled),
  button:focus-visible {
    background: var(--accent-soft);
    box-shadow: none;
  }
  button:disabled {
    color: var(--fg-subtle);
  }
  .danger {
    color: var(--danger);
  }
  .ico {
    display: inline-grid;
    place-items: center;
    width: 16px;
    color: var(--fg-muted);
  }
  .danger .ico {
    color: inherit;
  }
  .sep {
    height: 1px;
    margin: 4px 6px;
    background: var(--border);
  }
</style>

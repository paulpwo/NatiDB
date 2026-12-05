<script lang="ts">
  import { tick, type Snippet } from "svelte";
  import Tooltip from "./Tooltip.svelte";

  /*
   * A button that opens a small menu above it (for bottom toolbars). Arrow keys move through the
   * items, Enter or Space picks, Escape closes and returns focus to the button. Items with a
   * `checked` flag behave as a single-choice group (menuitemradio).
   */
  export interface DropdownItem {
    value: string;
    label: string;
    checked?: boolean;
    disabled?: boolean;
  }

  interface Props {
    /** Accessible name and tooltip of the trigger. */
    label: string;
    items: DropdownItem[];
    onselect: (value: string) => void;
    disabled?: boolean;
    disabledReason?: string;
    /** Content of the trigger button. */
    children: Snippet;
  }
  let { label, items, onselect, disabled = false, disabledReason, children }: Props = $props();

  let open = $state(false);
  let root = $state<HTMLSpanElement>();
  let trigger = $state<HTMLButtonElement>();
  let menu = $state<HTMLDivElement>();
  const uid = $props.id();

  const itemEls = () => [...(menu?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [])];

  function close(refocus = false) {
    open = false;
    if (refocus) trigger?.focus();
  }

  async function show(focusIndex: number | "last" = 0) {
    if (disabled) return;
    open = true;
    await tick();
    const els = itemEls();
    const checked = els.findIndex((e) => e.getAttribute("aria-checked") === "true");
    const i = focusIndex === "last" ? els.length - 1 : focusIndex === 0 && checked >= 0 ? checked : focusIndex;
    els[i]?.focus();
  }

  function triggerKey(e: KeyboardEvent) {
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      void show(e.key === "ArrowUp" ? "last" : 0);
    }
  }

  function menuKey(e: KeyboardEvent) {
    const els = itemEls();
    const at = els.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      close(true);
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      els[(at + 1) % els.length]?.focus();
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      els[(at - 1 + els.length) % els.length]?.focus();
    } else if (e.key === "Home") {
      e.preventDefault();
      els[0]?.focus();
    } else if (e.key === "End") {
      e.preventDefault();
      els[els.length - 1]?.focus();
    } else if (e.key === "Tab") {
      close();
    }
  }

  function pick(item: DropdownItem) {
    if (item.disabled) return;
    close(true);
    onselect(item.value);
  }

  function outside(e: PointerEvent) {
    if (open && root && !root.contains(e.target as Node)) close();
  }
</script>

<svelte:window onpointerdown={outside} />

<span class="dd" bind:this={root}>
  <Tooltip text={disabled && disabledReason ? `${label}: ${disabledReason}` : label} placement="top">
    <button
      bind:this={trigger}
      type="button"
      class="trigger"
      aria-label={label}
      aria-haspopup="menu"
      aria-expanded={open}
      aria-controls={open ? `${uid}-menu` : undefined}
      aria-describedby={disabled && disabledReason ? `${uid}-why` : undefined}
      {disabled}
      onclick={() => (open ? close() : void show())}
      onkeydown={triggerKey}
    >
      {@render children()}
    </button>
    {#if disabled && disabledReason}<span class="sr" id="{uid}-why">{disabledReason}</span>{/if}
  </Tooltip>
  {#if open}
    <!-- svelte-ignore a11y_interactive_supports_focus -->
    <div class="menu" id="{uid}-menu" role="menu" aria-label={label} bind:this={menu} onkeydown={menuKey} tabindex="-1">
      {#each items as item (item.value)}
        <button
          type="button"
          class="item"
          role={item.checked === undefined ? "menuitem" : "menuitemradio"}
          aria-checked={item.checked === undefined ? undefined : item.checked}
          disabled={item.disabled}
          onclick={() => pick(item)}
        >
          <span class="mark" aria-hidden="true">{item.checked ? "✓" : ""}</span>{item.label}
        </button>
      {/each}
    </div>
  {/if}
</span>

<style>
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .dd {
    position: relative;
    display: inline-flex;
  }
  .trigger {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 28px;
    padding: 0 6px;
    border-radius: var(--radius);
    color: var(--fg-muted);
    transition: background 0.12s var(--ease), color 0.12s var(--ease);
  }
  .trigger:hover:not(:disabled),
  .trigger[aria-expanded="true"] {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .trigger:disabled {
    opacity: 0.45;
  }
  .menu {
    position: absolute;
    z-index: 70;
    bottom: calc(100% + 6px);
    left: 0;
    display: flex;
    flex-direction: column;
    min-width: 128px;
    padding: 4px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    box-shadow: var(--shadow);
  }
  .item {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 10px 5px 6px;
    border-radius: var(--radius-sm);
    color: var(--fg);
    font-size: var(--fs-sm);
    text-align: left;
    white-space: nowrap;
  }
  .item:hover:not(:disabled),
  .item:focus-visible {
    background: var(--bg-hover);
    outline: none;
  }
  .item:disabled {
    opacity: 0.45;
  }
  .mark {
    width: 12px;
    color: var(--accent);
    font-size: 11px;
  }
</style>

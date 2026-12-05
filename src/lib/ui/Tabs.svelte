<script lang="ts">
  // Tab list with roving focus (arrow keys). The caller renders the panel for `active`.
  type Tab = { id: string; label: string; disabled?: boolean };
  let {
    tabs,
    active = $bindable(""),
    orientation = "horizontal",
    label = "Sections",
  }: { tabs: Tab[]; active?: string; orientation?: "horizontal" | "vertical"; label?: string } = $props();

  let list: HTMLElement;

  function onKey(e: KeyboardEvent) {
    const enabled = tabs.filter((t) => !t.disabled);
    const at = enabled.findIndex((t) => t.id === active);
    const next = orientation === "vertical" ? "ArrowDown" : "ArrowRight";
    const prev = orientation === "vertical" ? "ArrowUp" : "ArrowLeft";
    let to = -1;
    if (e.key === next) to = (at + 1) % enabled.length;
    else if (e.key === prev) to = (at - 1 + enabled.length) % enabled.length;
    else if (e.key === "Home") to = 0;
    else if (e.key === "End") to = enabled.length - 1;
    if (to < 0) return;
    e.preventDefault();
    active = enabled[to].id;
    list.querySelector<HTMLElement>(`[data-tab="${active}"]`)?.focus();
  }
</script>

<!-- svelte-ignore a11y_interactive_supports_focus -->
<div class="tabs {orientation}" role="tablist" aria-label={label} aria-orientation={orientation} bind:this={list} onkeydown={onKey}>
  {#each tabs as t (t.id)}
    <button
      type="button"
      role="tab"
      data-tab={t.id}
      aria-selected={active === t.id}
      tabindex={active === t.id ? 0 : -1}
      disabled={t.disabled}
      class:selected={active === t.id}
      onclick={() => (active = t.id)}>{t.label}</button
    >
  {/each}
</div>

<style>
  .tabs {
    display: flex;
    gap: 2px;
  }
  .tabs.vertical {
    flex-direction: column;
  }
  button {
    padding: 6px 12px;
    border-radius: var(--radius);
    color: var(--fg-muted);
    font-weight: 500;
    text-align: left;
    transition: background 0.12s var(--ease), color 0.12s var(--ease);
  }
  button:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--fg);
  }
  button.selected {
    background: var(--accent-soft);
    color: var(--fg);
  }
  button:disabled {
    opacity: 0.4;
  }
  .horizontal button.selected {
    box-shadow: inset 0 -2px 0 var(--accent);
    border-radius: var(--radius) var(--radius) 0 0;
  }
</style>

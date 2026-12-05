<script lang="ts">
  /* Radio group of engine cards with roving focus (arrow keys). */
  import type { Engine } from "../api/types";
  import { ENGINES } from "./form";
  import EngineIcon from "./EngineIcon.svelte";

  let { value, onchange }: { value: Engine; onchange: (engine: Engine) => void } = $props();

  const ORDER: Engine[] = ["mysql", "mariadb", "postgres", "sqlite", "redis"];
  const cards = ORDER.map((id) => ({ id, label: ENGINES.find((e) => e.id === id)!.label }));
  let group: HTMLElement;

  function onKey(e: KeyboardEvent) {
    const step = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const at = ORDER.indexOf(value);
    const next = ORDER[(at + step + ORDER.length) % ORDER.length];
    onchange(next);
    group.querySelector<HTMLElement>(`[data-engine-card="${next}"]`)?.focus();
  }
</script>

<!-- svelte-ignore a11y_interactive_supports_focus -->
<div class="cards" role="radiogroup" aria-label="Database engine" bind:this={group} onkeydown={onKey}>
  {#each cards as c (c.id)}
    <button
      type="button"
      role="radio"
      class="card"
      data-engine-card={c.id}
      aria-checked={value === c.id}
      tabindex={value === c.id ? 0 : -1}
      class:selected={value === c.id}
      onclick={() => onchange(c.id)}
    >
      <EngineIcon engine={c.id} size={36} />
      <span>{c.label}</span>
    </button>
  {/each}
</div>

<style>
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(120px, 1fr));
    gap: 12px;
  }
  .card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 18px 8px 14px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    background: var(--bg-hover);
    color: var(--fg);
    font-size: var(--fs-base);
    font-weight: 500;
    cursor: pointer;
    transition: background 0.12s var(--ease), border-color 0.12s var(--ease);
  }
  .card:hover {
    border-color: var(--fg-subtle);
  }
  .card.selected {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 14%, transparent);
    box-shadow: 0 0 0 1px var(--accent);
  }
  .card:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
</style>

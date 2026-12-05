<script lang="ts">
  import { ChevronDown } from "lucide-svelte";

  type Option = { value: string; label: string };
  let {
    value = $bindable(""),
    options,
    label,
    id,
    onchange,
    disabled = false,
  }: { value?: string; options: Option[]; label?: string; id?: string; onchange?: (value: string) => void; disabled?: boolean } = $props();

  const uid = $props.id();
  const fieldId = $derived(id ?? uid);
</script>

<div class="field">
  {#if label}<label for={fieldId}>{label}</label>{/if}
  <div class="control">
    <select id={fieldId} bind:value {disabled} onchange={() => onchange?.(value)}>
      {#each options as o (o.value)}
        <option value={o.value}>{o.label}</option>
      {/each}
    </select>
    <ChevronDown size={14} />
  </div>
</div>

<style>
  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }
  label {
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--fg-muted);
  }
  .control {
    position: relative;
    display: flex;
    align-items: center;
    color: var(--fg-muted);
  }
  select {
    appearance: none;
    width: 100%;
    height: var(--control-height);
    padding: 0 28px 0 10px;
    background: var(--bg-sunken);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    color: var(--fg);
    font-size: var(--fs-base);
  }
  select:focus-visible {
    border-color: var(--accent);
  }
  select:disabled {
    opacity: 0.55;
  }
  .control :global(svg) {
    position: absolute;
    right: 9px;
    pointer-events: none;
  }
</style>

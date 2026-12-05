<script lang="ts">
  import { Check } from "lucide-svelte";
  import { COLOR_PRESETS } from "./colors";

  // Preset swatches (incl. a clear "Production red") plus a free #rrggbb field. null = no color.
  let { value = $bindable<string | null>(null), label = "Color" }: { value?: string | null; label?: string } = $props();

  let custom = $state(value && !COLOR_PRESETS.some((p) => p.hex === value) ? value : "");

  function pick(hex: string | null) {
    value = hex;
    custom = "";
  }

  function onCustom() {
    const v = custom.trim();
    if (/^#[0-9a-fA-F]{6}$/.test(v)) value = v.toLowerCase();
    else if (v === "") value = null;
  }

  function onKey(e: KeyboardEvent) {
    const radios = [...(e.currentTarget as HTMLElement).querySelectorAll<HTMLElement>('[role="radio"]')];
    const at = radios.indexOf(document.activeElement as HTMLElement);
    const step = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
    if (!step || at < 0) return;
    e.preventDefault();
    const target = radios[(at + step + radios.length) % radios.length];
    target.focus();
    target.click();
  }
</script>

<div class="picker">
  <span class="label" id="swatch-label">{label}</span>
  <div class="swatches" role="radiogroup" aria-labelledby="swatch-label" tabindex="-1" onkeydown={onKey}>
    <button
      type="button"
      role="radio"
      aria-checked={value === null}
      aria-label="No color"
      tabindex={value === null ? 0 : -1}
      class="swatch none"
      onclick={() => pick(null)}
    ></button>
    {#each COLOR_PRESETS as p (p.hex)}
      <button
        type="button"
        role="radio"
        aria-checked={value === p.hex}
        aria-label={p.name}
        title={p.name}
        tabindex={value === p.hex ? 0 : -1}
        class="swatch"
        style:--swatch={p.hex}
        onclick={() => pick(p.hex)}
      >
        {#if value === p.hex}<Check size={13} strokeWidth={3} />{/if}
      </button>
    {/each}
  </div>
  <div class="custom">
    <span class="preview" style:--swatch={value ?? "transparent"}></span>
    <input
      autocorrect="off"
      autocapitalize="off"
      spellcheck="false"
      type="text"
      class="mono"
      placeholder="#rrggbb"
      aria-label="Custom color hex"
      maxlength="7"
      bind:value={custom}
      oninput={onCustom}
    />
  </div>
</div>

<style>
  .picker {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .label {
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--fg-muted);
  }
  .swatches {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .swatch {
    width: 24px;
    height: 24px;
    border-radius: 50%;
    background: var(--swatch);
    color: #fff;
    display: grid;
    place-items: center;
    box-shadow: inset 0 0 0 1px rgb(0 0 0 / 0.18);
    transition: transform 0.12s var(--ease);
  }
  .swatch:hover {
    transform: scale(1.12);
  }
  .swatch[aria-checked="true"] {
    box-shadow: 0 0 0 2px var(--bg-elevated), 0 0 0 4px var(--swatch);
  }
  .swatch.none {
    background: repeating-linear-gradient(135deg, var(--border-strong) 0 2px, transparent 2px 5px);
    box-shadow: inset 0 0 0 1px var(--border-strong);
  }
  .swatch.none[aria-checked="true"] {
    box-shadow: 0 0 0 2px var(--bg-elevated), 0 0 0 4px var(--fg-muted);
  }
  .custom {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .preview {
    width: 16px;
    height: 16px;
    border-radius: 4px;
    background: var(--swatch);
    box-shadow: inset 0 0 0 1px var(--border-strong);
  }
  input {
    width: 92px;
    height: 26px;
    padding: 0 8px;
    background: var(--bg-sunken);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    font-size: var(--fs-sm);
    text-transform: lowercase;
  }
  input:focus-visible {
    border-color: var(--accent);
  }
</style>

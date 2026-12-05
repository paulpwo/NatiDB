<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLInputAttributes } from "svelte/elements";

  type Props = Omit<HTMLInputAttributes, "value"> & {
    value?: string | number | null;
    oninput?: (e: Event) => void;
    label?: string;
    hint?: string;
    error?: string;
    trailing?: Snippet;
    leading?: Snippet;
    el?: HTMLInputElement | null;
  };
  let { value = $bindable(""), label, hint, error, trailing, leading, el = $bindable(null), id, class: cls = "", ...rest }: Props = $props();

  // type="number" yields a number (null when empty); everything else stays a string.
  function onInput(e: Event & { currentTarget: HTMLInputElement }) {
    const raw = e.currentTarget.value;
    value = rest.type === "number" ? (raw === "" ? null : Number(raw)) : raw;
    (rest.oninput as ((e: Event) => void) | undefined)?.(e);
  }

  const uid = $props.id();
  const fieldId = $derived(id ?? uid);
</script>

<div class="field {cls}">
  {#if label}<label for={fieldId}>{label}</label>{/if}
  <div class="control" class:invalid={!!error}>
    {#if leading}<span class="affix">{@render leading()}</span>{/if}
    <!-- Fields hold hosts, users, paths and SQL: no macOS spelling correction or capitalization. -->
    <input
      autocorrect="off"
      autocapitalize="off"
      spellcheck="false"
      id={fieldId}
      bind:this={el}
      value={value ?? ""}
      aria-invalid={error ? "true" : undefined}
      aria-describedby={error ? fieldId + "-msg" : hint ? fieldId + "-msg" : undefined}
      {...rest}
      oninput={onInput}
    />
    {#if trailing}<span class="affix">{@render trailing()}</span>{/if}
  </div>
  {#if error}
    <p class="msg error" id="{fieldId}-msg">{error}</p>
  {:else if hint}
    <p class="msg" id="{fieldId}-msg">{hint}</p>
  {/if}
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
    display: flex;
    align-items: center;
    height: var(--control-height);
    background: var(--bg-sunken);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    transition: border-color 0.12s var(--ease), box-shadow 0.12s var(--ease);
  }
  .control:hover {
    border-color: color-mix(in srgb, var(--border-strong) 60%, var(--fg-subtle));
  }
  .control:focus-within {
    border-color: var(--accent);
    box-shadow: var(--focus-ring);
  }
  .control.invalid {
    border-color: var(--danger);
  }
  input {
    flex: 1;
    min-width: 0;
    height: 100%;
    padding: 0 10px;
    background: none;
    border: 0;
    outline: none;
    box-shadow: none;
    color: var(--fg);
    font-size: var(--fs-base);
  }
  input::placeholder {
    color: var(--fg-subtle);
  }
  input:disabled {
    opacity: 0.55;
  }
  .affix {
    display: inline-flex;
    align-items: center;
    padding: 0 4px;
    color: var(--fg-muted);
  }
  .msg {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--fg-muted);
  }
  .msg.error {
    color: var(--danger);
  }
</style>

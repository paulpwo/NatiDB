<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";

  type Props = HTMLButtonAttributes & {
    variant?: "default" | "primary" | "ghost" | "danger";
    size?: "sm" | "md";
    children: Snippet;
  };
  let { variant = "default", size = "md", type = "button", children, ...rest }: Props = $props();
</script>

<button {type} class="btn {variant} {size}" {...rest}>{@render children()}</button>

<style>
  .btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: var(--control-height);
    padding: 0 12px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--bg-hover);
    color: var(--fg);
    font-size: var(--fs-base);
    font-weight: 500;
    white-space: nowrap;
    transition: background 0.12s var(--ease), border-color 0.12s var(--ease);
  }
  .btn.sm {
    height: 24px;
    padding: 0 8px;
    font-size: var(--fs-sm);
  }
  .btn:hover:not(:disabled) {
    background: var(--bg-active);
  }
  .btn:active:not(:disabled) {
    transform: translateY(0.5px);
  }
  .btn:disabled {
    opacity: 0.5;
  }
  .primary {
    background: var(--accent);
    border-color: transparent;
    color: var(--accent-fg);
  }
  .primary:hover:not(:disabled) {
    background: color-mix(in srgb, var(--accent) 86%, var(--fg));
  }
  .ghost {
    background: transparent;
    border-color: transparent;
    color: var(--fg-muted);
  }
  .ghost:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .danger {
    background: var(--danger);
    border-color: transparent;
    color: var(--accent-fg);
  }
  .danger:hover:not(:disabled) {
    background: color-mix(in srgb, var(--danger) 86%, var(--fg));
  }
</style>

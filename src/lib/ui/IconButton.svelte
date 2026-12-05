<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";
  import Tooltip from "./Tooltip.svelte";

  type Props = HTMLButtonAttributes & {
    label: string;
    size?: "sm" | "md";
    active?: boolean;
    /** Why the button is disabled; shown in the tooltip next to the label and read by screen readers. */
    disabledReason?: string;
    placement?: "bottom" | "top" | "right";
    children: Snippet;
  };
  let { label, size = "md", active = false, disabledReason, placement = "bottom", type = "button", children, ...rest }: Props = $props();
  const reasonId = $props.id();
  const reasonShown = $derived(!!rest.disabled && !!disabledReason);
  const tip = $derived(rest.disabled && disabledReason ? `${label}: ${disabledReason}` : label);
</script>

<Tooltip text={tip} {placement}>
  <button
    {type}
    class="icon-btn {size}"
    class:active
    aria-label={label}
    aria-describedby={reasonShown ? reasonId : undefined}
    {...rest}
  >{@render children()}</button>
  {#if reasonShown}<span class="sr" id={reasonId}>{disabledReason}</span>{/if}
</Tooltip>

<style>
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .icon-btn {
    display: inline-grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: var(--radius);
    color: var(--fg-muted);
    transition: background 0.12s var(--ease), color 0.12s var(--ease);
  }
  .icon-btn.sm {
    width: 22px;
    height: 22px;
    border-radius: var(--radius-sm);
  }
  .icon-btn:hover:not(:disabled),
  .icon-btn.active {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .icon-btn:disabled {
    opacity: 0.45;
  }
</style>

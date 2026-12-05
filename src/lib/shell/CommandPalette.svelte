<script lang="ts">
  import { tick } from "svelte";
  import { Search } from "lucide-svelte";
  import { applyTheme } from "../theme/apply";
  import { theme } from "../theme/theme.svelte";
  import { rootActions, themeActions, type Action } from "./actions";
  import { palette } from "./palette.svelte";

  let query = $state("");
  let index = $state(0);
  let input = $state<HTMLInputElement>();
  let previous: HTMLElement | null = null;
  let chosen = false;

  const actions = $derived<Action[]>(palette.open ? (palette.mode === "themes" ? themeActions() : rootActions()) : []);
  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return q ? actions.filter((a) => a.label.toLowerCase().includes(q) || a.hint?.toLowerCase().includes(q)) : actions;
  });

  $effect(() => {
    if (palette.open) {
      previous = document.activeElement as HTMLElement | null;
      query = "";
      chosen = false;
      index = palette.mode === "themes" ? Math.max(0, actions.findIndex((a) => a.previewThemeId === theme.active.id)) : 0;
      tick().then(() => input?.focus());
    }
  });

  // Highlighting a theme previews it live; closing without choosing restores the real one.
  $effect(() => {
    if (!palette.open || palette.mode !== "themes") return;
    const id = filtered[index]?.previewThemeId;
    const t = id ? theme.all.find((x) => x.id === id) : undefined;
    applyTheme(t ?? theme.active);
  });

  function close() {
    palette.close();
    if (!chosen) applyTheme(theme.active);
    previous?.focus?.();
  }

  async function run(a: Action | undefined) {
    if (!a) return;
    chosen = true;
    const stayOpen = a.id === "switch-theme";
    if (!stayOpen) palette.close();
    await a.run();
    if (!stayOpen) previous?.focus?.();
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "ArrowDown") index = filtered.length ? (index + 1) % filtered.length : 0;
    else if (e.key === "ArrowUp") index = filtered.length ? (index - 1 + filtered.length) % filtered.length : 0;
    else if (e.key === "Enter") run(filtered[index]);
    else if (e.key === "Escape") close();
    else if (e.key === "Tab") {}
    else return;
    e.preventDefault();
    tick().then(() => document.querySelector('[data-active="true"]')?.scrollIntoView({ block: "nearest" }));
  }
</script>

{#if palette.open}
  <div class="scrim" role="presentation" onpointerdown={(e) => e.target === e.currentTarget && close()}>
    <div class="palette" role="dialog" aria-modal="true" aria-label="Command palette">
      <div class="search">
        <Search size={15} />
        <input
          autocorrect="off"
          autocapitalize="off"
          spellcheck="false"
          bind:this={input}
          bind:value={query}
          oninput={() => (index = 0)}
          onkeydown={onKey}
          role="combobox"
          aria-expanded="true"
          aria-controls="palette-list"
          aria-activedescendant={filtered[index] ? "pal-" + filtered[index].id : undefined}
          placeholder={palette.mode === "themes" ? "Choose a theme" : "Type a command"}
          aria-label="Command"
        />
      </div>
      <ul id="palette-list" role="listbox">
        {#each filtered as a, i (a.id)}
          <li
            id="pal-{a.id}"
            role="option"
            aria-selected={i === index}
            data-active={i === index}
            onpointermove={() => (index = i)}
            onclick={() => run(a)}
            onkeydown={() => {}}
          >
            <span class="ico">{#if a.icon}<a.icon size={15} />{/if}</span>
            <span class="label">{a.label}</span>
            {#if a.hint}<span class="hint">{a.hint}</span>{/if}
            {#if a.shortcut}<kbd>{a.shortcut}</kbd>{/if}
          </li>
        {:else}
          <li class="none" role="presentation">No matching commands</li>
        {/each}
      </ul>
    </div>
  </div>
{/if}

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 55;
    display: flex;
    justify-content: center;
    align-items: flex-start;
    padding-top: 14vh;
    background: color-mix(in srgb, var(--bg-sunken) 45%, transparent);
  }
  .palette {
    width: min(560px, calc(100vw - 32px));
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-lg);
    overflow: hidden;
    animation: rise 0.14s var(--ease);
  }
  .search {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 14px;
    height: 46px;
    border-bottom: 1px solid var(--border);
    color: var(--fg-muted);
  }
  input {
    flex: 1;
    background: none;
    border: 0;
    outline: none;
    box-shadow: none;
    font-size: var(--fs-md);
    color: var(--fg);
  }
  input::placeholder {
    color: var(--fg-subtle);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 6px;
    max-height: 340px;
    overflow: auto;
  }
  li {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 34px;
    padding: 0 10px;
    border-radius: var(--radius);
    cursor: default;
  }
  li[aria-selected="true"] {
    background: var(--accent-soft);
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .ico {
    display: inline-grid;
    width: 16px;
    color: var(--fg-muted);
  }
  .label {
    font-weight: 500;
  }
  .hint {
    margin-left: auto;
    color: var(--fg-muted);
    font-size: var(--fs-sm);
  }
  kbd {
    margin-left: auto;
    padding: 1px 6px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    font-family: var(--font-ui);
    font-size: var(--fs-xs);
    color: var(--fg-muted);
  }
  .none {
    color: var(--fg-muted);
    justify-content: center;
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .palette {
      animation: none;
    }
  }
</style>

<script lang="ts">
  /*
   * Settings screen (S15): a modal sheet with a section list, a search box and the settings of
   * the chosen section. Every control writes through the settings store, which validates,
   * persists and applies the change live. Mounted once by the app shell; opened through
   * `settingsScreen`.
   */
  import { getVersion } from "@tauri-apps/api/app";
  import { RotateCcw, Search } from "lucide-svelte";
  import { openExternal } from "../menu/external";
  import { theme } from "../theme";
  import { DEFAULT_THEME_ID } from "../theme/builtin";
  import { Button, Dialog, Select, toast } from "../ui";
  import { confirmAsk } from "../ui/confirm.svelte";
  import { SECTIONS, ROWS, filterRows, type RowDef, type SectionId, type SettingKey, type ValueDef } from "./schema";
  import { settingsScreen } from "./screenState.svelte";
  import { settings } from "./settings.svelte";
  import AiControls from "./AiControls.svelte";
  import { aiKeys } from "./aiKeys.svelte";

  const REPO_URL = "https://github.com/paulpwo/NatiDB";
  const LICENSE_URL = "https://github.com/paulpwo/NatiDB/blob/main/LICENSE";

  let section = $state<SectionId>("appearance");
  // A caller can ask for a section when opening the screen (Ask AI links to "ai").
  $effect(() => {
    const wanted = settingsScreen.requested;
    if (wanted) {
      section = wanted;
      settingsScreen.requested = null;
    }
  });
  let query = $state("");
  let version = $state("");

  const searching = $derived(query.trim() !== "");
  /** Rows that do not apply to the current choices stay hidden: base URL, and the voice key unless Groq. */
  const applies = (r: RowDef) =>
    (r.key !== "aiBaseUrl" || settings.values.aiProvider === "compatible") && (r.key !== "aiVoiceKey" || (settings.values.aiTranscription !== "off" && settings.values.aiTranscription !== settings.values.aiProvider));
  /** The voice key row names the service it stores the key for. */
  const labelOf = (r: RowDef) =>
    r.kind === "aiVoiceKey" ? `${settings.values.aiTranscription === "groq" ? "Groq" : "OpenAI"} API key (voice notes)` : r.label;
  const visible = $derived<RowDef[]>((searching ? filterRows(query) : ROWS.filter((r) => r.section === section)).filter(applies));
  /** Search results are grouped under their section names. */
  const groups = $derived(
    SECTIONS.map((s) => ({ ...s, rows: visible.filter((r) => r.section === s.id) })).filter((g) => g.rows.length > 0),
  );
  const sectionLabel = $derived(SECTIONS.find((s) => s.id === section)?.label ?? "");

  $effect(() => {
    if (!settingsScreen.isOpen) return;
    query = "";
    void aiKeys.refresh();
    getVersion().then(
      (v) => (version = v),
      () => (version = "unknown"),
    );
  });

  const valueOf = <K extends SettingKey>(key: K) => settings.values[key];

  function onNumber(def: ValueDef, e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const stored = settings.set(def.key, input.value);
    // Show what was kept, so a clamped entry visibly snaps.
    input.value = String(stored);
  }

  function onSlider(def: ValueDef, e: Event) {
    settings.set(def.key, (e.currentTarget as HTMLInputElement).value);
  }

  async function resetScope(scope?: SectionId) {
    const what = scope ? `the ${SECTIONS.find((s) => s.id === scope)!.label} settings` : "all settings";
    const ok = await confirmAsk({
      title: scope ? "Reset section" : "Reset all settings",
      message: `Reset ${what} to their defaults?`,
      confirmLabel: "Reset",
      danger: true,
    });
    if (!ok) return;
    settings.reset(scope);
    if (!scope || scope === "ai") void aiKeys.refresh();
    if (!scope || scope === "appearance") {
      theme.select(DEFAULT_THEME_ID);
      theme.setFollowSystem(false);
    }
  }

  /** Opens the link in the default browser; if that is not possible, copies it instead. */
  async function openLink(url: string, e: Event) {
    e.preventDefault();
    if (await openExternal(url)) return;
    try {
      await navigator.clipboard.writeText(url);
      toast.push("info", "Link copied to the clipboard.");
    } catch {
      toast.push("info", url);
    }
  }

  function onSearchKey(e: KeyboardEvent) {
    // First Escape clears the search; the next one closes the dialog.
    if (e.key === "Escape" && query) {
      e.stopPropagation();
      query = "";
    }
  }
</script>

<Dialog open={settingsScreen.isOpen} title="Settings" width={880} onclose={() => settingsScreen.close()}>
  <div class="screen">
    <div class="search">
      <Search size={14} />
      <input
        autocorrect="off"
        autocapitalize="off"
        type="search"
        aria-label="Search settings"
        placeholder="Search settings"
        spellcheck="false"
        autocomplete="off"
        bind:value={query}
        onkeydown={onSearchKey}
      />
    </div>

    <div class="layout">
      <div class="nav" role="tablist" aria-label="Settings sections" aria-orientation="vertical" class:dim={searching}>
        {#each SECTIONS as s (s.id)}
          <button
            type="button"
            role="tab"
            id="settings-tab-{s.id}"
            aria-selected={!searching && section === s.id}
            aria-controls="settings-panel"
            class:active={!searching && section === s.id}
            onclick={() => {
              query = "";
              section = s.id;
            }}>{s.label}</button
          >
        {/each}
      </div>

      <div class="panel" id="settings-panel" role="tabpanel" aria-labelledby={searching ? undefined : "settings-tab-" + section} aria-label={searching ? "Search results" : undefined}>
        {#if !searching && section !== "about"}
          <div class="panel-head">
            <h3>{sectionLabel}</h3>
            <Button variant="ghost" size="sm" onclick={() => resetScope(section)}>
              <RotateCcw size={12} />Reset section
            </Button>
          </div>
        {/if}

        {#each groups as g (g.id)}
          {#if searching}<h3 class="group">{g.label}</h3>{/if}
          {#each g.rows as def (def.key)}
            {#if def.kind === "about"}
              <div class="about">
                <div class="row-title">NatiDB</div>
                <dl>
                  <dt>Version</dt>
                  <dd>{version}</dd>
                  <dt>Developer</dt>
                  <dd>Paul Osinga</dd>
                  <dt>Source code</dt>
                  <dd><a href={REPO_URL} onclick={(e) => openLink(REPO_URL, e)}>{REPO_URL}</a></dd>
                  <dt>License</dt>
                  <dd>MIT · <a href={LICENSE_URL} onclick={(e) => openLink(LICENSE_URL, e)}>{LICENSE_URL}</a></dd>
                </dl>
                <p class="hint">Clicking a link copies it, so you can open it in your browser.</p>
              </div>
            {:else}
              <div class="row">
                <div class="text">
                  <label for="set-{def.key}">{labelOf(def)}</label>
                  <p id="set-{def.key}-desc">{def.description}</p>
                </div>
                <div class="control">
                  {#if def.kind === "theme"}
                    <Select
                      id="set-theme"
                      value={theme.followSystem ? theme.active.id : theme.preferredId}
                      options={theme.all.map((t) => ({ value: t.id, label: t.name }))}
                      disabled={theme.followSystem}
                      onchange={(v) => theme.select(v)}
                    />
                  {:else if def.kind === "followSystem"}
                    <input
                      id="set-followSystem"
                      type="checkbox"
                      role="switch"
                      aria-describedby="set-followSystem-desc"
                      checked={theme.followSystem}
                      onchange={(e) => theme.setFollowSystem(e.currentTarget.checked)}
                    />
                  {:else if def.kind === "number"}
                    {#if def.slider}
                      <input
                        type="range"
                        aria-label="{def.label} slider"
                        min={def.min}
                        max={def.max}
                        step={def.step}
                        value={valueOf(def.key) as number}
                        oninput={(e) => onSlider(def, e)}
                      />
                    {/if}
                    <span class="num">
                      <input
                        id="set-{def.key}"
                        type="number"
                        aria-describedby="set-{def.key}-desc"
                        min={def.min}
                        max={def.max}
                        step={def.step}
                        value={valueOf(def.key) as number}
                        onchange={(e) => onNumber(def, e)}
                      />
                      {#if def.unit}<span class="unit">{def.unit}</span>{/if}
                    </span>
                  {:else if def.kind === "boolean"}
                    <input
                      id="set-{def.key}"
                      type="checkbox"
                      role="switch"
                      aria-describedby="set-{def.key}-desc"
                      checked={valueOf(def.key) as boolean}
                      onchange={(e) => settings.set(def.key, e.currentTarget.checked)}
                    />
                  {:else if def.kind === "aiKey" || def.kind === "aiVoiceKey" || def.kind === "aiTest" || def.kind === "text" || def.kind === "list"}
                    <AiControls {def} />
                  {:else if def.kind === "choice"}
                    <Select
                      id="set-{def.key}"
                      value={String(valueOf(def.key))}
                      options={def.options}
                      onchange={(v) => settings.set(def.key, v)}
                    />
                  {/if}
                </div>
              </div>
            {/if}
          {/each}
        {/each}

        {#if groups.length === 0}
          <p class="empty">No settings match "{query.trim()}".</p>
        {/if}
      </div>
    </div>
  </div>

  {#snippet footer()}
    <Button variant="ghost" onclick={() => resetScope()}><RotateCcw size={13} />Reset all to defaults</Button>
    <span class="spacer"></span>
    <Button variant="primary" onclick={() => settingsScreen.close()}>Done</Button>
  {/snippet}
</Dialog>

<style>
  .screen {
    display: flex;
    flex-direction: column;
    gap: 14px;
    height: min(560px, 68vh);
    min-height: 0;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 8px;
    height: var(--control-height);
    padding: 0 10px;
    background: var(--bg-sunken);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    color: var(--fg-muted);
  }
  .search:focus-within {
    border-color: var(--accent);
    box-shadow: var(--focus-ring);
  }
  .search input {
    flex: 1;
    min-width: 0;
    background: none;
    border: 0;
    outline: none;
    box-shadow: none;
    color: var(--fg);
    font-size: var(--fs-base);
  }
  .layout {
    display: grid;
    grid-template-columns: 168px minmax(0, 1fr);
    gap: 18px;
    flex: 1;
    min-height: 0;
  }
  .nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .nav.dim {
    opacity: 0.55;
  }
  .nav button {
    text-align: left;
    height: var(--control-height);
    padding: 0 12px;
    border-radius: var(--radius);
    color: var(--fg-muted);
    font-size: var(--fs-base);
    font-weight: 500;
  }
  .nav button:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .nav button.active {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .panel {
    min-height: 0;
    overflow: auto;
    padding-right: 6px;
  }
  .panel-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 4px;
  }
  h3 {
    margin: 0;
    font-size: var(--fs-lg);
    font-weight: 600;
    letter-spacing: -0.005em;
  }
  h3.group {
    margin: 14px 0 2px;
    font-size: var(--fs-sm);
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--fg-subtle);
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
    padding: 12px 0;
    border-bottom: 1px solid var(--border);
  }
  .text {
    min-width: 0;
  }
  .row label {
    font-size: var(--fs-base);
    font-weight: 500;
    color: var(--fg);
  }
  .row p {
    margin: 2px 0 0;
    font-size: var(--fs-sm);
    color: var(--fg-muted);
    line-height: 1.45;
  }
  .control {
    display: flex;
    align-items: center;
    gap: 12px;
    flex: none;
    min-width: 200px;
    justify-content: flex-end;
  }
  .control :global(.field) {
    width: 230px;
  }
  .num {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  input[type="number"] {
    width: 84px;
    height: var(--control-height);
    padding: 0 8px;
    background: var(--bg-sunken);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    color: var(--fg);
    font-family: var(--font-mono);
    font-size: var(--fs-base);
    user-select: text;
  }
  input[type="number"]:focus-visible {
    border-color: var(--accent);
  }
  .unit {
    width: 30px;
    font-size: var(--fs-xs);
    color: var(--fg-subtle);
  }
  input[type="range"] {
    width: 130px;
    accent-color: var(--accent);
  }
  input[role="switch"] {
    appearance: none;
    position: relative;
    width: 34px;
    height: 20px;
    margin: 0;
    border-radius: 999px;
    background: var(--border-strong);
    transition: background 0.14s var(--ease);
  }
  input[role="switch"]::after {
    content: "";
    position: absolute;
    top: 3px;
    left: 3px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--bg-elevated);
    box-shadow: var(--shadow-sm);
    transition: transform 0.14s var(--ease);
  }
  input[role="switch"]:checked {
    background: var(--accent);
  }
  input[role="switch"]:checked::after {
    transform: translateX(14px);
    background: var(--accent-fg);
  }
  input[role="switch"]:disabled {
    opacity: 0.5;
  }
  .about {
    padding: 14px 0;
  }
  .row-title {
    font-size: var(--fs-xl);
    font-weight: 700;
    letter-spacing: -0.01em;
  }
  dl {
    display: grid;
    grid-template-columns: 110px minmax(0, 1fr);
    gap: 10px 12px;
    margin: 14px 0 0;
    font-size: var(--fs-base);
  }
  dt {
    color: var(--fg-muted);
  }
  dd {
    margin: 0;
    overflow-wrap: anywhere;
    user-select: text;
  }
  a {
    color: var(--accent);
    text-decoration: none;
  }
  a:hover {
    text-decoration: underline;
  }
  .hint,
  .empty {
    font-size: var(--fs-sm);
    color: var(--fg-muted);
  }
  .empty {
    padding: 24px 0;
    text-align: center;
  }
  .spacer {
    flex: 1;
  }
</style>

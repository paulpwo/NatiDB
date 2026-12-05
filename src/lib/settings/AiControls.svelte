<script lang="ts">
  /*
   * Controls of the "AI" settings rows that need more than a plain choice or switch (S5, S6, S7):
   * API key, base URL, model, key test and the per-connection sample switches. Keys go straight
   * to the keychain through aiKeys; the typed value is cleared right after saving.
   */
  import { RefreshCw } from "lucide-svelte";
  import { untrack } from "svelte";
  import { aiListModels, aiTest } from "../api/ai";
  import type { AiConfig, AiKeyName, AiProvider } from "../api/types";
  import { sessions } from "../state/sessions.svelte";
  import { Button, Input, Select, toast } from "../ui";
  import { aiKeys } from "./aiKeys.svelte";
  import { isHttpUrl, type RowDef } from "./schema";
  import { settings } from "./settings.svelte";

  let { def }: { def: RowDef } = $props();

  const ANTHROPIC_DEFAULT = "claude-opus-5-5";
  const ANTHROPIC_SUGGESTED = [
    { value: "claude-opus-5-5", label: "claude-opus-5-5" },
    { value: "claude-sonnet-5-5", label: "claude-sonnet-5-5 (cheaper)" },
    { value: "claude-haiku-5-5", label: "claude-haiku-5-5 (cheapest)" },
  ];

  const provider = $derived(settings.values.aiProvider as AiProvider);
    const keyName = $derived<AiKeyName>(def.kind === "aiVoiceKey" ? (settings.values.aiTranscription as AiKeyName) : provider);
  const hasKey = $derived(aiKeys.presence[keyName]);
  // An OpenAI-compatible endpoint (Ollama) needs no key, so its calls are never gated on one.
  const canCall = $derived(hasKey || provider === "compatible");
  // Redis has no tables to sample, so only SQL connections get a switch.
  const sqlConnections = $derived(sessions.connections.filter((c) => c.engine !== "redis"));

  // --- key rows -----------------------------------------------------------------------------
  let keyDraft = $state("");
  let saving = $state(false);

  async function saveKey() {
    const value = keyDraft.trim();
    if (!value || saving) return;
    saving = true;
    try {
      await aiKeys.save(keyName, value);
      toast.success("Key saved in the Keychain.");
    } catch (e) {
      toast.error((e as { message?: string })?.message ?? "Could not save the key.");
    } finally {
      keyDraft = "";
      saving = false;
    }
  }

  async function removeKey() {
    try {
      await aiKeys.save(keyName, null);
      toast.info("Key removed.");
    } catch (e) {
      toast.error((e as { message?: string })?.message ?? "Could not remove the key.");
    }
  }

  // --- base URL -----------------------------------------------------------------------------
  let urlDraft = $state(settings.values.aiBaseUrl);
  const urlError = $derived(urlDraft.trim() !== "" && !isHttpUrl(urlDraft.trim()) ? "Enter an http:// or https:// URL." : "");
  $effect(() => {
    urlDraft = settings.values.aiBaseUrl;
  });
  function onUrl() {
    if (!urlError) settings.set("aiBaseUrl", urlDraft);
  }

  // --- model --------------------------------------------------------------------------------
  const config = $derived<AiConfig>({
    provider,
    model: settings.values.aiModel,
    baseUrl: provider === "compatible" ? settings.values.aiBaseUrl || null : null,
  });
  let listed = $state<string[]>([]);
  let loading = $state(false);

  async function loadModels() {
    if (loading || !canCall || (provider === "compatible" && !settings.values.aiBaseUrl)) return;
    loading = true;
    try {
      listed = await aiListModels({ ...config, model: "" });
    } catch (e) {
      listed = [];
      toast.error((e as { message?: string })?.message ?? "Could not load the model list.");
    } finally {
      loading = false;
    }
  }

  // Reload when the provider, endpoint or key presence changes.
  $effect(() => {
    if (def.key !== "aiModel") return;
    void [provider, settings.values.aiBaseUrl, canCall];
    untrack(() => {
      listed = [];
      void loadModels();
    });
  });

  const modelOptions = $derived.by(() => {
    const opts = [{ value: "", label: provider === "anthropic" ? `Default (${ANTHROPIC_DEFAULT})` : "Provider default" }];
    const seen = new Set<string>([""]);
    const add = (o: { value: string; label: string }) => {
      if (!seen.has(o.value)) {
        seen.add(o.value);
        opts.push(o);
      }
    };
    if (provider === "anthropic") ANTHROPIC_SUGGESTED.forEach(add);
    listed.forEach((m) => add({ value: m, label: m }));
    const current = settings.values.aiModel;
    if (current) add({ value: current, label: current });
    return opts;
  });

  // --- test ---------------------------------------------------------------------------------
  let testing = $state(false);
  let result = $state<{ ok: boolean; message: string } | null>(null);
  $effect(() => {
    void [provider, settings.values.aiModel, settings.values.aiBaseUrl];
    untrack(() => (result = null));
  });

  async function runTest() {
    testing = true;
    result = null;
    try {
      result = await aiTest(config);
    } catch (e) {
      result = { ok: false, message: (e as { message?: string })?.message ?? "Test failed." };
    } finally {
      testing = false;
    }
  }

  // --- sample values ------------------------------------------------------------------------
  function toggleSample(id: string, on: boolean) {
    const rest = settings.values.aiSampleConnections.filter((x) => x !== id);
    settings.set("aiSampleConnections", on ? [...rest, id] : rest);
  }
</script>

{#if def.kind === "aiKey" || def.kind === "aiVoiceKey"}
  <div class="stack">
    <div class="line">
      <Input
        id="set-{def.key}"
        type="password"
        autocomplete="off"
        placeholder={hasKey ? "Replace the saved key" : "Paste your API key"}
        bind:value={keyDraft}
        onkeydown={(e) => e.key === "Enter" && saveKey()}
      />
      <Button variant="primary" disabled={!keyDraft.trim() || saving} onclick={saveKey}>Save</Button>
      <Button variant="ghost" disabled={!hasKey} onclick={removeKey}>Remove</Button>
    </div>
    {#if hasKey}<span class="status ok">Saved in Keychain</span>{/if}
  </div>
{:else if def.key === "aiBaseUrl"}
  <Input id="set-aiBaseUrl" type="text" placeholder="https://host/v1" bind:value={urlDraft} error={urlError} oninput={onUrl} />
{:else if def.key === "aiModel"}
  <div class="stack">
    <div class="line">
      <Select
        id="set-aiModel-list"
        label="Model list"
        value={settings.values.aiModel}
        options={modelOptions}
        onchange={(v) => settings.set("aiModel", v)}
      />
      <Button variant="ghost" disabled={!canCall || loading} onclick={loadModels} aria-label="Refresh models">
        <RefreshCw size={13} />{loading ? "Loading…" : "Refresh"}
      </Button>
    </div>
    <Input
      id="set-aiModel"
      type="text"
      placeholder="Or type a model id"
      value={settings.values.aiModel}
      oninput={(e) => settings.set("aiModel", (e.currentTarget as HTMLInputElement).value)}
    />
  </div>
{:else if def.kind === "aiTest"}
  <div class="stack">
    <Button disabled={testing || !canCall} onclick={runTest}>{testing ? "Testing…" : "Test key"}</Button>
    {#if result}<span class="status" class:ok={result.ok} class:bad={!result.ok} role="status">{result.ok ? "OK" : "Error"}: {result.message}</span>{/if}
  </div>
{:else if def.key === "aiSampleConnections"}
  <div class="samples">
    {#each sqlConnections as c (c.id)}
      <label class="sample">
        <span class="dot" style:background={c.color ?? "var(--fg-subtle)"}></span>
        <span class="name">{c.name}</span>
        <input
          type="checkbox"
          role="switch"
          aria-label="Share sample values from {c.name}"
          checked={settings.values.aiSampleConnections.includes(c.id)}
          onchange={(e) => toggleSample(c.id, e.currentTarget.checked)}
        />
      </label>
    {:else}
      <span class="status">No SQL connections yet.</span>
    {/each}
  </div>
{/if}

<style>
  .stack {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 6px;
  }
  .line {
    display: flex;
    align-items: flex-end;
    gap: 8px;
  }
  .status {
    font-size: var(--fs-sm);
    color: var(--fg-muted);
    max-width: 320px;
    overflow-wrap: anywhere;
    text-align: right;
  }
  .status.ok {
    color: var(--success, var(--accent));
  }
  .status.bad {
    color: var(--danger, var(--fg));
  }
  .samples {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 260px;
  }
  .sample {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: var(--fs-base);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    flex: none;
  }
  .sample input[role="switch"] {
    appearance: none;
    position: relative;
    width: 34px;
    height: 20px;
    margin: 0;
    border-radius: 999px;
    background: var(--border-strong);
  }
  .sample input[role="switch"]::after {
    content: "";
    position: absolute;
    top: 3px;
    left: 3px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--bg-elevated);
    transition: transform 0.14s var(--ease);
  }
  .sample input[role="switch"]:checked {
    background: var(--accent);
  }
  .sample input[role="switch"]:checked::after {
    transform: translateX(14px);
    background: var(--accent-fg);
  }
</style>

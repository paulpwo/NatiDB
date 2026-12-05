<script lang="ts">
  import { LoaderCircle, CircleCheck, CircleAlert, Trash2, Check } from "lucide-svelte";
  import { testConnection, toAppError } from "../api";
  import type { TestResult } from "../api/types";
  import { sessions } from "../state/sessions.svelte";
  import { navigator } from "../navigator/nav-state.svelte";
  import { Button, ColorSwatchPicker, Dialog, Input, Select, confirmAsk, toast } from "../ui";
  import { connectionDialog as dlg } from "./dialog.svelte";
  import { TLS_MODES, buildSecrets, changeEngine, toConfig, validate, type FormErrors, type SshAuthKind } from "./form";
  import { errorHint } from "./errorHint";
  import EnginePicker from "./EnginePicker.svelte";
  import PathField from "./PathField.svelte";
  import SecretInput from "./SecretInput.svelte";

  type StepId = "engine" | "connection" | "security" | "appearance";
  const STEPS: { id: StepId; label: string }[] = [
    { id: "engine", label: "Engine" },
    { id: "connection", label: "Connection" },
    { id: "security", label: "Security" },
    { id: "appearance", label: "Appearance" },
  ];

  let step = $state<StepId>(dlg.editing ? "connection" : "engine");
  let visited = $state<StepId[]>([dlg.editing ? "connection" : "engine"]);
  let showErrors = $state(false);
  let testing = $state(false);
  let saving = $state(false);
  let result = $state<TestResult | { ok: false; message: string; elapsedMs: number; serverVersion: null } | null>(null);

  const d = $derived(dlg.draft);
  const errors = $derived<FormErrors>(showErrors ? validate(d) : {});
  const isSqlite = $derived(d.config.engine === "sqlite");
  const isRedis = $derived(d.config.engine === "redis");
  const stepIndex = $derived(STEPS.findIndex((s) => s.id === step));
  const isLast = $derived(step === "appearance");
  // Editing can jump anywhere and save from any step; a new connection walks through in order.
  const canFinish = $derived(isLast || dlg.editing);
  const hint = $derived(result && !result.ok ? errorHint(d.config.engine, result.message) : null);

  // Opening the dialog starts a fresh run of the stepper.
  $effect(() => {
    if (dlg.open) {
      const start: StepId = dlg.editing ? "connection" : "engine";
      step = start;
      visited = [start];
      showErrors = false;
      result = null;
    }
  });

  const STEP_OF: Record<keyof FormErrors, StepId> = {
    name: "appearance",
    color: "appearance",
    host: "connection",
    port: "connection",
    sqlitePath: "connection",
    redisDb: "connection",
    sshHost: "security",
    sshPort: "security",
    sshUser: "security",
    sshKeyPath: "security",
    tlsCa: "security",
    tlsClientCert: "security",
    tlsClientKey: "security",
  };

  const skipped = (id: StepId) => id === "security" && isSqlite;
  const reachable = (id: StepId) => !skipped(id) && (dlg.editing || visited.includes(id));

  function go(id: StepId) {
    if (!reachable(id)) return;
    step = id;
    showErrors = false;
  }

  /** Steps that hold at least one error, in stepper order. */
  const failingSteps = (found: FormErrors) =>
    STEPS.map((s) => s.id).filter((id) => (Object.keys(found) as (keyof FormErrors)[]).some((k) => STEP_OF[k] === id));

  function next() {
    if (failingSteps(validate(d)).includes(step)) {
      showErrors = true;
      return;
    }
    let i = stepIndex + 1;
    while (i < STEPS.length - 1 && skipped(STEPS[i].id)) i++;
    const to = STEPS[i].id;
    if (!visited.includes(to)) visited = [...visited, to];
    step = to;
    showErrors = false;
  }

  function back() {
    let i = stepIndex - 1;
    while (i > 0 && skipped(STEPS[i].id)) i--;
    if (i >= 0) go(STEPS[i].id);
  }

  /** Validates everything; on failure jumps to the first step with an error. A test does not need a name. */
  function validateAll(forTest = false): boolean {
    const errors = validate(d);
    if (forTest) delete errors.name;
    if (failingSteps(errors).length > 0) showErrors = true;
    const failing = failingSteps(errors);
    if (failing.length === 0) return true;
    if (!visited.includes(failing[0])) visited = [...visited, failing[0]];
    step = failing[0];
    return false;
  }

  const tlsOptions = TLS_MODES.map((m) => ({ value: m.id, label: m.label }));
  const authOptions = [
    { value: "password", label: "Password" },
    { value: "keyFile", label: "Private key file" },
    { value: "agent", label: "SSH agent" },
  ];

  const tlsDisabled = $derived(d.config.tls.mode === "disable");

  async function runTest() {
    if (!validateAll(true)) return;
    testing = true;
    result = null;
    try {
      const config = toConfig(d);
      // The core validates the config it tests; an unnamed draft is tested under a placeholder name.
      result = await testConnection({ ...config, name: config.name || "Connection test" }, buildSecrets(d));
    } catch (e) {
      result = { ok: false, message: toAppError(e).message, elapsedMs: 0, serverVersion: null };
    } finally {
      testing = false;
    }
  }

  async function save() {
    if (!validateAll()) return;
    saving = true;
    try {
      const wasOpen = !!sessions.sessionFor(d.config.id);
      const saved = await sessions.save(toConfig(d), buildSecrets(d));
      dlg.open = false;
      toast.success(wasOpen ? `Saved "${saved.name}". Reconnect to apply the changes.` : `Saved "${saved.name}".`);
    } catch (e) {
      result = { ok: false, message: toAppError(e).message, elapsedMs: 0, serverVersion: null };
    } finally {
      saving = false;
    }
  }

  async function remove() {
    const config = d.config;
    const ok = await confirmAsk({
      title: "Delete connection",
      message: `Delete "${config.name}"? Its saved passwords are removed from the keychain too. Your .sql scripts stay on disk.`,
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return;
    try {
      navigator.forget(config.id);
      await sessions.remove(config.id);
      dlg.open = false;
      toast.success(`Deleted "${config.name}".`);
    } catch (e) {
      toast.error(toAppError(e).message);
    }
  }
</script>

<Dialog bind:open={dlg.open} title={dlg.editing ? "Edit connection" : "New connection"} width={760} initialFocus="[role=radio][aria-checked=true]">
  <form class="layout" onsubmit={(e) => (e.preventDefault(), canFinish ? save() : next())}>
    <nav aria-label="Connection steps">
      <ol class="steps">
        {#each STEPS as s, i (s.id)}
          {@const current = s.id === step}
          {@const done = !current && i < stepIndex && visited.includes(s.id) && !skipped(s.id)}
          <li class="step-item">
            <button
              type="button"
              class="step"
              class:current
              class:done
              aria-current={current ? "step" : undefined}
              disabled={!reachable(s.id)}
              onclick={() => go(s.id)}
            >
              <span class="num" aria-hidden="true">{#if done}<Check size={12} />{:else}{i + 1}{/if}</span>
              <span class="label">{s.label}</span>
            </button>
          </li>
        {/each}
      </ol>
    </nav>

    <div class="panel">
      {#if step === "engine"}
        <p class="note">Which database do you want to connect to?</p>
        <EnginePicker value={d.config.engine} onchange={(v) => changeEngine(d, v)} />
      {:else if step === "connection"}
        <div class="grid">
          {#if isSqlite}
            <div class="span2">
              <PathField label="Database file" bind:value={d.config.sqlitePath} error={errors.sqlitePath} title="Choose a SQLite database" />
            </div>
          {:else}
            <Input label="Host" bind:value={d.config.host} error={errors.host} placeholder="localhost" />
            <Input label="Port" type="number" min="1" max="65535" bind:value={d.config.port} error={errors.port} />
            {#if isRedis}
              <Input label="Database index" type="number" min="0" max="255" bind:value={d.config.redisDb} error={errors.redisDb} />
              <Input label="Username" bind:value={d.config.username} placeholder="default" />
            {:else}
              <Input label="Database" bind:value={d.config.database} placeholder="Optional" />
              <Input label="Username" bind:value={d.config.username} />
            {/if}
            <div class="span2">
              <SecretInput label="Password" bind:field={d.secrets.password} saved={dlg.presence.password} />
            </div>
          {/if}
        </div>
      {:else if step === "security"}
        <div class="grid">
          <p class="note span2">Optional. Skip this step when the server is reachable directly.</p>
          <h3 class="span2">SSH tunnel</h3>
          <label class="check span2">
            <input type="checkbox" bind:checked={d.ssh.enabled} />
            <span>Connect through an SSH tunnel</span>
          </label>
          {#if d.ssh.enabled}
            <Input label="SSH host" bind:value={d.ssh.host} error={errors.sshHost} placeholder="bastion.example.com" />
            <Input label="SSH port" type="number" min="1" max="65535" bind:value={d.ssh.port} error={errors.sshPort} />
            <Input label="SSH user" bind:value={d.ssh.username} error={errors.sshUser} />
            <Select label="Authentication" value={d.ssh.authKind} options={authOptions} onchange={(v) => (d.ssh.authKind = v as SshAuthKind)} />
            {#if d.ssh.authKind === "password"}
              <div class="span2">
                <SecretInput label="SSH password" bind:field={d.secrets.sshPassword} saved={dlg.presence.sshPassword} />
              </div>
            {:else if d.ssh.authKind === "keyFile"}
              <div class="span2">
                <PathField label="Private key" bind:value={d.ssh.keyPath} error={errors.sshKeyPath} title="Choose a private key" />
              </div>
              <div class="span2">
                <SecretInput label="Key passphrase" bind:field={d.secrets.sshKeyPassphrase} saved={dlg.presence.sshKeyPassphrase} />
              </div>
            {:else}
              <p class="note span2">Uses the keys loaded in your running ssh-agent.</p>
            {/if}
          {:else}
            <p class="note span2">The database is reached directly. Turn this on when it only listens inside a private network.</p>
          {/if}
          <h3 class="span2">SSL / TLS</h3>
          <Select label="SSL mode" value={d.config.tls.mode} options={tlsOptions} onchange={(v) => (d.config.tls.mode = v as typeof d.config.tls.mode)} />
          <span></span>
          {#if !tlsDisabled}
            <div class="span2"><PathField label="CA certificate" bind:value={d.config.tls.caCertPath} error={errors.tlsCa} title="Choose a CA certificate" /></div>
            <div class="span2"><PathField label="Client certificate" bind:value={d.config.tls.clientCertPath} error={errors.tlsClientCert} title="Choose a client certificate" /></div>
            <div class="span2"><PathField label="Client key" bind:value={d.config.tls.clientKeyPath} error={errors.tlsClientKey} title="Choose a client key" /></div>
          {:else}
            <p class="note span2">Traffic is not encrypted. Fine for localhost, risky anywhere else.</p>
          {/if}
        </div>
      {:else}
        <div class="grid">
          <div class="span2">
            <Input id="conn-name" label="Name" placeholder="Production (read replica)" bind:value={d.config.name} error={errors.name} />
          </div>
          <div class="span2"><ColorSwatchPicker bind:value={d.config.color} label="Connection color" /></div>
          {#if errors.color}<p class="err span2">{errors.color}</p>{/if}
          <p class="note span2">The color shows on the navigator, editor tabs and status bar. Use red for production so a stray DELETE is harder to fire.</p>
          <Input label="Folder" bind:value={d.config.folder} placeholder="Optional, groups connections in the navigator" />
          <span></span>
          <label class="check span2">
            <input type="checkbox" bind:checked={d.config.readOnly} />
            <span>Read-only connection (blocks statements that change data)</span>
          </label>
        </div>
      {/if}
    </div>

    <div class="status" aria-live="polite">
      {#if testing}
        <p class="state"><LoaderCircle size={14} class="spin" /> Testing…</p>
      {:else if result?.ok}
        <p class="state ok"><CircleCheck size={14} /> Connected in {result.elapsedMs} ms{result.serverVersion ? ` · ${result.serverVersion}` : ""}</p>
      {:else if result}
        <div class="failure" role="alert">
          <CircleAlert size={14} />
          <div class="text">
            <p class="msg">{result.message || "Connection failed"}</p>
            {#if hint}<p class="hint">{hint}</p>{/if}
          </div>
        </div>
      {/if}
    </div>
  </form>

  {#snippet footer()}
    {#if dlg.editing}
      <Button variant="ghost" onclick={remove}><Trash2 size={14} /> Delete</Button>
    {/if}
    <span class="spacer"></span>
    {#if canFinish}
      <Button onclick={runTest} disabled={testing}>Test connection</Button>
    {/if}
    <Button onclick={() => (dlg.open = false)}>Cancel</Button>
    {#if stepIndex > 0}
      <Button onclick={back}>Back</Button>
    {/if}
    {#if !isLast}
      <Button variant={canFinish ? "default" : "primary"} onclick={next}>Next</Button>
    {/if}
    {#if canFinish}
      <Button variant="primary" onclick={save} disabled={saving}>Save</Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .layout {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .steps {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    align-items: center;
  }
  .step-item {
    display: flex;
    align-items: center;
    flex: 1;
  }
  .step-item:last-child {
    flex: 0 0 auto;
  }
  .step-item:not(:last-child)::after {
    content: "";
    flex: 1;
    height: 1px;
    margin: 0 10px;
    background: var(--border-strong);
  }
  .step {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 4px 6px 4px 2px;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--fg-muted);
    font-size: var(--fs-sm);
    cursor: pointer;
  }
  .step:disabled {
    cursor: default;
    opacity: 0.5;
  }
  .step:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .num {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 1px solid var(--border-strong);
    font-size: var(--fs-xs);
    font-weight: 600;
  }
  .step.current {
    color: var(--fg);
    font-weight: 600;
  }
  .step.current .num {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-fg);
  }
  .step.done .num {
    border-color: var(--accent);
    color: var(--accent);
  }
  .panel {
    height: 340px;
    overflow: auto;
    padding: 2px;
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 14px 14px;
    align-content: start;
  }
  .span2 {
    grid-column: span 2;
  }
  h3 {
    margin: 4px 0 0;
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--fg-muted);
  }
  .check {
    display: flex;
    align-items: center;
    gap: 10px;
    cursor: pointer;
  }
  .check input {
    accent-color: var(--accent);
    width: 15px;
    height: 15px;
    margin: 0;
  }
  .note {
    margin: 0 0 12px;
    color: var(--fg-muted);
    font-size: var(--fs-sm);
    line-height: 1.5;
  }
  .grid .note {
    margin: 0;
  }
  .err {
    margin: 0;
    color: var(--danger);
    font-size: var(--fs-xs);
  }
  .status:empty {
    display: none;
  }
  .state {
    margin: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--fs-sm);
    color: var(--fg-muted);
  }
  .ok {
    color: var(--success);
  }
  .failure {
    display: flex;
    gap: 8px;
    align-items: flex-start;
    padding: 10px 12px;
    border: 1px solid var(--danger);
    border-radius: var(--radius);
    background: color-mix(in srgb, var(--danger) 10%, transparent);
    color: var(--danger);
    font-size: var(--fs-sm);
  }
  .failure :global(svg) {
    flex: none;
    margin-top: 2px;
  }
  .text {
    min-width: 0;
    max-height: 120px;
    overflow: auto;
    user-select: text;
    -webkit-user-select: text;
  }
  .msg {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    cursor: text;
  }
  .hint {
    margin: 6px 0 0;
    color: var(--fg);
  }
  .spacer {
    flex: 1;
  }
  :global(.spin) {
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    :global(.spin) {
      animation-duration: 3s;
    }
  }
</style>

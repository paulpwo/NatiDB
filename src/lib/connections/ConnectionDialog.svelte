<script lang="ts">
  import { LoaderCircle, CircleCheck, CircleAlert, Trash2 } from "lucide-svelte";
  import { testConnection, toAppError } from "../api";
  import type { TestResult } from "../api/types";
  import { sessions } from "../state/sessions.svelte";
  import { navigator } from "../navigator/nav-state.svelte";
  import { Button, ColorSwatchPicker, Dialog, Input, Select, Tabs, confirmAsk, toast } from "../ui";
  import { connectionDialog as dlg } from "./dialog.svelte";
  import { ENGINES, TLS_MODES, buildSecrets, changeEngine, toConfig, validate, type FormErrors, type SshAuthKind } from "./form";
  import PathField from "./PathField.svelte";
  import SecretInput from "./SecretInput.svelte";

  let section = $state("general");
  let showErrors = $state(false);
  let testing = $state(false);
  let saving = $state(false);
  let result = $state<TestResult | { ok: false; message: string; elapsedMs: number; serverVersion: null } | null>(null);

  const d = $derived(dlg.draft);
  const errors = $derived<FormErrors>(showErrors ? validate(d) : {});
  const isSqlite = $derived(d.config.engine === "sqlite");
  const isRedis = $derived(d.config.engine === "redis");

  const tabs = $derived([
    { id: "general", label: "General" },
    { id: "ssh", label: "SSH tunnel", disabled: isSqlite },
    { id: "tls", label: "SSL / TLS", disabled: isSqlite },
    { id: "appearance", label: "Appearance" },
  ]);

  // Opening the dialog starts a fresh session of the form.
  $effect(() => {
    if (dlg.open) {
      section = "general";
      showErrors = false;
      result = null;
    }
  });

  const SECTION_OF: Record<keyof FormErrors, string> = {
    name: "general",
    host: "general",
    port: "general",
    sqlitePath: "general",
    redisDb: "general",
    color: "appearance",
    sshHost: "ssh",
    sshPort: "ssh",
    sshUser: "ssh",
    sshKeyPath: "ssh",
    tlsCa: "tls",
    tlsClientCert: "tls",
    tlsClientKey: "tls",
  };

  const engineOptions = ENGINES.map((e) => ({ value: e.id, label: e.label }));
  const tlsOptions = TLS_MODES.map((m) => ({ value: m.id, label: m.label }));
  const authOptions = [
    { value: "password", label: "Password" },
    { value: "keyFile", label: "Private key file" },
    { value: "agent", label: "SSH agent" },
  ];

  const tlsDisabled = $derived(d.config.tls.mode === "disable");

  async function runTest() {
    showErrors = true;
    const found = validate(d);
    const first = Object.keys(found)[0] as keyof FormErrors | undefined;
    if (first) {
      section = SECTION_OF[first];
      return;
    }
    testing = true;
    result = null;
    try {
      result = await testConnection(toConfig(d), buildSecrets(d));
    } catch (e) {
      result = { ok: false, message: toAppError(e).message, elapsedMs: 0, serverVersion: null };
    } finally {
      testing = false;
    }
  }

  async function save() {
    showErrors = true;
    const found = validate(d);
    const first = Object.keys(found)[0] as keyof FormErrors | undefined;
    if (first) {
      section = SECTION_OF[first];
      return;
    }
    saving = true;
    try {
      const wasOpen = !!sessions.sessionFor(d.config.id);
      const saved = await sessions.save(toConfig(d), buildSecrets(d));
      dlg.open = false;
      toast.success(wasOpen ? `Saved "${saved.name}". Reconnect to apply the changes.` : `Saved "${saved.name}".`);
    } catch (e) {
      toast.error(toAppError(e).message);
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

<Dialog bind:open={dlg.open} title={dlg.editing ? "Edit connection" : "New connection"} width={760} initialFocus="#conn-name">
  <form class="layout" onsubmit={(e) => (e.preventDefault(), save())}>
    <nav><Tabs {tabs} bind:active={section} orientation="vertical" label="Connection settings" /></nav>

    <div class="panel">
      {#if section === "general"}
        <div class="grid">
          <div class="span2">
            <Input id="conn-name" label="Name" placeholder="Production (read replica)" bind:value={d.config.name} error={errors.name} />
          </div>
          <Select
            label="Engine"
            value={d.config.engine}
            options={engineOptions}
            onchange={(v) => changeEngine(d, v as typeof d.config.engine)}
          />
          <span></span>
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
      {:else if section === "ssh"}
        <div class="grid">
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
        </div>
      {:else if section === "tls"}
        <div class="grid">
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
  </form>

  {#snippet footer()}
    {#if dlg.editing}
      <Button variant="ghost" onclick={remove}><Trash2 size={14} /> Delete</Button>
    {/if}
    <span class="test" aria-live="polite">
      {#if testing}
        <LoaderCircle size={14} class="spin" /> Testing…
      {:else if result?.ok}
        <span class="ok"><CircleCheck size={14} /> Connected in {result.elapsedMs} ms{result.serverVersion ? ` · ${result.serverVersion}` : ""}</span>
      {:else if result}
        <span class="bad" title={result.message ?? ""}><CircleAlert size={14} /> {result.message ?? "Connection failed"}</span>
      {/if}
    </span>
    <Button onclick={runTest} disabled={testing}>Test connection</Button>
    <Button onclick={() => (dlg.open = false)}>Cancel</Button>
    <Button variant="primary" onclick={save} disabled={saving}>Save</Button>
  {/snippet}
</Dialog>

<style>
  .layout {
    display: grid;
    grid-template-columns: 148px 1fr;
    gap: 20px;
    min-height: 340px;
  }
  nav {
    border-right: 1px solid var(--border);
    padding-right: 12px;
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
    margin: 0;
    color: var(--fg-muted);
    font-size: var(--fs-sm);
    line-height: 1.5;
  }
  .err {
    margin: 0;
    color: var(--danger);
    font-size: var(--fs-xs);
  }
  .test {
    flex: 1;
    min-width: 0;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    justify-content: flex-end;
    font-size: var(--fs-sm);
    color: var(--fg-muted);
    overflow: hidden;
  }
  .test span {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ok {
    color: var(--success);
  }
  .bad {
    color: var(--danger);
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

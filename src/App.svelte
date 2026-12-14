<script lang="ts">
  import { onMount, type Component } from "svelte";
  import { connectionDialog } from "./lib/connections/dialog.svelte";
  import { palette } from "./lib/shell/palette.svelte";
  import Shell from "./lib/shell/Shell.svelte";
  import { shell } from "./lib/shell/shell-state.svelte";
  import Sidebar from "./lib/shell/Sidebar.svelte";
  import StatusBar from "./lib/shell/StatusBar.svelte";
  import { listenMenu, ownedByMenu } from "./lib/menu";
  import { SettingsScreen, applySettings, settingsScreen } from "./lib/settings";
  import { isZoomKey, zoom } from "./lib/settings/zoom";
  import { sessions } from "./lib/state/sessions.svelte";
  import { workspace } from "./lib/state/workspace.svelte";
  import { theme } from "./lib/theme";
  import { UpdatePrompt, updates } from "./lib/updater";
  import { ConfirmHost, ContextMenu, ToastHost, toast } from "./lib/ui";
  import Workspace from "./lib/workspace/Workspace.svelte";

  // Paint the stored font sizes and density before the first frame.
  applySettings();

  // Overlays are not needed for the first paint: their code loads on first use (or when the UI is idle).
  const loadDialog = () => import("./lib/connections/ConnectionDialog.svelte").then((m) => m.default);
  const loadPalette = () => import("./lib/shell/CommandPalette.svelte").then((m) => m.default);
  let Dialog = $state<Component | null>(null);
  let Palette = $state<Component | null>(null);

  $effect(() => {
    if (connectionDialog.open && !Dialog) void loadDialog().then((c) => (Dialog = c));
  });
  $effect(() => {
    if (palette.open && !Palette) void loadPalette().then((c) => (Palette = c));
  });

  // Warm both chunks shortly after startup so opening them is instant.
  onMount(() => {
    const warm = setTimeout(() => {
      void loadDialog();
      void loadPalette();
    }, 2000);
    return () => clearTimeout(warm);
  });

  // Native menu items arrive as one "menu" event (desktop only).
  onMount(() => {
    const off = listenMenu();
    return () => void off.then((fn) => fn());
  });

  // Background update check 10 s after launch (gated by the user setting and a 6 h throttle).
  onMount(() => updates.scheduleStartupCheck());

  // Startup order: theme, saved connections, then the editor tabs of the last run.
  onMount(async () => {
    theme.init();
    const [loaded] = await Promise.allSettled([sessions.load(), theme.loadUserThemes()]);
    if (loaded.status === "rejected") {
      toast.error(`Could not load connections: ${(loaded.reason as { message?: string })?.message ?? loaded.reason}`);
    }
    try {
      await workspace.restore();
    } catch {
      /* the workspace restores nothing until it is wired */
    }
  });

  function onKey(e: KeyboardEvent) {
    // On desktop the menu accelerators own Cmd/Ctrl+K and Cmd/Ctrl+B.
    if (ownedByMenu(e)) return;
    if (!(e.metaKey || e.ctrlKey) || e.altKey || e.isComposing) return;
    // Zoom: Cmd/Ctrl + plus, minus, zero (the menu owns Cmd+= / Cmd+- / Cmd+0 on desktop; + and the numpad stay here).
    const dir = isZoomKey(e);
    if (dir) {
      zoom(dir);
      e.preventDefault();
      return;
    }
    const key = e.key.toLowerCase();
    if (key === "k") palette.toggle();
    else if (key === "b") shell.toggleSidebar();
    else if (key === ",") settingsScreen.open();
    else return;
    e.preventDefault();
  }
</script>

<svelte:window onkeydown={onKey} />

<Shell>
  {#snippet sidebar()}
    <Sidebar />
  {/snippet}
  {#snippet main()}
    <Workspace />
  {/snippet}
  {#snippet status()}
    <StatusBar />
  {/snippet}
</Shell>

{#if Dialog}<Dialog />{/if}
{#if Palette}<Palette />{/if}
<SettingsScreen />
<ConfirmHost />
<ContextMenu />
<ToastHost />
<UpdatePrompt />

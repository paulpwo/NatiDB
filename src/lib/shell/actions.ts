/* Command palette actions. Each one only calls an existing seam (dialog, theme, workspace). */
import { Cable, CloudDownload, FolderCog, History, Monitor, Moon, PanelLeft, Palette, RefreshCw, Settings, Sparkles, SquareTerminal, Sun, Check } from "lucide-svelte";
import { askAi } from "../ai/askState.svelte";
import type { IconComponent } from "../ui/icon";
import { historyPanel } from "../history/panel.svelte";
import { connectionDialog } from "../connections/dialog.svelte";
import { settingsScreen } from "../settings/screenState.svelte";
import { sessions } from "../state/sessions.svelte";
import { workspace } from "../state/workspace.svelte";
import { theme } from "../theme/theme.svelte";
import { toast } from "../ui/toast.svelte";
import { updates } from "../updater/updates";
import { palette } from "./palette.svelte";
import { shell } from "./shell-state.svelte";

export interface Action {
  id: string;
  label: string;
  hint?: string;
  shortcut?: string;
  icon?: IconComponent;
  /** Theme id the row previews while highlighted. */
  previewThemeId?: string;
  run: () => void | Promise<void>;
}

export const isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);
export const MOD = isMac ? "⌘" : "Ctrl+";

export function rootActions(): Action[] {
  return [
    { id: "new-connection", label: "New connection", icon: Cable, run: () => connectionDialog.openNew() },
    {
      id: "new-script",
      label: "New script",
      hint: "SQL file bound to the active connection",
      icon: SquareTerminal,
      run: async () => {
        const id = workspace.active?.connectionId ?? sessions.connections[0]?.id ?? null;
        try {
          await workspace.openNewScript(id);
        } catch (e) {
          toast.error(e instanceof Error ? e.message : String(e));
        }
      },
    },
    { id: "query-history", label: "Query history", hint: "Search past statements of the active connection", shortcut: MOD + (isMac ? "⇧H" : "Shift+H"), icon: History, run: () => historyPanel.show() },
    {
      id: "ask-ai",
      label: "Ask AI…",
      hint: "Describe a query; the assistant writes read-only SQL into the script",
      shortcut: MOD + "I",
      icon: Sparkles,
      run: () => {
        const tab = workspace.active;
        if (tab?.kind === "sql") askAi.open(tab.id);
      },
    },
    { id: "settings", label: "Settings…", hint: "Fonts, editor, results and updates", shortcut: MOD + ",", icon: Settings, run: () => settingsScreen.open() },
    { id: "switch-theme", label: "Switch theme…", icon: Palette, run: () => palette.show("themes") },
    {
      id: "check-updates",
      label: "Check for updates…",
      icon: CloudDownload,
      run: async () => {
        const r = await updates.checkManual();
        if (r.kind === "error") toast.error(r.message);
        else toast.info(r.message);
      },
    },
    {
      id: "toggle-auto-update",
      label: "Toggle automatic update checks",
      hint: updates.autoEnabled ? "Currently on" : "Currently off",
      icon: RefreshCw,
      run: () => {
        updates.setAuto(!updates.autoEnabled);
        toast.info(`Automatic update checks are ${updates.autoEnabled ? "on" : "off"}.`);
      },
    },
    { id: "toggle-sidebar", label: "Toggle sidebar", shortcut: MOD + "B", icon: PanelLeft, run: () => shell.toggleSidebar() },
  ];
}

export function themeActions(): Action[] {
  const list: Action[] = theme.all.map((t) => ({
    id: "theme:" + t.id,
    label: t.name,
    hint: (t.builtin ? "" : "Custom · ") + (t.kind === "dark" ? "Dark" : "Light") + (!theme.followSystem && theme.active.id === t.id ? " · current" : ""),
    icon: !theme.followSystem && theme.active.id === t.id ? Check : t.kind === "dark" ? Moon : Sun,
    previewThemeId: t.id,
    run: () => theme.select(t.id),
  }));
  list.push(
    {
      id: "follow-system",
      label: theme.followSystem ? "Stop following system appearance" : "Follow system appearance",
      hint: "Switches between NatiDB Light and Dark",
      icon: Monitor,
      run: () => theme.setFollowSystem(!theme.followSystem),
    },
    {
      id: "open-themes",
      label: "Open themes folder",
      hint: "Copies the folder path",
      icon: FolderCog,
      run: async () => {
        const dir = await theme.themesFolder().catch(() => null);
        if (!dir) {
          toast.error("Could not read the themes folder.");
          return;
        }
        try {
          await navigator.clipboard.writeText(dir);
          toast.info(`Themes folder path copied: ${dir}`);
        } catch {
          toast.info(`Themes folder: ${dir}`);
        }
      },
    },
    {
      id: "reload-themes",
      label: "Reload custom themes",
      icon: RefreshCw,
      run: async () => {
        await theme.loadUserThemes();
        toast.success("Custom themes reloaded.");
      },
    },
  );
  return list;
}

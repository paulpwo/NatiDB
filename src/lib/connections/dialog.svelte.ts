/* Which connection the dialog is editing. Opened from the navigator, palette and shell. */
import { secretsPresence } from "../api";
import type { SecretsPresence } from "../api/types";
import { sessions } from "../state/sessions.svelte";
import { draftFromConfig, newDraft, type Draft } from "./form";

class ConnectionDialogState {
  open = $state(false);
  draft = $state<Draft>(newDraft());
  presence = $state<SecretsPresence>({ password: false, sshPassword: false, sshKeyPassphrase: false });

  get editing(): boolean {
    return this.draft.config.id !== "";
  }

  openNew(folder: string | null = null): void {
    this.draft = newDraft();
    this.draft.config.folder = folder;
    this.presence = { password: false, sshPassword: false, sshKeyPassphrase: false };
    this.open = true;
  }

  async openEdit(connectionId: string): Promise<void> {
    const config = sessions.connectionById(connectionId);
    if (!config) return;
    this.draft = draftFromConfig($state.snapshot(config));
    this.presence = { password: false, sshPassword: false, sshKeyPassphrase: false };
    this.open = true;
    try {
      this.presence = await secretsPresence(connectionId);
    } catch {
      /* the indicator just stays off */
    }
  }
}

export const connectionDialog = new ConnectionDialogState();

/*
 * Which AI keys exist in the OS keychain (S5). Only presence flags live here: a key value is
 * sent to the backend by `save` and is never stored, echoed or logged by the webview.
 */
import { aiKeyPresence, aiSetKey } from "../api/ai";
import type { AiKeyName, AiKeyPresence } from "../api/types";

const NONE: AiKeyPresence = { anthropic: false, openai: false, xai: false, compatible: false, groq: false };

class AiKeysState {
  presence = $state<AiKeyPresence>({ ...NONE });

  async refresh(): Promise<void> {
    try {
      this.presence = { ...NONE, ...(await aiKeyPresence()) };
    } catch {
      /* keychain unavailable: shown as "no key" */
    }
  }

  /** Stores a key (or deletes it for null) and updates the flag; throws the backend error. */
  async save(name: AiKeyName, value: string | null): Promise<void> {
    await aiSetKey(name, value);
    this.presence[name] = value !== null && value !== "";
  }
}

export const aiKeys = new AiKeysState();

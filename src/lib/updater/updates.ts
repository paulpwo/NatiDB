import { workspace } from "../state/workspace.svelte";
import { tauriUpdater } from "./adapter";
import { UpdateService } from "./service.svelte";

/** App-wide update service. */
export const updates = new UpdateService(tauriUpdater, localStorage, () => Date.now(), () => workspace.saveNow());

import { call } from "./invoke";
import type { ExportHandle, ScriptFile, WorkspaceState } from "./types";

export const listRecentScripts = (limit: number) => call<ScriptFile[]>("list_recent_scripts", { limit });

export const newScript = (connectionId: string | null = null) =>
  call<ScriptFile>("new_script", { connectionId });

export const readScript = (path: string) => call<string>("read_script", { path });

export const writeScript = (path: string, content: string) =>
  call<ScriptFile>("write_script", { path, content });

export const renameScript = (path: string, newName: string) =>
  call<ScriptFile>("rename_script", { path, newName });

export const deleteScript = (path: string) => call<void>("delete_script", { path });

export const loadWorkspace = () => call<WorkspaceState>("load_workspace");

export const saveWorkspace = (state: WorkspaceState) => call<void>("save_workspace", { state });

/** Native open dialog for a .sql file; null when cancelled. Only the picked path is allowlisted. */
export const pickExternalScript = () => call<ScriptFile | null>("pick_external_script");

/** Native save dialog; null when cancelled. */
export const exportBegin = (defaultName: string, format: "csv" | "json") =>
  call<ExportHandle | null>("export_begin", { defaultName, format });

export const exportAppend = (id: string, chunk: string) => call<void>("export_append", { id, chunk });

export const exportFinish = (id: string) => call<void>("export_finish", { id });

/** Deletes the partial file. */
export const exportAbort = (id: string) => call<void>("export_abort", { id });

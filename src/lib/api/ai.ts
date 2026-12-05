import { call } from "./invoke";
import type { AiConfig, AiGenerateRequest, AiKeyName, AiKeyPresence, AiResult, AiTestResult, AiTranscribeRequest } from "./types";

/** Tauri event carrying AiProgress while ai_generate runs. */
export const AI_PROGRESS_EVENT = "ai-progress";

export const aiKeyPresence = () => call<AiKeyPresence>("ai_key_presence");

/** null or "" deletes the key; any other value replaces it. */
export const aiSetKey = (name: AiKeyName, value: string | null) => call<void>("ai_set_key", { name, value });

/** Model ids the provider offers for this key (also proves the key works). */
export const aiListModels = (config: AiConfig) => call<string[]>("ai_list_models", { config });

export const aiTest = (config: AiConfig) => call<AiTestResult>("ai_test", { config });

export const aiGenerate = (request: AiGenerateRequest) => call<AiResult>("ai_generate", { request });

export const aiCancel = (requestId: string) => call<void>("ai_cancel", { requestId });

export const aiTranscribe = (request: AiTranscribeRequest) => call<string>("ai_transcribe", { request });

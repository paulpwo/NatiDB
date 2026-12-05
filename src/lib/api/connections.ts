import { call } from "./invoke";
import type { ConnectionConfig, SecretsInput, SecretsPresence, SessionInfo, TestResult } from "./types";

export const listConnections = () => call<ConnectionConfig[]>("list_connections");

export const saveConnection = (config: ConnectionConfig, secrets: SecretsInput) =>
  call<ConnectionConfig>("save_connection", { config, secrets });

export const deleteConnection = (id: string) => call<void>("delete_connection", { id });

export const secretsPresence = (id: string) => call<SecretsPresence>("secrets_presence", { id });

export const testConnection = (config: ConnectionConfig, secrets: SecretsInput) =>
  call<TestResult>("test_connection", { config, secrets });

export const connect = (id: string) => call<SessionInfo>("connect", { id });

export const disconnect = (sessionId: string) => call<void>("disconnect", { sessionId });

export const listSessions = () => call<SessionInfo[]>("list_sessions");

/* Test fixtures shared by the connection and navigator tests. */
import type { ConnectionConfig } from "../api/types";

export function conn(over: Partial<ConnectionConfig> = {}): ConnectionConfig {
  return {
    id: "c1",
    name: "Local",
    engine: "postgres",
    color: null,
    folder: null,
    host: "127.0.0.1",
    port: 5432,
    database: null,
    username: null,
    sqlitePath: null,
    redisDb: null,
    ssh: null,
    tls: { mode: "prefer", caCertPath: null, clientCertPath: null, clientKeyPath: null },
    readOnly: false,
    createdAt: "",
    updatedAt: "",
    ...over,
  };
}

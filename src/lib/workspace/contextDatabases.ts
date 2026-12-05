/*
 * The choices of the toolbar's database picker: databases on MySQL/MariaDB, schemas of the
 * connected database on Postgres. Reuses the navigator's metadata command (list_objects).
 */
import { listObjects } from "../api/meta";
import type { ConnectionConfig } from "../api/types";

/** SQLite and Redis have no database to choose; the picker is hidden for them. */
export function supportsDatabases(engine: ConnectionConfig["engine"] | undefined): boolean {
  return engine === "mysql" || engine === "mariadb" || engine === "postgres";
}

export async function listContextDatabases(connection: ConnectionConfig, sessionId: string): Promise<string[]> {
  if (connection.engine === "postgres") {
    const name = connection.database || connection.username || "";
    if (!name) return [];
    const schemas = await listObjects(sessionId, { database: name, schema: null, name }, "schema");
    return schemas.map((s) => s.name);
  }
  const dbs = await listObjects(sessionId, null, "database");
  return dbs.map((d) => d.name);
}

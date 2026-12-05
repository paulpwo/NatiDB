import { MariaSQL, MySQL, PostgreSQL, SQLite, StandardSQL, type SQLDialect } from "@codemirror/lang-sql";
import type { Engine } from "../api/types";

export function dialectFor(engine: Engine | null | undefined): SQLDialect {
  switch (engine) {
    case "mysql":
      return MySQL;
    case "mariadb":
      return MariaSQL;
    case "postgres":
      return PostgreSQL;
    case "sqlite":
      return SQLite;
    default:
      return StandardSQL;
  }
}

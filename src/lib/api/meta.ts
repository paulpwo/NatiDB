import { call } from "./invoke";
import type { CompletionSchema, DbObject, DbObjectRef, ObjectKind, TableInfo } from "./types";

export const listObjects = (
  sessionId: string,
  parent: DbObjectRef | null = null,
  kindFilter: ObjectKind | null = null,
) => call<DbObject[]>("list_objects", { sessionId, parent, kindFilter });

export const describeTable = (sessionId: string, object: DbObjectRef) =>
  call<TableInfo>("describe_table", { sessionId, object });

export const completionSchema = (sessionId: string, database: string | null = null) =>
  call<CompletionSchema>("completion_schema", { sessionId, database });

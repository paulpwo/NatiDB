import { describe, expect, it } from "vitest";
import type { DbObject } from "../api/types";
import { conn } from "../connections/fixtures";
import { buildRows, objectKey, parentRefOf, type NodeData, type RowInput } from "./tree";

const obj = (kind: DbObject["kind"], name: string, extra: Partial<DbObject> = {}): DbObject => ({
  kind,
  name,
  schema: null,
  database: null,
  comment: null,
  ...extra,
});

function input(over: Partial<RowInput> = {}): RowInput {
  return {
    connections: [],
    query: "",
    expanded: new Set(),
    collapsedFolders: new Set(),
    nodes: {},
    connected: new Set(),
    connecting: new Set(),
    ...over,
  };
}

const kinds = (rows: ReturnType<typeof buildRows>) => rows.map((r) => r.type + ":" + r.key);

describe("buildRows grouping", () => {
  const a = conn({ id: "a", name: "Alpha", folder: "Work" });
  const b = conn({ id: "b", name: "Beta", folder: "Work" });
  const c = conn({ id: "c", name: "Gamma", folder: null });
  const d = conn({ id: "d", name: "Delta", folder: "Archive" });

  it("lists folders alphabetically first, loose connections last", () => {
    const rows = buildRows(input({ connections: [a, b, c, d] }));
    expect(kinds(rows)).toEqual(["folder:f:Archive", "connection:d", "folder:f:Work", "connection:a", "connection:b", "connection:c"]);
    expect(rows.find((r) => r.key === "a")!.depth).toBe(1);
    expect(rows.find((r) => r.key === "c")!.depth).toBe(0);
  });

  it("hides the connections of a collapsed folder", () => {
    const rows = buildRows(input({ connections: [a, b, c], collapsedFolders: new Set(["f:Work"]) }));
    expect(kinds(rows)).toEqual(["folder:f:Work", "connection:c"]);
    expect(rows[0]).toMatchObject({ type: "folder", expanded: false, count: 2 });
  });

  it("carries the connection state flags", () => {
    const rows = buildRows(input({ connections: [c], connected: new Set(["c"]), connecting: new Set(["c"]) }));
    expect(rows[0]).toMatchObject({ type: "connection", connected: true, connecting: true });
  });
});

describe("buildRows objects", () => {
  const pg = conn({ id: "p", name: "PG" });
  const base = (nodes: Record<string, NodeData>) =>
    input({ connections: [pg], expanded: new Set(["c:p"]), nodes });

  it("shows loading and error rows under an expanded connection", () => {
    expect(buildRows(base({ "c:p": { state: "loading", items: [] } }))[1]).toMatchObject({ type: "status", status: "loading" });
    const err = buildRows(base({ "c:p": { state: "error", items: [], error: "refused" } }))[1];
    expect(err).toMatchObject({ type: "status", status: "error", message: "refused" });
  });

  it("shows an empty hint when nothing came back", () => {
    expect(buildRows(base({ "c:p": { state: "ok", items: [] } }))[1]).toMatchObject({ type: "status", status: "empty" });
  });

  it("nests tables under an expanded schema", () => {
    const schema = obj("schema", "public");
    const key = objectKey("p", schema);
    const rows = buildRows(
      input({
        connections: [pg],
        expanded: new Set(["c:p", key]),
        nodes: {
          "c:p": { state: "ok", items: [schema, obj("schema", "audit")] },
          [key]: { state: "ok", items: [obj("table", "users", { schema: "public" }), obj("view", "v", { schema: "public" })] },
        },
      }),
    );
    expect(rows.map((r) => r.type + ":" + r.depth + ":" + (r.type === "object" ? r.object.name : ""))).toEqual([
      "connection:0:",
      "object:1:public",
      "object:2:users",
      "object:2:v",
      "object:1:audit",
    ]);
    expect(rows[1]).toMatchObject({ expandable: true, expanded: true });
    expect(rows[2]).toMatchObject({ expandable: false });
  });

  it("derives the parent reference used to list a container", () => {
    expect(parentRefOf(obj("database", "shop"))).toEqual({ database: "shop", schema: null, name: "shop" });
    expect(parentRefOf(obj("schema", "public", { database: "shop" }))).toEqual({ database: "shop", schema: "public", name: "public" });
  });
});

describe("buildRows filtering", () => {
  const a = conn({ id: "a", name: "Alpha", folder: "Work", host: "a.example.com" });
  const b = conn({ id: "b", name: "Beta" });

  it("matches connection names and hosts case-insensitively and drops empty folders", () => {
    expect(kinds(buildRows(input({ connections: [a, b], query: "ALP" })))).toEqual(["folder:f:Work", "connection:a"]);
    expect(kinds(buildRows(input({ connections: [a, b], query: "example.com" })))).toEqual(["folder:f:Work", "connection:a"]);
    expect(buildRows(input({ connections: [a, b], query: "zzz" }))).toEqual([]);
  });

  it("finds loaded tables and keeps their ancestors, even when collapsed", () => {
    const schema = obj("schema", "public");
    const rows = buildRows(
      input({
        connections: [a, b],
        query: "user",
        nodes: {
          "c:a": { state: "ok", items: [schema] },
          [objectKey("a", schema)]: {
            state: "ok",
            items: [obj("table", "users"), obj("table", "orders")],
          },
        },
      }),
    );
    expect(rows.map((r) => (r.type === "object" ? r.object.name : r.key))).toEqual(["f:Work", "a", "public", "users"]);
  });

  it("shows every loaded object when the connection name itself matches", () => {
    const rows = buildRows(
      input({
        connections: [b],
        query: "beta",
        expanded: new Set(["c:b"]),
        nodes: { "c:b": { state: "ok", items: [obj("table", "t1"), obj("table", "t2")] } },
      }),
    );
    expect(rows).toHaveLength(3);
  });
});

describe("scale", () => {
  it("builds 20000 rows quickly", () => {
    const items = Array.from({ length: 20000 }, (_, i) => obj("table", "table_" + i));
    const started = performance.now();
    const rows = buildRows(
      input({ connections: [conn({ id: "p" })], expanded: new Set(["c:p"]), nodes: { "c:p": { state: "ok", items } }, query: "" }),
    );
    expect(rows).toHaveLength(20001);
    expect(performance.now() - started).toBeLessThan(500);
  });
});

describe("buildRows stored folders", () => {
  const a = conn({ id: "a", name: "Alpha", folder: "Work" });

  it("shows empty stored folders with a zero count, merged and sorted with connection folders", () => {
    const rows = buildRows(input({ connections: [a], folders: [{ name: "Archive", color: "#30a46c" }, { name: "Work", color: null }] }));
    expect(rows.map((r) => r.key)).toEqual(["f:Archive", "f:Work", "a"]);
    expect(rows[0]).toMatchObject({ type: "folder", name: "Archive", count: 0, color: "#30a46c", expanded: true });
    expect(rows[1]).toMatchObject({ count: 1, color: null });
  });

  it("applies the stored color to a folder that has connections", () => {
    const rows = buildRows(input({ connections: [a], folders: [{ name: "Work", color: "#e5484d" }] }));
    expect(rows[0]).toMatchObject({ key: "f:Work", color: "#e5484d", count: 1 });
  });

  it("a filter drops empty folders unless their name matches", () => {
    const folders = [{ name: "Archive", color: null }];
    expect(buildRows(input({ connections: [a], folders, query: "alp" })).map((r) => r.key)).toEqual(["f:Work", "a"]);
    expect(buildRows(input({ connections: [a], folders, query: "arch" })).map((r) => r.key)).toEqual(["f:Archive"]);
  });

  it("collapses an empty folder like any other", () => {
    const rows = buildRows(input({ connections: [], folders: [{ name: "Archive", color: null }], collapsedFolders: new Set(["f:Archive"]) }));
    expect(rows[0]).toMatchObject({ expanded: false });
  });
});

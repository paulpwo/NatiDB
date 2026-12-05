import { describe, expect, it } from "vitest";
import { EditorState } from "@codemirror/state";
import { CompletionContext, type CompletionResult } from "@codemirror/autocomplete";
import { MySQL, PostgreSQL } from "@codemirror/lang-sql";
import { referencedTables, sqlCompletionSource } from "./sqlCompletion";
import { toSqlSchema } from "./completion";
import { optionsFor } from "./splitter";

const schema = toSqlSchema({
  tables: [
    { schema: null, name: "gui_customers", columns: ["id", "name", "email"] },
    { schema: null, name: "gui_orders", columns: ["id", "customer_id", "total"] },
  ],
});

/** Runs the source with the caret at "|" and returns labels in CodeMirror's ranking order. */
async function complete(text: string, explicit = false, s = schema, dialect = MySQL) {
  const pos = text.indexOf("|");
  const doc = text.replace("|", "");
  const state = EditorState.create({ doc, selection: { anchor: pos }, extensions: [dialect.language] });
  const source = sqlCompletionSource(dialect, s, optionsFor("mysql"));
  const r = (await source(new CompletionContext(state, pos, explicit))) as CompletionResult | null;
  if (!r) return null;
  const typed = doc.slice(r.from, pos).toLowerCase();
  return r.options
    .filter((o) => o.label.toLowerCase().startsWith(typed))
    .sort((a, b) => (b.boost ?? 0) - (a.boost ?? 0))
    .map((o) => o.label);
}

describe("referencedTables", () => {
  it("reads FROM lists, joins and aliases", () => {
    expect(referencedTables("SELECT * FROM a x, public.b AS y JOIN c ON c.id = x.id WHERE 1")).toEqual([
      { path: ["a"], alias: "x" },
      { path: ["public", "b"], alias: "y" },
      { path: ["c"], alias: null },
    ]);
  });
  it("reads UPDATE and INSERT INTO targets and ignores strings", () => {
    expect(referencedTables("UPDATE t SET a = 'from x'")).toEqual([{ path: ["t"], alias: null }]);
    expect(referencedTables("INSERT INTO `my t` (a) VALUES (1)")).toEqual([{ path: ["my t"], alias: null }]);
  });
});

describe("sqlCompletionSource", () => {
  it("offers tables right after FROM, before any letter is typed", async () => {
    expect(await complete("SELECT * FROM |")).toEqual(["gui_customers", "gui_orders"]);
  });
  it("offers only tables (no keywords) in a table slot", async () => {
    expect(await complete("SELECT * FROM gui_o|")).toEqual(["gui_orders"]);
    expect(await complete("SELECT * FROM gui_orders o JOIN |")).toEqual(["gui_customers", "gui_orders"]);
    expect(await complete("SELECT * FROM gui_orders o, |")).toEqual(["gui_customers", "gui_orders"]);
  });
  it("offers the columns of the referenced tables in the select list, ranked first", async () => {
    const labels = await complete("SELECT |  FROM gui_orders", true);
    expect(labels?.slice(0, 3)).toEqual(["id", "customer_id", "total"]);
    expect((await complete("SELECT cu| FROM gui_orders"))?.[0]).toBe("customer_id");
  });
  it("offers columns in WHERE and of every joined table", async () => {
    const labels = await complete("SELECT * FROM gui_orders o JOIN gui_customers c ON c.id = o.customer_id WHERE na|");
    expect(labels?.[0]).toBe("name");
  });
  it("does not offer columns of tables the statement does not use", async () => {
    expect(await complete("SELECT na| FROM gui_orders")).not.toContain("name");
  });
  it("still completes keywords", async () => {
    expect(await complete("SEL|")).toContain("SELECT");
  });
  it("only looks at the statement under the caret", async () => {
    expect(await complete("SELECT * FROM gui_customers;\nSELECT na| FROM gui_orders")).not.toContain("name");
  });
  it("resolves the alias of a database-qualified table (MySQL tables have no schema)", async () => {
    expect(await complete("SELECT * FROM natidb.gui_customers c WHERE c.na|")).toEqual(["name"]);
    expect(await complete("SELECT c.| FROM natidb.gui_customers c", true)).toEqual(["id", "name", "email"]);
  });
  it("offers tables after a database qualifier", async () => {
    expect(await complete("SELECT * FROM natidb.gui_o|")).toEqual(["gui_orders"]);
  });
  it("completes table.column and alias.column paths", async () => {
    expect(await complete("SELECT gui_orders.to|")).toEqual(["total"]);
    expect(await complete("SELECT o.cu| FROM gui_orders o")).toEqual(["customer_id"]);
  });
  it("completes schema-qualified tables on PostgreSQL", async () => {
    const pg = toSqlSchema({ tables: [{ schema: "public", name: "users", columns: ["id", "email"] }] });
    expect(await complete("SELECT * FROM |", false, pg, PostgreSQL)).toContain("users");
    expect(await complete("SELECT * FROM public.us|", false, pg, PostgreSQL)).toEqual(["users"]);
    expect((await complete("SELECT em| FROM public.users", false, pg, PostgreSQL))?.[0]).toBe("email");
  });
  it("completes database.table when no database is selected (tables of every database)", async () => {
    const all = toSqlSchema({
      tables: [
        { schema: "interacpedia", name: "challenges", columns: ["id", "title"] },
        { schema: "interacpedia", name: "users", columns: ["id", "email"] },
        { schema: "billing", name: "invoices", columns: ["id"] },
      ],
    });
    expect(await complete("SELECT * FROM interacpedia.cha|", false, all)).toEqual(["challenges"]);
    expect((await complete("SELECT c.ti| FROM interacpedia.challenges c", false, all))?.[0]).toBe("title");
  });
  it("never offers keywords after a dot", async () => {
    expect(await complete("SELECT * FROM somedb.cha|", false, {})).toBeNull();
  });
  it("falls back to keywords without a schema", async () => {
    expect(await complete("SEL|", false, {})).toContain("SELECT");
  });
});

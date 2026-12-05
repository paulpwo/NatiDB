import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { classifyIdentifiers, semanticHighlighting, type SemanticRole } from "./semantic";

/** "text:role" per classified identifier, in source order. */
function roles(sql: string, schema: Record<string, string[]> | null = null): string[] {
  return classifyIdentifiers(sql, schema).map((s) => `${sql.slice(s.from, s.to)}:${s.role}`);
}

describe("classifyIdentifiers", () => {
  it("classifies schema, table and alias in a FROM slot", () => {
    expect(roles("select 1 from interacpedia.users u")).toEqual(["interacpedia:schema", "users:table", "u:alias"]);
    expect(roles("select 1 from users as u")).toEqual(["users:table", "u:alias"]);
    expect(roles("select 1 from users")).toEqual(["users:table"]);
  });

  it("classifies the columns after alias. and table. paths and the alias itself", () => {
    expect(roles("select u.id, users.name from users u")).toEqual([
      "u:alias", "id:column", "users:table", "name:column", "users:table", "u:alias",
    ]);
  });

  it("handles JOIN lists, comma lists and ON conditions", () => {
    expect(roles("select 1 from a x, c join b y on y.k = x.k")).toEqual([
      "a:table", "x:alias", "c:table", "b:table", "y:alias", "y:alias", "k:column", "x:alias", "k:column",
    ]);
  });

  it("marks a column alias after AS and its later uses", () => {
    expect(roles("select sum(p.pts) as total from p order by total")).toEqual([
      "p:table", "pts:column", "total:colalias", "p:table", "total:colalias",
    ]);
  });

  it("does not treat the type of a CAST as a column alias", () => {
    expect(roles("select cast(x as int) from t")).toEqual(["t:table"]);
  });

  it("leaves functions and keywords plain", () => {
    expect(roles("select db.fn(1), count(*) from t")).toEqual(["db:schema", "t:table"]);
  });

  it("classifies bare columns only when the schema says a referenced table has them", () => {
    const schema = { "app.users": ["id", "slug"], other: ["zzz"] };
    expect(roles("select slug, zzz, nope from app.users", schema)).toEqual(["slug:column", "app:schema", "users:table"]);
    expect(roles("select slug from app.users")).toEqual(["app:schema", "users:table"]);
    expect(roles("select slug from users", schema)).toEqual(["users:table"]);
    expect(classifyIdentifiers("select slug from users", { users: ["slug"] }).map((s) => s.role)).toEqual(["column", "table"]);
  });

  it("recognises a known schema name as a qualifier outside FROM", () => {
    const schema = { "app.users": ["id"] };
    expect(classifyIdentifiers("select app.users.id from app.users", schema).map((s) => s.role)).toEqual([
      "schema", "table", "column", "schema", "table",
    ]);
  });

  it("ignores strings and comments", () => {
    const sql = "select 'u.id' -- u.x\n from users u /* a.b */ where u.id = 1 # c.d";
    expect(roles(sql)).toEqual(["users:table", "u:alias", "u:alias", "id:column"]);
  });

  it("keeps statements isolated", () => {
    const schema = { t1: ["a"], t2: ["b"] };
    expect(classifyIdentifiers("select a from t1; select a from t2", schema).map((s) => s.role)).toEqual([
      "column", "table", "table",
    ]);
  });

  it("covers the quotes of a quoted identifier", () => {
    const sql = 'select "u"."id" from "users" "u"';
    expect(roles(sql)).toEqual(['"u":alias', '"id":column', '"users":table', '"u":alias']);
  });

  it("does not flag numbers", () => {
    expect(roles("select 1.5, 2 from t")).toEqual(["t:table"]);
  });
});

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));

function mount(doc: string, schema: Record<string, string[]> | null = null) {
  const view = new EditorView({
    state: EditorState.create({ doc, extensions: [semanticHighlighting(schema)] }),
    parent: document.body,
  });
  views.push(view);
  return view;
}
const texts = (v: EditorView, role: SemanticRole) =>
  [...v.dom.querySelectorAll(`.cm-sql-${role}`)].map((e) => e.textContent);

describe("semanticHighlighting plugin", () => {
  it("decorates identifiers with cm-sql-* classes", () => {
    const v = mount("select u.id as k from app.users u");
    expect(texts(v, "table")).toEqual(["users"]);
    expect(texts(v, "schema")).toEqual(["app"]);
    expect(texts(v, "alias")).toEqual(["u", "u"]);
    expect(texts(v, "column")).toEqual(["id"]);
    expect(texts(v, "colalias")).toEqual(["k"]);
  });

  it("recomputes when the document changes", () => {
    const v = mount("select 1 from a");
    expect(texts(v, "table")).toEqual(["a"]);
    v.dispatch({ changes: { from: 14, to: 15, insert: "bb" } });
    expect(texts(v, "table")).toEqual(["bb"]);
  });

  it("uses the schema for bare columns", () => {
    const v = mount("select id from users", { users: ["id"] });
    expect(texts(v, "column")).toEqual(["id"]);
  });

  it("only works on the statements around the viewport of a huge document", () => {
    const big = "select 1 from t;\n".repeat(60_000);
    const started = performance.now();
    const v = mount(big);
    expect(performance.now() - started).toBeLessThan(2000);
    expect(v.dom.querySelectorAll(".cm-sql-table").length).toBeLessThan(2000);
  });
});

import { describe, expect, it } from "vitest";
import { mapResultColumns, objectRefFor, parseSelectTarget, type SelectTarget } from "./selectTarget";

const ok = (sql: string): SelectTarget => {
  const r = parseSelectTarget(sql);
  if (!r.ok) throw new Error("expected a target for: " + sql + " (" + r.reason + ")");
  return r.target;
};
const reason = (sql: string) => {
  const r = parseSelectTarget(sql);
  if (r.ok) throw new Error("expected a rejection for: " + sql);
  return r.reason;
};
const cols = (...names: string[]) => names.map((name) => ({ name, typeName: "text" }));

describe("parseSelectTarget accepts single-table selects", () => {
  it("finds the table of a plain select with the usual tail clauses", () => {
    const t = ok("SELECT * FROM users WHERE id > 3 ORDER BY id DESC LIMIT 10;");
    expect(t.table).toEqual({ name: "users", quoted: false });
    expect(t.qualifier).toBeNull();
    expect(t.items).toEqual([{ kind: "star" }]);
  });

  it("reads db.table and schema.table qualifiers with backtick and double quotes", () => {
    const a = ok("select id from `shop`.`order items`");
    expect(a.qualifier).toEqual({ name: "shop", quoted: true });
    expect(a.table).toEqual({ name: "order items", quoted: true });
    const b = ok('select "Id" from public."Users" u');
    expect(b.qualifier).toEqual({ name: "public", quoted: false });
    expect(b.table).toEqual({ name: "Users", quoted: true });
  });

  it("accepts an alias with or without AS and qualified columns through it", () => {
    expect(ok("select u.id, u.name from users as u").items).toEqual([
      { kind: "column", name: { name: "id", quoted: false } },
      { kind: "column", name: { name: "name", quoted: false } },
    ]);
    expect(ok("select u.* from users u where u.id = 1").items).toEqual([{ kind: "star" }]);
  });

  it("ignores comments and string literals that look like keywords", () => {
    const t = ok("-- pick\nselect id /* join */ from users where note = 'a join b, union select'");
    expect(t.table.name).toBe("users");
  });

  it("marks expressions and aliased columns as other items", () => {
    const t = ok("select id, name as n, upper(name), price * 2 from items");
    expect(t.items.map((i) => i.kind)).toEqual(["column", "other", "other", "other"]);
  });

  it("treats a column prefixed with a different qualifier as an expression", () => {
    expect(ok("select x.id from users u").items).toEqual([{ kind: "other" }]);
  });
});

describe("parseSelectTarget rejects everything else", () => {
  it.each([
    ["join", "select * from a join b on a.id = b.id"],
    ["left join", "select * from a left join b on a.id = b.id"],
    ["comma join", "select * from a, b"],
    ["subquery in from", "select * from (select 1) t"],
    ["subquery in where", "select * from a where id in (select id from b)"],
    ["union", "select id from a union select id from b"],
    ["intersect", "select id from a intersect select id from b"],
    ["except", "select id from a except select id from b"],
    ["group by", "select status from a group by status"],
    ["having", "select id from a having id > 1"],
    ["distinct", "select distinct status from a"],
    ["with", "with x as (select 1) select * from x"],
    ["aggregate", "select count(*) from a"],
    ["aggregate among columns", "select id, max(price) from a"],
    ["no from", "select 1"],
    ["three-part name", "select * from a.b.c"],
    ["two statements", "select * from a; select * from b"],
  ])("%s", (_name, sql) => {
    expect(reason(sql)).toMatch(/^Read-only: /);
  });

  it("gives no reason for statements that are not selects", () => {
    expect(reason("show tables")).toBeNull();
    expect(reason("explain select * from a")).toBeNull();
  });
});

describe("mapResultColumns", () => {
  it("maps star results by name", () => {
    const m = mapResultColumns(ok("select * from users"), cols("id", "name"));
    expect(m).toEqual({ ok: true, names: ["id", "name"] });
  });

  it("maps bare columns by position even when the result names differ in case", () => {
    const m = mapResultColumns(ok("select NAME, id from users"), cols("name", "id"));
    expect(m).toEqual({ ok: true, names: ["NAME", "id"] });
  });

  it("leaves expressions and aliased items unmapped, in place", () => {
    const m = mapResultColumns(ok("select id, name as n, upper(name) from users"), cols("id", "n", "upper"));
    expect(m).toEqual({ ok: true, names: ["id", null, null] });
  });

  it("allows star next to bare columns (by name) but not next to expressions", () => {
    expect(mapResultColumns(ok("select id, t.* from t"), cols("id", "id", "a")).ok).toBe(false);
    const mixed = mapResultColumns(ok("select *, upper(a) from t"), cols("id", "a", "upper"));
    expect(mixed.ok).toBe(false);
    if (!mixed.ok) expect(mixed.reason).toMatch(/^Read-only: /);
  });

  it("refuses a result whose width does not match the select list", () => {
    expect(mapResultColumns(ok("select id, name from users"), cols("id")).ok).toBe(false);
  });
});

describe("objectRefFor", () => {
  it("addresses MySQL tables by database, falling back to the script database", () => {
    expect(objectRefFor("mysql", ok("select * from t"), "shop")).toEqual({ database: "shop", schema: null, name: "t" });
    expect(objectRefFor("mariadb", ok("select * from other.t"), "shop")).toEqual({ database: "other", schema: null, name: "t" });
  });

  it("addresses Postgres tables by schema and folds unquoted names to lower case", () => {
    expect(objectRefFor("postgres", ok("select * from Public.Users"), "x")).toEqual({ database: null, schema: "public", name: "users" });
    expect(objectRefFor("postgres", ok('select * from "Users"'), "app")).toEqual({ database: null, schema: "app", name: "Users" });
    expect(objectRefFor("postgres", ok("select * from users"))).toEqual({ database: null, schema: null, name: "users" });
  });

  it("addresses SQLite tables by their optional schema only", () => {
    expect(objectRefFor("sqlite", ok("select * from main.t"), "ignored")).toEqual({ database: null, schema: "main", name: "t" });
    expect(objectRefFor("sqlite", ok("select * from t"), "ignored")).toEqual({ database: null, schema: null, name: "t" });
  });
});

describe("column mapping and engine-specific syntax (verifier findings)", () => {
  const cols = (...names: string[]) => names.map((name) => ({ name, typeName: "text" }));
  const tgt = (sql: string, engine?: "mysql" | "postgres" | "sqlite" | "mariadb") => {
    const r = parseSelectTarget(sql, engine);
    if (!r.ok) throw new Error("rejected: " + r.reason);
    return r.target;
  };

  it("swapped aliases never map to a table column", () => {
    const m = mapResultColumns(tgt("select id, a as b, b as a from t"), cols("id", "b", "a"));
    expect(m).toEqual({ ok: true, names: ["id", null, null] });
  });

  it("on MySQL and MariaDB a double-quoted word is a string literal, not a column", () => {
    for (const engine of ["mysql", "mariadb"] as const) {
      const m = mapResultColumns(tgt('select "id", name from t', engine), cols("id", "name"));
      expect(m).toEqual({ ok: true, names: [null, "name"] });
    }
    const r = parseSelectTarget('select id from "t"', "mysql");
    expect(r.ok).toBe(false);
  });

  it("on Postgres and SQLite a double-quoted word is still an identifier", () => {
    for (const engine of ["postgres", "sqlite"] as const) {
      const m = mapResultColumns(tgt('select "id", name from t', engine), cols("id", "name"));
      expect(m).toEqual({ ok: true, names: ["id", "name"] });
    }
    expect(tgt('select * from "Items"', "postgres").table).toEqual({ name: "Items", quoted: true });
  });

  it("versioned and optimizer comments are executed by MySQL, so the statement is rejected", () => {
    expect(parseSelectTarget("select t.id, t.name from t /*! join u on u.id = t.id */", "mysql").ok).toBe(false);
    expect(parseSelectTarget("select /*+ NO_INDEX(t) */ id from t", "mysql").ok).toBe(false);
    expect(parseSelectTarget("select /*!40001 SQL_NO_CACHE */ id from t", "mariadb").ok).toBe(false);
    // An ordinary comment is still skipped.
    expect(parseSelectTarget("select id /* the key */ from t", "mysql").ok).toBe(true);
  });
});

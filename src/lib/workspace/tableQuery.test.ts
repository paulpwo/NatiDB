import { describe, expect, it } from "vitest";
import { buildSelect, nextSort, quoteIdent, validateFilter } from "./tableQuery";

const ref = { database: "shop", schema: "public", name: "or\"ders" };

describe("identifier quoting", () => {
  it("uses backticks for MySQL-family and double quotes elsewhere, doubling the quote char", () => {
    expect(quoteIdent("mysql", "a`b")).toBe("`a``b`");
    expect(quoteIdent("mariadb", "t")).toBe("`t`");
    expect(quoteIdent("postgres", 'a"b')).toBe('"a""b"');
    expect(quoteIdent("sqlite", "t")).toBe('"t"');
  });
});

describe("buildSelect", () => {
  it("qualifies by database for MySQL and by schema for PostgreSQL", () => {
    expect(buildSelect("mysql", ref)).toBe("SELECT * FROM `shop`.`or\"ders`");
    expect(buildSelect("postgres", ref)).toBe('SELECT * FROM "public"."or""ders"');
    expect(buildSelect("sqlite", { database: null, schema: null, name: "t" })).toBe('SELECT * FROM "t"');
  });

  it("adds the filter and the sort in order", () => {
    expect(
      buildSelect("postgres", { database: null, schema: "public", name: "u" }, {
        where: " age > 3 ",
        orderBy: { column: "age", dir: "desc" },
      }),
    ).toBe('SELECT * FROM "public"."u" WHERE age > 3 ORDER BY "age" DESC');
  });
});

describe("validateFilter", () => {
  it("accepts expressions, including semicolons inside strings", () => {
    expect(validateFilter("postgres", "")).toBeNull();
    expect(validateFilter("postgres", "name = 'a;b' and id > 2")).toBeNull();
  });

  it("refuses a second statement", () => {
    expect(validateFilter("mysql", "1=1; drop table t")).not.toBeNull();
  });
});

describe("nextSort", () => {
  it("cycles asc, desc, off and restarts on another column", () => {
    const a = nextSort(null, "x");
    expect(a).toEqual({ column: "x", dir: "asc" });
    const d = nextSort(a, "x");
    expect(d).toEqual({ column: "x", dir: "desc" });
    expect(nextSort(d, "x")).toBeNull();
    expect(nextSort(d, "y")).toEqual({ column: "y", dir: "asc" });
  });
});

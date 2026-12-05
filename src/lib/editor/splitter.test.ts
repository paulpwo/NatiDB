import { describe, expect, it } from "vitest";
import { executableText, optionsFor, splitStatements, statementAt } from "./splitter";

const texts = (sql: string, o = {}) => splitStatements(sql, o).map((s) => s.text);

describe("splitStatements", () => {
  it("splits on semicolons and drops empty statements", () => {
    expect(texts("select 1;; select 2 ;\n\n")).toEqual(["select 1", "select 2"]);
    expect(texts("   ")).toEqual([]);
  });

  it("keeps a trailing statement without semicolon", () => {
    expect(texts("select 1; select 2")).toEqual(["select 1", "select 2"]);
  });

  it("does not split inside quotes, with doubled-quote escapes", () => {
    expect(texts("select 'a;b', \"c;d\", `e;f`; select 'it''s;ok'")).toEqual([
      "select 'a;b', \"c;d\", `e;f`",
      "select 'it''s;ok'",
    ]);
  });

  it("honors backslash escapes only for MySQL-family engines", () => {
    const sql = "select 'a\\'; b'; select 2";
    expect(texts(sql, optionsFor("mysql"))).toEqual(["select 'a\\'; b'", "select 2"]);
    expect(texts(sql, optionsFor("postgres"))).toEqual(["select 'a\\'", "b'; select 2"]);
  });

  it("ignores semicolons in line and block comments and skips leading comments", () => {
    const sql = "-- hi; there\nselect 1; /* a; b */ select 2 /* c; */;\n-- tail;";
    expect(texts(sql)).toEqual(["select 1", "select 2"]);
    expect(texts("# x;\nselect 1", optionsFor("mysql"))).toEqual(["select 1"]);
  });

  it("nests block comments for PostgreSQL only", () => {
    const sql = "select 1 /* a /* b; */ c; */; select 2";
    expect(texts(sql, optionsFor("postgres"))).toEqual(["select 1", "select 2"]);
    // Without nesting, the first "*/" ends the comment and the rest is parsed as SQL.
    expect(texts(sql)).toEqual(["select 1 /* a /* b; */ c", "*/", "select 2"]);
  });

  it("treats dollar quotes as strings for PostgreSQL", () => {
    const sql = "create function f() returns int as $$ select 1; select 2; $$ language sql; select $tag$a;b$tag$";
    expect(texts(sql, optionsFor("postgres"))).toEqual([
      "create function f() returns int as $$ select 1; select 2; $$ language sql",
      "select $tag$a;b$tag$",
    ]);
  });

  it("reports offsets that slice back to the statement", () => {
    const sql = "  select 1;\n  select 'x';";
    for (const s of splitStatements(sql)) expect(sql.slice(s.start, s.end)).toBe(s.text);
    expect(splitStatements(sql)[1].start).toBe(sql.indexOf("select 'x'"));
  });
});

describe("statementAt", () => {
  const sql = "select 1;\n\nselect 2;\nselect 3";

  it("returns the statement containing the cursor", () => {
    expect(statementAt(sql, 3)?.text).toBe("select 1");
    expect(statementAt(sql, sql.indexOf("select 2") + 4)?.text).toBe("select 2");
    expect(statementAt(sql, sql.length)?.text).toBe("select 3");
  });

  it("picks the previous statement right after its semicolon", () => {
    expect(statementAt(sql, sql.indexOf(";") + 1)?.text).toBe("select 1");
  });

  it("picks the next statement from a blank line between statements", () => {
    expect(statementAt(sql, sql.indexOf("\n\n") + 1)?.text).toBe("select 2");
  });

  it("falls back to the last statement when only blanks follow, and null when empty", () => {
    expect(statementAt("select 1;\n\n", 11)?.text).toBe("select 1");
    expect(statementAt("  -- nothing", 3)).toBeNull();
  });
});

/* Ported from the backend splitter tests (crates/natidb-core/src/sql/split.rs). */
describe("backend parity (JD-S2)", () => {
  const my = optionsFor("mysql");
  const pg = optionsFor("postgres");
  const lite = optionsFor("sqlite");

  it("MySQL DELIMITER lines keep a procedure body whole", () => {
    const script = "DELIMITER //\ncreate procedure p() begin select 1; select 2; end//\nDELIMITER ;\nselect 3;";
    expect(texts(script, my)).toEqual(["create procedure p() begin select 1; select 2; end", "select 3"]);
    const dollars = "delimiter $$\nselect 1;$$\nselect 2$$\ndelimiter ;\nselect 3";
    expect(texts(dollars, my)).toEqual(["select 1;", "select 2", "select 3"]);
    // DELIMITER is only a client command in MySQL scripts.
    expect(texts("delimiter //\nselect 1;", pg)).toEqual(["delimiter //\nselect 1"]);
  });

  it("statementAt inside a DELIMITER procedure returns the whole body, ready to execute", () => {
    const sql = "DELIMITER //\ncreate procedure p() begin\n  select 1;\n  select 2;\nend//\nDELIMITER ;\nselect 3;";
    const s = statementAt(sql, sql.indexOf("select 2") + 3, my)!;
    expect(s.text).toBe("create procedure p() begin\n  select 1;\n  select 2;\nend");
    expect(executableText(s)).toBe("DELIMITER //\n" + s.text);
    expect(executableText(statementAt(sql, sql.indexOf("select 3"), my)!)).toBe("select 3");
  });

  it("SQLite trigger bodies stay whole", () => {
    const sql = "create trigger t after insert on a begin insert into b values (1); select case when 1 then 2 end; end; select 5";
    expect(texts(sql, lite)).toEqual([
      "create trigger t after insert on a begin insert into b values (1); select case when 1 then 2 end; end",
      "select 5",
    ]);
    expect(statementAt(sql, sql.indexOf("insert into b") + 2, lite)?.text).toContain("end");
  });

  it("Postgres BEGIN ATOMIC bodies stay whole; a plain BEGIN splits", () => {
    const sql = "create function f() returns int language sql begin atomic select 1; select 2; end; select 3";
    expect(texts(sql, pg)).toEqual([
      "create function f() returns int language sql begin atomic select 1; select 2; end",
      "select 3",
    ]);
    expect(texts("begin; select 1; commit", pg)).toEqual(["begin", "select 1", "commit"]);
  });

  it("Postgres E'' strings honour backslashes, plain strings do not", () => {
    expect(texts("select E'a\\';b'; select 2", pg)).toEqual(["select E'a\\';b'", "select 2"]);
    expect(texts("select 'a\\'; select 2", pg)).toEqual(["select 'a\\'", "select 2"]);
  });

  it("dollar quoting ignores positional parameters and other dialects", () => {
    expect(texts("select $1; select $2", pg)).toEqual(["select $1", "select $2"]);
    expect(texts("select $tag$ a; $$ b; $tag$; select 2", pg)).toEqual(["select $tag$ a; $$ b; $tag$", "select 2"]);
    expect(texts("select '$$'; select 1", my)).toHaveLength(2);
  });

  it("MySQL double dash needs a space; other engines accept --", () => {
    expect(texts("select 5--1; select 2", my)).toEqual(["select 5--1", "select 2"]);
    expect(texts("select 5-- c;x\n; select 2", pg)).toEqual(["select 5", "select 2"]);
  });

  it("# is a comment only on MySQL", () => {
    expect(texts("select 1 # 2; select 3", pg)).toEqual(["select 1 # 2", "select 3"]);
  });

  it("handles multibyte text and unterminated literals", () => {
    expect(texts("select 'añ;ñ', 'ü'; select 'é'", my)).toEqual(["select 'añ;ñ', 'ü'", "select 'é'"]);
    expect(texts("select 'abc; select 2", pg)).toEqual(["select 'abc; select 2"]);
    expect(texts("select 1 /* open; select 2", my)).toEqual(["select 1"]);
  });
});

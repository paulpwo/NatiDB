import { describe, expect, it } from "vitest";
import { highlightSql } from "./highlightSql";

describe("highlightSql", () => {
  const ddl = "CREATE TABLE `t` (\n  `id` bigint NOT NULL DEFAULT 'x', -- note\n  n int\n)";
  const spans = highlightSql(ddl, "mysql");

  it("keeps the exact text", () => {
    expect(spans.map((s) => s.text).join("")).toBe(ddl);
  });
  it("classes keywords, types, strings and comments", () => {
    const cls = (text: string) => spans.find((s) => s.text === text)?.cls;
    expect(cls("CREATE")).toBe("tok-keyword");
    expect(cls("NOT")).toBe("tok-keyword");
    expect(cls("bigint")).toBe("tok-type");
    expect(cls("'x'")).toBe("tok-string");
    expect(cls("-- note")).toBe("tok-comment");
    expect(cls("`id`")).toBe("tok-ident");
  });
  it("returns plain text for an empty input", () => {
    expect(highlightSql("", "postgres")).toEqual([]);
  });
});

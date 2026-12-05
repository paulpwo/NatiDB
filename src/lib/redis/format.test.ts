import { describe, expect, it } from "vitest";
import { formatReply, formatTtl, globPattern, isReadOnlyLine, isErrorReply, tryPrettyJson } from "./format";

describe("formatTtl", () => {
  it("shows a dash when the key never expires", () => {
    expect(formatTtl(-1)).toBe("\u2014");
  });
  it("uses the largest whole unit", () => {
    expect(formatTtl(45)).toBe("45s");
    expect(formatTtl(90)).toBe("1m");
    expect(formatTtl(7200)).toBe("2h");
    expect(formatTtl(3 * 86400)).toBe("3d");
  });
  it("marks missing keys", () => {
    expect(formatTtl(-2)).toBe("gone");
  });
});

describe("globPattern", () => {
  it("matches everything for an empty filter", () => {
    expect(globPattern("  ")).toBe("*");
  });
  it("wraps plain text so it matches anywhere", () => {
    expect(globPattern("user")).toBe("*user*");
  });
  it("keeps explicit glob patterns untouched", () => {
    expect(globPattern("user:*")).toBe("user:*");
    expect(globPattern("a?c")).toBe("a?c");
    expect(globPattern("h[ae]llo")).toBe("h[ae]llo");
  });
});

describe("tryPrettyJson", () => {
  it("pretty prints objects and arrays", () => {
    expect(tryPrettyJson('{"a":1,"b":[true]}')).toBe('{\n  "a": 1,\n  "b": [\n    true\n  ]\n}');
    expect(tryPrettyJson("[1,2]")).toBe("[\n  1,\n  2\n]");
  });
  it("returns null for plain strings, scalars and invalid json", () => {
    expect(tryPrettyJson("hello")).toBeNull();
    expect(tryPrettyJson("42")).toBeNull();
    expect(tryPrettyJson('"text"')).toBeNull();
    expect(tryPrettyJson("{oops")).toBeNull();
  });
});

describe("formatReply", () => {
  it("formats scalars like redis-cli", () => {
    expect(formatReply(null)).toBe("(nil)");
    expect(formatReply(5)).toBe("(integer) 5");
    expect(formatReply("OK")).toBe('"OK"');
    expect(formatReply({ error: "ERR boom" })).toBe("(error) ERR boom");
  });
  it("numbers array items", () => {
    expect(formatReply(["a", 1])).toBe('1) "a"\n2) (integer) 1');
    expect(formatReply([])).toBe("(empty array)");
  });
  it("indents nested arrays", () => {
    expect(formatReply([["x"], "y"])).toBe('1) 1) "x"\n2) "y"');
  });
  it("lists object entries", () => {
    expect(formatReply({ k: 2 })).toBe("k: (integer) 2");
  });
});

describe("isErrorReply", () => {
  it("only matches an object with a single error string", () => {
    expect(isErrorReply({ error: "x" })).toBe(true);
    expect(isErrorReply({ error: "x", other: 1 })).toBe(false);
    expect(isErrorReply("x")).toBe(false);
    expect(isErrorReply(null)).toBe(false);
  });
});

describe("isReadOnlyLine", () => {
  it("recognizes read commands case-insensitively", () => {
    expect(isReadOnlyLine("get k")).toBe(true);
    expect(isReadOnlyLine("  HGETALL k")).toBe(true);
    expect(isReadOnlyLine("SET k v")).toBe(false);
    expect(isReadOnlyLine("")).toBe(true);
  });
});

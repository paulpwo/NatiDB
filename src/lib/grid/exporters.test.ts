import { describe, expect, it } from "vitest";
import { rangeToTsv, toCsv, toJson, uniqueKeys } from "./exporters";

const cols = [
  { name: "id", typeName: "int" },
  { name: "note", typeName: "text" },
];

describe("toCsv", () => {
  it("escapes commas, quotes and newlines and writes NULL as empty", () => {
    const csv = toCsv(cols, [
      [1, 'say "hi", ok'],
      [2, "line1\nline2"],
      [3, null],
      [4, true],
    ]);
    expect(csv).toBe('id,note\r\n1,"say ""hi"", ok"\r\n2,"line1\nline2"\r\n3,\r\n4,true\r\n');
  });

  it("quotes headers that need it and values with edge spaces", () => {
    expect(toCsv([{ name: "a,b", typeName: "" }], [[" x"]])).toBe('"a,b"\r\n" x"\r\n');
  });

  it("writes only the header for an empty result", () => {
    expect(toCsv(cols, [])).toBe("id,note\r\n");
  });
});

describe("toJson", () => {
  it("keeps types, escapes strings and keeps NULL as null", () => {
    const text = toJson(cols, [
      [1, 'q"uote\n'],
      [2, null],
    ]);
    expect(JSON.parse(text)).toEqual([
      { id: 1, note: 'q"uote\n' },
      { id: 2, note: null },
    ]);
    expect(text.split("\n").length).toBe(5);
  });

  it("disambiguates repeated column names and handles no rows", () => {
    const dup = [
      { name: "a", typeName: "" },
      { name: "a", typeName: "" },
    ];
    expect(uniqueKeys(dup)).toEqual(["a", "a_2"]);
    expect(JSON.parse(toJson(dup, [[1, 2]]))).toEqual([{ a: 1, a_2: 2 }]);
    expect(toJson(cols, [])).toBe("[]\n");
  });
});

describe("rangeToTsv", () => {
  const rows = [
    [1, "a", null],
    [2, "b\tc", "x"],
    [3, 'q"', "y"],
  ];

  it("copies a rectangular range regardless of drag direction", () => {
    expect(rangeToTsv(rows, { r1: 1, c1: 2, r2: 0, c2: 1 })).toBe('a\t\n"b\tc"\tx');
  });

  it("quotes tabs and quotes, clamps rows to the data", () => {
    expect(rangeToTsv(rows, { r1: 1, c1: 1, r2: 9, c2: 1 })).toBe('"b\tc"\n"q"""');
  });
});

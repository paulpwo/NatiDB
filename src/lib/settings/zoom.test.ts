import { describe, expect, it } from "vitest";
import { DEFAULTS } from "./schema";
import { isZoomKey, zoomedSizes } from "./zoom";

const base = { uiFontSize: 13, editorFontSize: 13.5, gridFontSize: 13 };

describe("zoomedSizes", () => {
  it("grows every font size by one step on zoom in", () => {
    expect(zoomedSizes(base, "in")).toEqual({ uiFontSize: 14, editorFontSize: 14.5, gridFontSize: 14 });
  });
  it("shrinks every font size by one step on zoom out", () => {
    expect(zoomedSizes(base, "out")).toEqual({ uiFontSize: 12, editorFontSize: 12.5, gridFontSize: 12 });
  });
  it("clamps to each setting's range", () => {
    expect(zoomedSizes({ uiFontSize: 18, editorFontSize: 24, gridFontSize: 20 }, "in")).toEqual({ uiFontSize: 18, editorFontSize: 24, gridFontSize: 20 });
    expect(zoomedSizes({ uiFontSize: 11, editorFontSize: 10, gridFontSize: 10 }, "out")).toEqual({ uiFontSize: 11, editorFontSize: 10, gridFontSize: 10 });
  });
  it("resets to the defaults", () => {
    expect(zoomedSizes({ uiFontSize: 17, editorFontSize: 20, gridFontSize: 9 }, "reset")).toEqual({
      uiFontSize: DEFAULTS.uiFontSize,
      editorFontSize: DEFAULTS.editorFontSize,
      gridFontSize: DEFAULTS.gridFontSize,
    });
  });
});

describe("isZoomKey", () => {
  const key = (k: string, mods: Partial<KeyboardEventInit> = {}) => new KeyboardEvent("keydown", { key: k, metaKey: true, ...mods });
  it("maps Cmd/Ctrl with plus, equals, minus and zero", () => {
    expect(isZoomKey(key("+", { shiftKey: true }))).toBe("in");
    expect(isZoomKey(key("="))).toBe("in");
    expect(isZoomKey(key("-"))).toBe("out");
    expect(isZoomKey(key("0"))).toBe("reset");
    expect(isZoomKey(new KeyboardEvent("keydown", { key: "+", ctrlKey: true }))).toBe("in");
  });
  it("ignores keys without Cmd/Ctrl or with Alt", () => {
    expect(isZoomKey(new KeyboardEvent("keydown", { key: "+" }))).toBeNull();
    expect(isZoomKey(key("-", { altKey: true }))).toBeNull();
    expect(isZoomKey(key("k"))).toBeNull();
  });
});

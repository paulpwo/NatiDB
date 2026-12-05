import { describe, expect, it } from "vitest";
import { formatElapsed, relativeTime } from "./format";

const now = Date.parse("2026-12-05T12:00:00Z");

describe("relativeTime", () => {
  it.each([
    ["2026-12-05T11:59:58Z", "just now"],
    ["2026-12-05T11:59:00Z", "1 min ago"],
    ["2026-12-05T11:15:00Z", "45 min ago"],
    ["2026-12-05T10:00:00Z", "2 h ago"],
    ["2026-12-04T12:00:00Z", "yesterday"],
    ["2026-12-01T12:00:00Z", "4 days ago"],
  ])("%s -> %s", (iso, want) => expect(relativeTime(iso, now)).toBe(want));

  it("falls back to the raw text for an unparsable date", () => {
    expect(relativeTime("garbage", now)).toBe("garbage");
  });
});

describe("formatElapsed", () => {
  it.each([
    [0, "0 ms"],
    [87, "87 ms"],
    [1500, "1.5 s"],
    [75_000, "1 min 15 s"],
  ])("%d -> %s", (ms, want) => expect(formatElapsed(ms)).toBe(want));
});

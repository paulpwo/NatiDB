import { describe, expect, it } from "vitest";
import { render } from "@testing-library/svelte";
import EngineIcon from "./EngineIcon.svelte";

const viewBoxOf = (props: { engine: "mysql" | "postgres"; size?: number }) =>
  render(EngineIcon, { props }).container.querySelector("svg")?.getAttribute("viewBox");

describe("EngineIcon", () => {
  it("crops the MySQL logo to the dolphin at sidebar sizes", () => {
    expect(viewBoxOf({ engine: "mysql", size: 14 })).toBe("13.3 2.8 10.4 10");
  });
  it("keeps the full logo on engine cards and for other engines", () => {
    expect(viewBoxOf({ engine: "mysql", size: 32 })).toBe("0 0 24 24");
    expect(viewBoxOf({ engine: "postgres", size: 14 })).toBe("0 0 24 24");
  });
});

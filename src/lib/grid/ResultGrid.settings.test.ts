import { render } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Column } from "../api/types";

vi.mock("../api/query", () => ({ fetchPage: vi.fn(), closeQuery: vi.fn(async () => {}) }));

import { settings } from "../settings/settings.svelte";
import ResultGrid from "./ResultGrid.svelte";
import { ResultSource } from "./resultSource.svelte";

const cols: Column[] = [
  { name: "id", typeName: "int" },
  { name: "created", typeName: "timestamp" },
  { name: "note", typeName: "text" },
];

function mount() {
  const source = new ResultSource("q", cols, {
    rows: [
      [1, "2026-12-05T01:10:44", null],
      [2, "2026-12-06T02:20:55", "x".repeat(300)],
    ],
    done: true,
    truncated: false,
  });
  return render(ResultGrid, { source });
}

const rows = (c: HTMLElement) => Array.from(c.querySelectorAll<HTMLElement>('[role="row"][data-r]'));
const cells = (c: HTMLElement, r: number) => Array.from(rows(c)[r].querySelectorAll<HTMLElement>('[role="gridcell"]'));

beforeEach(() => {
  settings.reset();
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 400 });
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} unobserve() {} });
});
afterEach(() => {
  settings.reset();
  vi.unstubAllGlobals();
});

describe("ResultGrid follows the settings", () => {
  it("positions rows by the density row height, live", async () => {
    const { container } = mount();
    expect(rows(container)[1].style.transform).toBe("translateY(26px)");
    settings.set("gridDensity", "spacious");
    await tick();
    expect(rows(container)[1].style.transform).toBe("translateY(32px)");
    settings.set("gridDensity", "compact");
    await tick();
    expect(rows(container)[1].style.transform).toBe("translateY(22px)");
  });

  it("formats date-time cells by the date format setting", async () => {
    const { container } = mount();
    expect(cells(container, 0)[1].textContent).toBe("2026-12-05 01:10:44");
    settings.set("dateFormat", "iso-t");
    await tick();
    expect(cells(container, 0)[1].textContent).toBe("2026-12-05T01:10:44");
    settings.set("dateFormat", "locale");
    await tick();
    expect(cells(container, 0)[1].textContent).toBe(new Date("2026-12-05T01:10:44").toLocaleString());
  });

  it("shows NULL as text or leaves the cell blank", async () => {
    const { container } = mount();
    expect(cells(container, 0)[2].textContent?.trim()).toBe("NULL");
    settings.set("showNull", false);
    await tick();
    expect(cells(container, 0)[2].textContent?.trim()).toBe("");
  });

  it("caps auto-sized column widths at the max column width", async () => {
    const { container } = mount();
    const tpl = () => rows(container)[1].style.gridTemplateColumns;
    expect(tpl()).toContain("420px");
    settings.set("maxColumnWidth", 150);
    await tick();
    expect(tpl()).not.toContain("420px");
    expect(tpl()).toContain("150px");
  });
});

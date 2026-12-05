import { describe, expect, it } from "vitest";
import { render } from "@testing-library/svelte";
import Input from "./Input.svelte";

// macOS turns on spelling correction and auto-capitalization in WebKit text
// fields, which rewrote "natidb" to "Natidb" in the connection dialog. Every
// text field in the app holds technical text (hosts, users, SQL, filters), so
// each one opts out.
const sources = import.meta.glob("/src/**/*.svelte", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const NON_TEXT = /type="(checkbox|radio|range|number|color|file)"/;

describe("text fields opt out of macOS autocorrect", () => {
  it("Input disables autocorrect, auto-capitalization and spell checking", () => {
    const { container } = render(Input, { props: { label: "Username", value: "" } });
    const input = container.querySelector("input")!;
    expect(input.getAttribute("autocorrect")).toBe("off");
    expect(input.getAttribute("autocapitalize")).toBe("off");
    expect(input.getAttribute("spellcheck")).toBe("false");
  });

  it("a caller can still turn spell checking back on", () => {
    const { container } = render(Input, { props: { label: "Notes", value: "", spellcheck: true } });
    expect(container.querySelector("input")!.getAttribute("spellcheck")).toBe("true");
  });

  it("every raw text <input> in the UI carries the same opt-outs", () => {
    const missing: string[] = [];
    for (const [file, src] of Object.entries(sources)) {
      if (file.endsWith(".test.svelte")) continue;
      for (const tag of src.match(/<input\b[\s\S]*?\/>/g) ?? []) {
        if (NON_TEXT.test(tag)) continue;
        for (const attr of ['autocorrect="off"', 'autocapitalize="off"', 'spellcheck="false"']) {
          if (!tag.includes(attr)) missing.push(`${file}: ${attr}`);
        }
      }
    }
    expect(missing).toEqual([]);
  });
});

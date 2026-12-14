import { describe, expect, it } from "vitest";
import { fireEvent, render, screen } from "@testing-library/svelte";
import IconButton from "./IconButton.svelte";
import DialogHarness from "./DialogHarness.test.svelte";

describe("Dialog", () => {
  it("focuses the first control, traps Tab, closes on Escape and restores focus", async () => {
    render(DialogHarness);
    const opener = screen.getByRole("button", { name: "Open" });
    opener.focus();
    await fireEvent.click(opener);
    const first = await screen.findByLabelText("First");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Close" }));
    const last = screen.getByRole("button", { name: "Done" });
    last.focus();
    await fireEvent.keyDown(last, { key: "Tab" });
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Close" }));
    await fireEvent.keyDown(document.activeElement!, { key: "Tab", shiftKey: true });
    expect(document.activeElement).toBe(last);
    expect(first).toBeTruthy();
    await fireEvent.keyDown(last, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(opener);
  });
});

describe("IconButton", () => {
  const kid = (() => {}) as never;
  it("keeps the plain look by default", () => {
    render(IconButton, { label: "Plain", children: kid });
    expect(screen.getByRole("button", { name: "Plain" }).classList.contains("primary")).toBe(false);
  });

  it("has a primary (accent) variant", () => {
    render(IconButton, { label: "Go", variant: "primary", children: kid });
    expect(screen.getByRole("button", { name: "Go" }).classList.contains("primary")).toBe(true);
  });

  it("a disabled primary button stays disabled", () => {
    render(IconButton, { label: "Off", variant: "primary", disabled: true, children: kid });
    expect((screen.getByRole("button", { name: "Off" }) as HTMLButtonElement).disabled).toBe(true);
  });
});

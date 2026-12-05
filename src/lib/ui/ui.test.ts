import { describe, expect, it } from "vitest";
import { fireEvent, render, screen } from "@testing-library/svelte";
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

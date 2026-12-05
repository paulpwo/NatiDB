/* The save flow behind the toolbar's Save button: preview first, apply only on Confirm. */
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import EditBar from "../workspace/EditBar.svelte";

const statements = ["UPDATE \"t\" SET \"note\" = 'a''b' WHERE \"id\" = 1", "DELETE FROM \"t\" WHERE \"id\" = 2"];

function setup(count = 2, confirmResult: string | null = null) {
  const loadPreview = vi.fn(async () => statements);
  const onConfirm = vi.fn(async () => confirmResult);
  const view = render(EditBar, { props: { count, loadPreview, onConfirm } });
  const save = () => (view.component as unknown as { save: () => Promise<void> }).save();
  return { loadPreview, onConfirm, save, ...view };
}

describe("EditBar save flow", () => {
  it("renders nothing until save() is called", () => {
    setup(3);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.queryByRole("button")).toBeNull();
  });

  it("does nothing without pending changes", async () => {
    const { save, loadPreview } = setup(0);
    await save();
    expect(loadPreview).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("previews the exact statements and sends nothing until Confirm", async () => {
    const { loadPreview, onConfirm, save } = setup();
    await save();
    const dialog = await screen.findByRole("dialog");
    expect(loadPreview).toHaveBeenCalledTimes(1);
    for (const s of statements) expect(dialog.textContent).toContain(s);
    expect(onConfirm).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    await waitFor(() => expect(onConfirm).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("Cancel closes the preview and applies nothing", async () => {
    const { onConfirm, save } = setup();
    await save();
    await screen.findByRole("dialog");
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(onConfirm).not.toHaveBeenCalled();
  });

  it("keeps the dialog open and shows the message when the apply fails", async () => {
    const { onConfirm, save } = setup(2, "Statement 2 failed: duplicate key");
    await save();
    await screen.findByRole("dialog");
    await fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("duplicate key"));
    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("dialog")).toBeTruthy();
  });

  it("reports a preview failure through the bindable error without opening the dialog", async () => {
    const loadPreview = vi.fn(async () => {
      throw new Error("table has no primary key");
    });
    const error = vi.fn();
    const view = render(EditBar, { props: { count: 1, loadPreview, onConfirm: vi.fn(), get error() { return null; }, set error(v: string | null) { error(v); } } });
    await (view.component as unknown as { save: () => Promise<void> }).save();
    await waitFor(() => expect(error).toHaveBeenLastCalledWith("table has no primary key"));
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

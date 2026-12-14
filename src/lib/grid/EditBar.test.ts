/* The save flow behind the toolbar's Save button: preview first, apply only on Confirm. */
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { tick } from "svelte";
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

  it("shows a preview failure inside the dialog and keeps Confirm disabled", async () => {
    const loadPreview = vi.fn(async () => {
      throw new Error("table has no primary key");
    });
    const onConfirm = vi.fn(async () => null);
    const view = render(EditBar, { props: { count: 1, loadPreview, onConfirm } });
    await (view.component as unknown as { save: () => Promise<void> }).save();
    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("table has no primary key"));
    expect(screen.getByRole("dialog")).toBeTruthy();
    const confirm = screen.getByRole("button", { name: "Confirm" }) as HTMLButtonElement;
    expect(confirm.disabled).toBe(true);
    expect(onConfirm).not.toHaveBeenCalled();
  });

  it("opens the dialog before the preview resolves, with Confirm disabled until it arrives", async () => {
    let resolve!: (s: string[]) => void;
    const loadPreview = vi.fn(() => new Promise<string[]>((r) => (resolve = r)));
    const onConfirm = vi.fn(async () => null);
    const view = render(EditBar, { props: { count: 2, loadPreview, onConfirm } });
    const pending = (view.component as unknown as { save: () => Promise<void> }).save();
    await tick();
    // The preview is still pending, yet the dialog is already on screen.
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(screen.getByRole("status").textContent).toMatch(/loading/i);
    const confirm = screen.getByRole("button", { name: "Confirm" }) as HTMLButtonElement;
    expect(confirm.disabled).toBe(true);
    resolve(statements);
    await pending;
    await waitFor(() => expect(confirm.disabled).toBe(false));
    expect(screen.getByRole("dialog").textContent).toContain(statements[0]);
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("Cancel while the preview loads closes the dialog and ignores the late result", async () => {
    let resolve!: (s: string[]) => void;
    const loadPreview = vi.fn(() => new Promise<string[]>((r) => (resolve = r)));
    const view = render(EditBar, { props: { count: 1, loadPreview, onConfirm: vi.fn(async () => null) } });
    const pending = (view.component as unknown as { save: () => Promise<void> }).save();
    await tick();
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    resolve(statements);
    await pending;
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

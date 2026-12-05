import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import UpdatePrompt from "./UpdatePrompt.svelte";
import { UpdateService, type UpdateHandle } from "./service.svelte";

function make(handle: UpdateHandle | null) {
  const store = { getItem: () => null, setItem: () => {} };
  return new UpdateService({ check: async () => handle, relaunch: async () => {} }, store, () => 1, async () => {});
}
const upd = (over: Partial<UpdateHandle> = {}): UpdateHandle => ({
  version: "0.2.0",
  currentVersion: "0.1.0",
  body: "Fixed things",
  downloadAndInstall: vi.fn(async () => {}),
  ...over,
});

describe("UpdatePrompt", () => {
  it("renders nothing when there is no update", () => {
    render(UpdatePrompt, { service: make(null) });
    expect(screen.queryByText(/is available/)).toBeNull();
  });

  it("shows versions, notes and the three buttons without downloading", async () => {
    const u = upd();
    const svc = make(u);
    await svc.checkManual();
    render(UpdatePrompt, { service: svc });
    expect(screen.getByText("NatiDB 0.2.0 is available")).toBeTruthy();
    expect(screen.getByText(/0\.1\.0/)).toBeTruthy();
    expect(screen.getByText("Fixed things")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Download and install" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Later" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Skip this version" })).toBeTruthy();
    expect(u.downloadAndInstall).not.toHaveBeenCalled();
  });

  it("downloads on click and then offers Restart now", async () => {
    const u = upd();
    const svc = make(u);
    await svc.checkManual();
    render(UpdatePrompt, { service: svc });
    await fireEvent.click(screen.getByRole("button", { name: "Download and install" }));
    expect(u.downloadAndInstall).toHaveBeenCalledTimes(1);
    expect(await screen.findByRole("button", { name: "Restart now" })).toBeTruthy();
  });

  it("shows the error with Retry", async () => {
    const svc = make(upd({ downloadAndInstall: vi.fn().mockRejectedValue(new Error("boom")) }));
    await svc.checkManual();
    render(UpdatePrompt, { service: svc });
    await fireEvent.click(screen.getByRole("button", { name: "Download and install" }));
    expect(await screen.findByText(/boom/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Retry" })).toBeTruthy();
  });
});

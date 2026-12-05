import { describe, expect, it, vi, beforeEach } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { execute, toAppError, listConnections } from "./index";
import type { StatementResult } from "./types";

describe("api wrappers", () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it("passes camelCase args to the matching snake_case command", async () => {
    invoke.mockResolvedValue([]);
    await execute("s1", "select 1", 200);
    expect(invoke).toHaveBeenCalledWith("execute", {
      sessionId: "s1",
      sql: "select 1",
      pageSize: 200,
      continueOnError: false,
    });
  });

  it("normalizes rejections to AppError", async () => {
    invoke.mockImplementation(() => Promise.reject({ code: "not_implemented", message: "nope" }));
    const err = await listConnections().then(
      () => null,
      (e: unknown) => e,
    );
    expect(err).toStrictEqual({ code: "not_implemented", message: "nope" });
    expect(toAppError("boom")).toEqual({ code: "other", message: "boom" });
  });

  it("types discriminate statement results by kind", () => {
    const r: StatementResult = { kind: "error", sql: "x", message: "m" };
    expect(r.kind === "error" && r.message).toBe("m");
  });
});

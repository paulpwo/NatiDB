import { beforeEach, describe, expect, it, vi } from "vitest";

const meta = vi.hoisted(() => ({ completionSchema: vi.fn() }));
vi.mock("../api/meta", () => meta);

import { forgetCompletionSchema, loadCompletionSchema, toSqlSchema } from "./completion";

const schema = {
  tables: [
    { schema: "public", name: "users", columns: ["id", "email"] },
    { schema: "audit", name: "users", columns: ["id", "who"] },
    { schema: null, name: "t", columns: ["a"] },
  ],
};

describe("completion schema cache", () => {
  beforeEach(() => {
    meta.completionSchema.mockReset();
    forgetCompletionSchema("s1");
    forgetCompletionSchema("s2");
  });

  it("fetches once per session and serves the cache afterwards", async () => {
    meta.completionSchema.mockResolvedValue(schema);
    await loadCompletionSchema("s1");
    await loadCompletionSchema("s1");
    await loadCompletionSchema("s2");
    expect(meta.completionSchema).toHaveBeenCalledTimes(2);
    expect(meta.completionSchema).toHaveBeenCalledWith("s1", null);
  });

  it("caches per session and database", async () => {
    meta.completionSchema.mockResolvedValue(schema);
    await loadCompletionSchema("s1", false, "dev");
    await loadCompletionSchema("s1", false, "prod");
    await loadCompletionSchema("s1", false, "dev");
    expect(meta.completionSchema).toHaveBeenCalledTimes(2);
    expect(meta.completionSchema).toHaveBeenCalledWith("s1", "dev");
    expect(meta.completionSchema).toHaveBeenCalledWith("s1", "prod");
    // Forgetting a session drops every database of it.
    forgetCompletionSchema("s1");
    await loadCompletionSchema("s1", false, "dev");
    expect(meta.completionSchema).toHaveBeenCalledTimes(3);
  });

  it("refetches on refresh", async () => {
    meta.completionSchema.mockResolvedValueOnce({ tables: [] }).mockResolvedValueOnce(schema);
    expect((await loadCompletionSchema("s1")).tables).toHaveLength(0);
    expect((await loadCompletionSchema("s1", true)).tables).toHaveLength(3);
    expect((await loadCompletionSchema("s1")).tables).toHaveLength(3);
  });

  it("does not cache a failure", async () => {
    meta.completionSchema.mockRejectedValueOnce(new Error("down")).mockResolvedValueOnce(schema);
    await expect(loadCompletionSchema("s1")).rejects.toThrow("down");
    await vi.waitFor(async () => expect((await loadCompletionSchema("s1")).tables).toHaveLength(3));
  });
});

describe("toSqlSchema", () => {
  it("indexes tables by bare and schema-qualified name and merges columns", () => {
    expect(toSqlSchema(schema)).toEqual({
      users: ["id", "email", "who"],
      "public.users": ["id", "email"],
      "audit.users": ["id", "who"],
      t: ["a"],
    });
  });
});

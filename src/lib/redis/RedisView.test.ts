import { describe, expect, it, vi, beforeEach } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const { redisScan, redisGet, redisCommand, ensureSession } = vi.hoisted(() => ({
  redisScan: vi.fn(),
  redisGet: vi.fn(),
  redisCommand: vi.fn(),
  ensureSession: vi.fn(),
}));

vi.mock("../api", () => ({
  redisScan,
  redisGet,
  redisCommand,
  toAppError: (e: unknown) => (e && typeof e === "object" && "message" in e ? e : { code: "other", message: String(e) }),
}));
vi.mock("../state/sessions.svelte", () => ({ sessions: { ensureSession } }));

import RedisView from "./RedisView.svelte";

const page = (keys: { key: string; kind: string; ttl: number }[], cursor = "0") => ({ cursor, keys });

beforeEach(() => {
  for (const m of [redisScan, redisGet, redisCommand, ensureSession]) m.mockReset();
  ensureSession.mockResolvedValue({ sessionId: "s1", connectionId: "c1", engine: "redis", serverVersion: "7.2.6" });
});

describe("RedisView", () => {
  it("opens the session, lists keys with type and ttl, and shows a selected value", async () => {
    redisScan.mockResolvedValue(
      page([
        { key: "user:1", kind: "hash", ttl: -1 },
        { key: "cache:a", kind: "string", ttl: 90 },
      ]),
    );
    redisGet.mockResolvedValue({ kind: "hash", entries: [["name", "Ana"]], total: 1 });

    render(RedisView, { connectionId: "c1" });

    await screen.findByText("user:1");
    expect(ensureSession).toHaveBeenCalledWith("c1");
    expect(redisScan).toHaveBeenCalledWith("s1", "*", "0", 500);
    expect(screen.getByText("1m")).toBeTruthy();

    await fireEvent.click(screen.getByText("user:1"));
    await screen.findByText("Ana");
    expect(redisGet).toHaveBeenCalledWith("s1", "user:1");
    expect(screen.getByText("Field")).toBeTruthy();
  });

  it("pretty prints string values that are JSON", async () => {
    redisScan.mockResolvedValue(page([{ key: "doc", kind: "string", ttl: -1 }]));
    redisGet.mockResolvedValue({ kind: "string", value: '{"a":1}' });
    render(RedisView, { connectionId: "c1" });
    await fireEvent.click(await screen.findByText("doc"));
    await screen.findByText("JSON");
    expect(document.querySelector("pre.text")?.textContent).toBe('{\n  "a": 1\n}');
    await fireEvent.click(screen.getByText("Raw"));
    expect(document.querySelector("pre.text")?.textContent).toBe('{"a":1}');
  });

  it("filters with a debounced SCAN pattern", async () => {
    redisScan.mockResolvedValue(page([]));
    render(RedisView, { connectionId: "c1" });
    await waitFor(() => expect(redisScan).toHaveBeenCalledTimes(1));
    vi.useFakeTimers();
    try {
      await fireEvent.input(screen.getByLabelText("Filter keys"), { target: { value: "user:*" } });
      expect(redisScan).toHaveBeenCalledTimes(1);
      await vi.advanceTimersByTimeAsync(350);
    } finally {
      vi.useRealTimers();
    }
    expect(redisScan).toHaveBeenLastCalledWith("s1", "user:*", "0", 500);
  });

  it("loads the next SCAN page with the returned cursor", async () => {
    redisScan
      .mockResolvedValueOnce(page([{ key: "k1", kind: "string", ttl: -1 }], "17"))
      .mockResolvedValue(page([{ key: "k2", kind: "string", ttl: -1 }], "0"));
    render(RedisView, { connectionId: "c1" });
    await screen.findByText("k2");
    expect(redisScan).toHaveBeenNthCalledWith(2, "s1", "*", "17", 500);
    expect(screen.getByText("k1")).toBeTruthy();
    expect(screen.queryByText("Load more")).toBeNull();
  });

  it("runs console commands, renders the reply and recalls history with the arrow keys", async () => {
    redisScan.mockResolvedValue(page([]));
    redisCommand.mockResolvedValueOnce("OK").mockResolvedValueOnce({ error: "ERR nope" });
    render(RedisView, { connectionId: "c1" });
    const input = (await screen.findByLabelText("Redis command")) as HTMLInputElement;

    await fireEvent.input(input, { target: { value: "SET a 1" } });
    await fireEvent.keyDown(input, { key: "Enter" });
    await screen.findByText('"OK"');
    expect(redisCommand).toHaveBeenCalledWith("s1", "SET a 1");
    // A write refreshes the key list.
    await waitFor(() => expect(redisScan).toHaveBeenCalledTimes(2));

    await fireEvent.input(input, { target: { value: "BAD" } });
    await fireEvent.keyDown(input, { key: "Enter" });
    await screen.findByText("(error) ERR nope");

    await fireEvent.keyDown(input, { key: "ArrowUp" });
    expect(input.value).toBe("BAD");
    await fireEvent.keyDown(input, { key: "ArrowUp" });
    expect(input.value).toBe("SET a 1");
    await fireEvent.keyDown(input, { key: "ArrowDown" });
    expect(input.value).toBe("BAD");
  });

  it("flags a string cut at 1 MiB with its real size", async () => {
    redisScan.mockResolvedValue(page([{ key: "big", kind: "string", ttl: -1 }]));
    redisGet.mockResolvedValue({ kind: "string", value: "x".repeat(10), truncated: true, totalLength: 5242880 });
    render(RedisView, { connectionId: "c1" });
    await fireEvent.click(await screen.findByText("big"));
    expect((await screen.findByRole("status")).textContent).toContain("Showing the first 1 MiB of 5,242,880");
    expect(screen.getByText("5,242,880")).toBeTruthy();
  });

  it("shows read_only refusals from the console clearly", async () => {
    redisScan.mockResolvedValue(page([{ key: "k", kind: "string", ttl: -1 }]));
    redisCommand.mockRejectedValue({ code: "read_only", message: "SET is blocked on a read-only connection" });
    render(RedisView, { connectionId: "c1" });
    await screen.findByText("k");
    const input = screen.getByRole("textbox", { name: /command/i });
    await fireEvent.input(input, { target: { value: "SET a 1" } });
    await fireEvent.keyDown(input, { key: "Enter" });
    await screen.findByText("(read-only connection) SET is blocked on a read-only connection");
  });

  it("shows the connect error and retries", async () => {
    ensureSession.mockRejectedValueOnce({ code: "database", message: "WRONGPASS" });
    redisScan.mockResolvedValue(page([{ key: "k", kind: "string", ttl: -1 }]));
    render(RedisView, { connectionId: "c1" });
    await screen.findByText("WRONGPASS");
    await fireEvent.click(screen.getByText("Try again"));
    await screen.findByText("k");
  });

  it("virtualizes a large key list", async () => {
    const many = Array.from({ length: 5000 }, (_, i) => ({ key: `k${i}`, kind: "string", ttl: -1 }));
    redisScan.mockResolvedValue(page(many));
    render(RedisView, { connectionId: "c1" });
    await screen.findByText("k0");
    expect(document.querySelectorAll('[role="option"]').length).toBeLessThan(60);
    expect(screen.getByText("5,000 keys")).toBeTruthy();
  });
});

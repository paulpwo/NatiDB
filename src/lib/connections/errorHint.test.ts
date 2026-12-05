import { describe, expect, it } from "vitest";
import { errorHint } from "./errorHint";

describe("errorHint", () => {
  it("flags a non-PostgreSQL port (the MySQL tunnel case)", () => {
    const msg = "database error: could not connect to localhost:3308: encountered unexpected or invalid data";
    expect(errorHint("postgres", msg)).toBe("This port does not speak PostgreSQL. Is it a MySQL/MariaDB port?");
  });

  it("flags a non-MySQL port for mysql and mariadb", () => {
    for (const engine of ["mysql", "mariadb"] as const) {
      expect(errorHint(engine, "malformed packet")).toMatch(/does not speak MySQL\/MariaDB/);
    }
  });

  it("flags a non-Redis port", () => {
    expect(errorHint("redis", "Protocol error: invalid bulk length")).toMatch(/does not speak Redis/);
  });

  it("explains timeouts for any network engine", () => {
    const hint = "The server did not answer. If you use a tunnel, check that its destination is reachable.";
    expect(errorHint("postgres", "connection timed out")).toBe(hint);
    expect(errorHint("mysql", "Timeout while connecting")).toBe(hint);
  });

  it("explains a refused connection", () => {
    expect(errorHint("postgres", "Connection refused (os error 61)")).toMatch(/Nothing is listening/);
  });

  it("stays silent for ordinary errors, SQLite and empty messages", () => {
    expect(errorHint("postgres", "password authentication failed for user x")).toBeNull();
    expect(errorHint("sqlite", "unexpected end of file")).toBeNull();
    expect(errorHint("mysql", "")).toBeNull();
    expect(errorHint("mysql", null)).toBeNull();
  });
});

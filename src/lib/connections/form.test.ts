import { describe, expect, it } from "vitest";
import { conn } from "./fixtures";
import {
  buildSecrets,
  changeEngine,
  draftFromConfig,
  isValidHex,
  newDraft,
  toConfig,
  validate,
} from "./form";

describe("newDraft / changeEngine", () => {
  it("starts as PostgreSQL with its default port", () => {
    const d = newDraft();
    expect(d.config.engine).toBe("postgres");
    expect(d.config.port).toBe(5432);
    expect(d.config.id).toBe("");
  });

  it("switching engine moves the port only while it is still the default", () => {
    const d = newDraft();
    changeEngine(d, "mysql");
    expect(d.config.port).toBe(3306);
    changeEngine(d, "redis");
    expect(d.config.port).toBe(6379);
    expect(d.config.redisDb).toBe(0);
    d.config.port = 7000;
    changeEngine(d, "postgres");
    expect(d.config.port).toBe(7000);
  });

  it("sqlite drops host/port, redis keeps a db index", () => {
    const d = newDraft();
    changeEngine(d, "sqlite");
    expect(d.config.host).toBe("");
    expect(d.config.port).toBe(0);
    expect(d.config.redisDb).toBeNull();
  });
});

describe("validate", () => {
  it("accepts a complete network connection", () => {
    const d = newDraft();
    d.config.name = "Local";
    d.config.host = "localhost";
    expect(validate(d)).toEqual({});
  });

  it("requires name, host and a valid port", () => {
    const d = newDraft();
    d.config.host = "";
    d.config.port = 70000;
    expect(validate(d)).toMatchObject({ name: expect.any(String), host: expect.any(String), port: expect.any(String) });
  });

  it("sqlite needs a file instead of host and port", () => {
    const d = newDraft();
    changeEngine(d, "sqlite");
    d.config.name = "File";
    expect(Object.keys(validate(d))).toEqual(["sqlitePath"]);
    d.config.sqlitePath = "/tmp/a.db";
    expect(validate(d)).toEqual({});
  });

  it("redis db index must be 0-255", () => {
    const d = newDraft();
    changeEngine(d, "redis");
    d.config.name = "R";
    d.config.host = "h";
    d.config.redisDb = 300;
    expect(validate(d)).toHaveProperty("redisDb");
    d.config.redisDb = 3;
    expect(validate(d)).toEqual({});
  });

  it("ssh needs host, user and a key file for key auth", () => {
    const d = newDraft();
    d.config.name = "S";
    d.config.host = "db";
    d.ssh.enabled = true;
    expect(Object.keys(validate(d)).sort()).toEqual(["sshHost", "sshUser"]);
    d.ssh.host = "bastion";
    d.ssh.username = "me";
    d.ssh.authKind = "keyFile";
    expect(validate(d)).toHaveProperty("sshKeyPath");
    d.ssh.keyPath = "/home/me/.ssh/id";
    expect(validate(d)).toEqual({});
  });

  it("tls client certificate and key go together; verify-ca needs a CA", () => {
    const d = newDraft();
    d.config.name = "T";
    d.config.host = "db";
    d.config.tls.clientCertPath = "/c.pem";
    expect(validate(d)).toHaveProperty("tlsClientKey");
    d.config.tls.clientKeyPath = "/k.pem";
    expect(validate(d)).toEqual({});
    d.config.tls.mode = "verifyCa";
    expect(validate(d)).toHaveProperty("tlsCa");
  });

  it("checks custom colors", () => {
    expect(isValidHex("#e5484d")).toBe(true);
    expect(isValidHex("e5484d")).toBe(false);
    expect(isValidHex("#fff")).toBe(false);
    const d = newDraft();
    d.config.name = "C";
    d.config.host = "h";
    d.config.color = "red";
    expect(validate(d)).toHaveProperty("color");
  });
});

describe("toConfig", () => {
  it("trims, nulls empty optionals and strips unused ssh/tls parts", () => {
    const d = newDraft();
    d.config.name = "  Prod  ";
    d.config.host = " db.example.com ";
    d.config.database = "";
    d.config.username = " app ";
    d.config.folder = "  ";
    const c = toConfig(d);
    expect(c).toMatchObject({ name: "Prod", host: "db.example.com", database: null, username: "app", folder: null, ssh: null });
  });

  it("builds the ssh block from the chosen auth", () => {
    const d = newDraft();
    d.ssh = { enabled: true, host: "b", port: 22, username: "u", authKind: "keyFile", keyPath: "/k" };
    expect(toConfig(d).ssh).toEqual({ host: "b", port: 22, username: "u", auth: { kind: "keyFile", path: "/k" } });
    d.ssh.authKind = "agent";
    expect(toConfig(d).ssh?.auth).toEqual({ kind: "agent" });
  });

  it("sqlite drops ssh, tls becomes disabled and host/port are neutral", () => {
    const d = newDraft();
    changeEngine(d, "sqlite");
    d.config.sqlitePath = " /x.db ";
    d.ssh.enabled = true;
    const c = toConfig(d);
    expect(c).toMatchObject({ sqlitePath: "/x.db", host: "", port: 0, ssh: null });
    expect(c.tls.mode).toBe("disable");
  });

  it("round-trips an existing connection through the draft", () => {
    const original = conn({
      id: "abc",
      name: "X",
      color: "#e5484d",
      ssh: { host: "b", port: 2222, username: "u", auth: { kind: "password" } },
    });
    expect(toConfig(draftFromConfig(original))).toEqual(original);
  });
});

describe("buildSecrets (None keeps, empty string deletes)", () => {
  it("sends nothing when no secret field was touched", () => {
    expect(buildSecrets(newDraft())).toEqual({});
  });

  it("sends typed values and ignores untouched ones", () => {
    const d = newDraft();
    d.secrets.password = { value: "pw", touched: true, clear: false };
    expect(buildSecrets(d)).toEqual({ password: "pw" });
  });

  it("an explicit clear sends the empty string", () => {
    const d = newDraft();
    d.secrets.password = { value: "ignored", touched: true, clear: true };
    expect(buildSecrets(d)).toEqual({ password: "" });
  });

  it("a field emptied without clear keeps the stored value", () => {
    const d = newDraft();
    d.secrets.password = { value: "", touched: true, clear: false };
    expect(buildSecrets(d)).toEqual({});
  });

  it("ssh secrets follow the selected auth and are skipped when ssh is off", () => {
    const d = newDraft();
    d.secrets.sshPassword = { value: "sp", touched: true, clear: false };
    d.secrets.sshKeyPassphrase = { value: "kp", touched: true, clear: false };
    expect(buildSecrets(d)).toEqual({});
    d.ssh.enabled = true;
    expect(buildSecrets(d)).toEqual({ sshPassword: "sp" });
    d.ssh.authKind = "keyFile";
    expect(buildSecrets(d)).toEqual({ sshKeyPassphrase: "kp" });
    d.ssh.authKind = "agent";
    expect(buildSecrets(d)).toEqual({});
  });

  it("sqlite never sends a password", () => {
    const d = newDraft();
    changeEngine(d, "sqlite");
    d.secrets.password = { value: "pw", touched: true, clear: false };
    expect(buildSecrets(d)).toEqual({});
  });
});

/* Pure helpers for the Redis browser: filters, TTL labels, JSON detection and reply rendering. */

const GLOB_CHARS = /[*?[\]]/;

/** Key filter -> SCAN MATCH pattern. Plain text matches anywhere; explicit globs pass through. */
export function globPattern(input: string): string {
  const text = input.trim();
  if (!text) return "*";
  return GLOB_CHARS.test(text) ? text : `*${text}*`;
}

/** Compact TTL label for the key list. -1 = no expiry, -2 = key vanished. */
export function formatTtl(seconds: number): string {
  if (seconds === -1) return "\u2014";
  if (seconds < 0) return "gone";
  if (seconds < 60) return `${seconds}s`;
  if (seconds < 3600) return `${Math.floor(seconds / 60)}m`;
  if (seconds < 86400) return `${Math.floor(seconds / 3600)}h`;
  return `${Math.floor(seconds / 86400)}d`;
}

/** Pretty JSON when the text is a JSON object or array, otherwise null. */
export function tryPrettyJson(text: string): string | null {
  const t = text.trim();
  if (!(t.startsWith("{") || t.startsWith("["))) return null;
  try {
    const parsed: unknown = JSON.parse(t);
    return parsed !== null && typeof parsed === "object" ? JSON.stringify(parsed, null, 2) : null;
  } catch {
    return null;
  }
}

/** Server errors arrive as `{ error }` (see RedisClient::command). */
export function isErrorReply(value: unknown): value is { error: string } {
  if (value === null || typeof value !== "object" || Array.isArray(value)) return false;
  const keys = Object.keys(value);
  return keys.length === 1 && keys[0] === "error" && typeof (value as { error: unknown }).error === "string";
}

/** redis-cli style rendering of a reply. */
export function formatReply(value: unknown): string {
  if (value === null || value === undefined) return "(nil)";
  if (isErrorReply(value)) return `(error) ${value.error}`;
  if (typeof value === "number") return `(integer) ${value}`;
  if (typeof value === "boolean") return value ? "(true)" : "(false)";
  if (typeof value === "string") return JSON.stringify(value);
  if (Array.isArray(value)) {
    if (value.length === 0) return "(empty array)";
    return value
      .map((item, i) => {
        const prefix = `${i + 1})`;
        const body = formatReply(item).split("\n");
        // Continuation lines of nested replies align under the first line's text.
        const pad = " ".repeat(prefix.length + 1);
        return [`${prefix} ${body[0]}`, ...body.slice(1).map((l) => pad + l)].join("\n");
      })
      .join("\n");
  }
  const entries = Object.entries(value as Record<string, unknown>);
  if (entries.length === 0) return "(empty map)";
  return entries.map(([k, v]) => `${k}: ${formatReply(v)}`).join("\n");
}

const READ_ONLY = new Set([
  "GET", "MGET", "EXISTS", "TYPE", "TTL", "PTTL", "STRLEN", "KEYS", "SCAN", "DBSIZE", "PING", "INFO",
  "LRANGE", "LLEN", "LINDEX", "HGET", "HGETALL", "HKEYS", "HVALS", "HLEN", "HMGET", "HSCAN",
  "SMEMBERS", "SCARD", "SISMEMBER", "SSCAN", "ZRANGE", "ZCARD", "ZSCORE", "ZRANK", "ZSCAN",
  "XLEN", "XRANGE", "XREVRANGE", "OBJECT", "MEMORY", "CONFIG", "TIME", "ECHO",
]);

/** True for lines that cannot change data, so the browser needs no refresh afterwards. */
export function isReadOnlyLine(line: string): boolean {
  const name = line.trim().split(/\s+/)[0]?.toUpperCase() ?? "";
  return name === "" || READ_ONLY.has(name);
}

import { call } from "./invoke";
import type { RedisScan, RedisValue } from "./types";

export const redisScan = (sessionId: string, pattern: string, cursor: string, count: number) =>
  call<RedisScan>("redis_scan", { sessionId, pattern, cursor, count });

export const redisGet = (sessionId: string, key: string) =>
  call<RedisValue>("redis_get", { sessionId, key });

/** Returns the RESP reply as JSON. */
export const redisCommand = (sessionId: string, line: string) =>
  call<unknown>("redis_command", { sessionId, line });

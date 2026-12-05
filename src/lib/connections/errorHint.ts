/*
 * Maps a driver error to a friendly hint. Wrong-protocol errors surface as cryptic parser
 * messages, so we recognise the usual ones per engine. Pure, so it is easy to test.
 */
import type { Engine } from "../api/types";

const TIMEOUT = /time(d)?[ -]?out/i;
const REFUSED = /connection refused|actively refused/i;
const POSTGRES_PROTOCOL = /unexpected|invalid data|message type|invalid message|protocol/i;
const MYSQL_PROTOCOL = /packet|malformed|unexpected|invalid protocol|http\/|invalid data/i;
const REDIS_PROTOCOL = /protocol|unexpected|invalid (bulk|multibulk|length)|parse|malformed/i;

export function errorHint(engine: Engine, message: string | null | undefined): string | null {
  if (!message || engine === "sqlite") return null;
  if (TIMEOUT.test(message)) {
    return "The server did not answer. If you use a tunnel, check that its destination is reachable.";
  }
  if (REFUSED.test(message)) {
    return "Nothing is listening on that host and port. Check the address and that the tunnel is up.";
  }
  if (engine === "postgres" && POSTGRES_PROTOCOL.test(message)) {
    return "This port does not speak PostgreSQL. Is it a MySQL/MariaDB port?";
  }
  if ((engine === "mysql" || engine === "mariadb") && MYSQL_PROTOCOL.test(message)) {
    return "This port does not speak MySQL/MariaDB. Is it a PostgreSQL or Redis port?";
  }
  if (engine === "redis" && REDIS_PROTOCOL.test(message)) {
    return "This port does not speak Redis. Is it a MySQL/MariaDB or PostgreSQL port?";
  }
  return null;
}

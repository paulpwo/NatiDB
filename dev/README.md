# Dev services

Throwaway databases and an SSH bastion for integration tests. Bound to 127.0.0.1 only.

```sh
dev/gen-certs.sh   # CA + server + client certificates into dev/certs (gitignored)
dev/gen-ssh.sh     # test SSH keys into dev/ssh (gitignored)
docker compose -f dev/docker-compose.yml up -d
NATIDB_IT=1 cargo test --workspace    # integration tests are skipped without NATIDB_IT=1
docker compose -f dev/docker-compose.yml down -v
```

## Services and fixed credentials

| Service | Host port | Database | User | Password |
|---|---|---|---|---|
| mysql 8.4 | 13306 | natidb | natidb (root: root) | natidb |
| mariadb 11 | 13307 | natidb | natidb (root: root) | natidb |
| postgres 17 | 15432 | natidb | natidb | natidb |
| postgres 17 with TLS | 15433 | natidb | natidb | natidb |
| redis 7 | 16379 | db 0 | (none) | natidb |
| SSH bastion | 12222 | | natidb | natidb |

The MySQL and MariaDB root password is `natidb`.

### TLS (postgres :15433)

`dev/certs/ca.crt` signs both certificates. The server certificate covers `localhost`, `127.0.0.1` and `postgres-tls`, so `verify-full` works against `localhost`. `client.crt` / `client.key` (CN `natidb`) are provided for client-certificate tests; the server accepts connections without one.

### SSH bastion (:12222)

Accepts, for user `natidb`: password `natidb`, key `dev/ssh/id_ed25519` (no passphrase), and key `dev/ssh/id_ed25519_pass` (passphrase `natidb`). TCP forwarding is on. From the bastion the other services answer by service name: `mysql:3306`, `mariadb:3306`, `postgres:5432`, `postgres-tls:5432`, `redis:6379`.

```sh
ssh -i dev/ssh/id_ed25519 -p 12222 -L 23306:mysql:3306 -N natidb@127.0.0.1
```

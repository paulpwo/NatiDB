#!/usr/bin/env bash
# Generates a throwaway CA plus server and client certificates for the TLS test database.
# Output goes to dev/certs (gitignored). Safe to re-run: existing files are kept.
set -euo pipefail

DIR="$(cd "$(dirname "$0")" && pwd)/certs"
mkdir -p "$DIR"
cd "$DIR"

if [ -f ca.crt ] && [ -f server.crt ] && [ -f client.crt ]; then
  echo "certs already exist in $DIR"
  exit 0
fi

# CA
openssl genrsa -out ca.key 2048 2>/dev/null
openssl req -x509 -new -nodes -key ca.key -sha256 -days 3650 -subj "/CN=NatiDB Test CA" -out ca.crt

# Server (SANs cover the host port mapping and the compose service name)
openssl genrsa -out server.key 2048 2>/dev/null
openssl req -new -key server.key -subj "/CN=localhost" -out server.csr
cat > server.ext <<EOF
subjectAltName = DNS:localhost, DNS:postgres-tls, IP:127.0.0.1
extendedKeyUsage = serverAuth
EOF
openssl x509 -req -in server.csr -CA ca.crt -CAkey ca.key -CAcreateserial -out server.crt -days 3650 -sha256 -extfile server.ext 2>/dev/null

# Client (CN matches the database user)
openssl genrsa -out client.key 2048 2>/dev/null
openssl req -new -key client.key -subj "/CN=natidb" -out client.csr
echo "extendedKeyUsage = clientAuth" > client.ext
openssl x509 -req -in client.csr -CA ca.crt -CAkey ca.key -CAcreateserial -out client.crt -days 3650 -sha256 -extfile client.ext 2>/dev/null

rm -f server.csr client.csr server.ext client.ext ca.srl
chmod 644 ./*.crt ./*.key
echo "generated CA, server and client certificates in $DIR"

#!/usr/bin/env bash
# Generates the test SSH keys for the bastion into dev/ssh (gitignored). Safe to re-run.
#   id_ed25519       key without passphrase (authorized on the bastion)
#   id_ed25519_pass  same trust, protected by the passphrase "natidb"
set -euo pipefail

DIR="$(cd "$(dirname "$0")" && pwd)/ssh"
mkdir -p "$DIR"
cd "$DIR"

[ -f id_ed25519 ] || ssh-keygen -q -t ed25519 -N "" -C "natidb-test" -f id_ed25519
[ -f id_ed25519_pass ] || ssh-keygen -q -t ed25519 -N "natidb" -C "natidb-test-pass" -f id_ed25519_pass

# authorized_keys read by the bastion container
cat id_ed25519.pub id_ed25519_pass.pub > authorized_keys
chmod 600 id_ed25519 id_ed25519_pass
chmod 644 authorized_keys ./*.pub
echo "SSH test keys ready in $DIR"

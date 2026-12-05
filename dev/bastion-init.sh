#!/usr/bin/with-contenv bash
# Runs inside the bastion container at start: turn TCP forwarding on.
set -e
CFG=/config/sshd/sshd_config
for i in $(seq 1 30); do [ -f "$CFG" ] && break; sleep 1; done
sed -i -E 's/^#?\s*AllowTcpForwarding.*/AllowTcpForwarding yes/' "$CFG"
grep -q '^AllowTcpForwarding yes' "$CFG" || echo 'AllowTcpForwarding yes' >> "$CFG"
sed -i -E 's/^#?\s*GatewayPorts.*/GatewayPorts no/' "$CFG"

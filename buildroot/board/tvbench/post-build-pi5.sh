#!/bin/bash
set -eu
repo="$(cd "$(dirname "$0")/../../.." && pwd)"
keyring=${TVBENCH_RAUC_KEYRING:-${repo}/keys/dev/dev.crt}
if [ ! -f "${keyring}" ]; then
    echo "post-build-pi5: keyring ${keyring} not found" >&2
    exit 1
fi
install -D -m 0644 "${keyring}" "${TARGET_DIR}/etc/rauc/ca.pem"
mkdir -p "${TARGET_DIR}/etc/systemd/system/multi-user.target.wants"
ln -sf /usr/lib/systemd/system/rauc.service "${TARGET_DIR}/etc/systemd/system/multi-user.target.wants/rauc.service"
exit 0

#!/bin/bash
set -eu
repo="$(cd "$(dirname "$0")/../../.." && pwd)"
dev_cert="${repo}/keys/dev/dev.crt"
release="${TVBENCH_RELEASE:-0}"

fingerprint() {
    openssl x509 -outform DER -in "$1" | sha256sum | cut -d' ' -f1
}

if [ "${release}" = 1 ] && [ -z "${TVBENCH_RAUC_KEYRING:-}" ]; then
    echo "post-build-pi5: a release image needs TVBENCH_RAUC_KEYRING set to the production certificate" >&2
    exit 1
fi
keyring=${TVBENCH_RAUC_KEYRING:-${dev_cert}}
if [ ! -f "${keyring}" ]; then
    echo "post-build-pi5: keyring ${keyring} not found" >&2
    exit 1
fi
if [ "${release}" = 1 ] && [ "$(fingerprint "${keyring}")" = "$(fingerprint "${dev_cert}")" ]; then
    echo "post-build-pi5: a release image cannot trust the development certificate" >&2
    exit 1
fi
install -D -m 0644 "${keyring}" "${TARGET_DIR}/etc/rauc/ca.pem"
mkdir -p "${TARGET_DIR}/etc/systemd/system/multi-user.target.wants"
ln -sf /usr/lib/systemd/system/rauc.service "${TARGET_DIR}/etc/systemd/system/multi-user.target.wants/rauc.service"
exit 0

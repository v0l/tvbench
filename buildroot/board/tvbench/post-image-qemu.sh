#!/bin/bash
set -eu
BOARD_DIR="$(dirname "$0")/qemu"
cp "${BOARD_DIR}/tvbench.env" "${BINARIES_DIR}/tvbench.env"
ROOTPATH_TMP="$(mktemp -d)"
trap 'rm -rf "${ROOTPATH_TMP}"' EXIT
rm -rf "${BUILD_DIR}/genimage.tmp"
genimage \
    --rootpath "${ROOTPATH_TMP}" \
    --tmppath "${BUILD_DIR}/genimage.tmp" \
    --inputpath "${BINARIES_DIR}" \
    --outputpath "${BINARIES_DIR}" \
    --config "${BOARD_DIR}/genimage.cfg"

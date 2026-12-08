#!/bin/bash
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
release=raspios_lite_arm64-2026-12-05
name=2026-12-05-raspios-trixie-arm64-lite
base_url=https://downloads.raspberrypi.com/raspios_lite_arm64/images/$release
xz_sha256=995fcc1c74bc91003f861cc381847328ac2f9718bf9b3bcf972dbb11862f1a2b
cache=${TVBENCH_CACHE_DIR:-/mnt/data/tmp/tvbench-rpios}
out=${TVBENCH_IMAGE_OUT:-$repo/out/tvbench-rpios-pi5.img}
debs=${TVBENCH_DEB_DIR:-$repo/out/deb}
hostname=${TVBENCH_HOSTNAME:-tvbench}
grow_mb=${TVBENCH_GROW_MB:-1024}
mnt=$cache/mnt
work_img=$cache/work.img

die() { echo "build-debian-image: $*" >&2; exit 1; }

need() {
    command -v "$1" > /dev/null || die "missing tool $1: $2"
}

preflight() {
    [ "$(id -u)" = 0 ] || die "run as root on an arm64 or qemu-user capable builder, not on a desktop (sudo $0)"
    need losetup "util-linux"
    need systemd-nspawn "systemd-container"
    need resize2fs "e2fsprogs"
    need parted "parted"
    need xz "xz-utils"
    need curl "curl"
    if [ "$(uname -m)" != aarch64 ]; then
        [ -x /usr/bin/qemu-aarch64-static ] || die "missing /usr/bin/qemu-aarch64-static: install qemu-user-static and binfmt-support"
        grep -q '^enabled' /proc/sys/fs/binfmt_misc/qemu-aarch64 2> /dev/null \
            || grep -q . /proc/sys/fs/binfmt_misc/qemu-aarch64 2> /dev/null \
            || die "binfmt_misc has no qemu-aarch64 entry: install qemu-user-static or register it"
    fi
    [ -n "${TVBENCH_SSH_KEYS:-}" ] || die "set TVBENCH_SSH_KEYS to a public key file"
    [ -s "$TVBENCH_SSH_KEYS" ] || die "TVBENCH_SSH_KEYS $TVBENCH_SSH_KEYS is missing or empty"
    ls "$debs"/tvbench_*.deb "$debs"/tvbench-os_*.deb > /dev/null 2>&1 || die "no tvbench debs in $debs: run scripts/build-deb.sh on an arm64 host first"
}

fetch_base() {
    mkdir -p "$cache"
    local xz=$cache/$name.img.xz
    if [ ! -f "$xz" ]; then
        echo "download: about 536 MB from downloads.raspberrypi.com"
        curl -fL -C - -o "$xz.part" "$base_url/$name.img.xz"
        mv "$xz.part" "$xz"
    fi
    echo "$xz_sha256  $xz" | sha256sum -c - || die "sha256 of $xz does not match the published value"
}

cleanup() {
    set +e
    mountpoint -q "$mnt/boot/firmware" && umount "$mnt/boot/firmware"
    mountpoint -q "$mnt" && umount "$mnt"
    [ -n "${loop:-}" ] && losetup -d "$loop"
    loop=
}

make_copy() {
    mkdir -p "$(dirname "$out")" "$mnt"
    xz -dkc "$cache/$name.img.xz" > "$work_img"
    truncate -s +"${grow_mb}M" "$work_img"
    loop=$(losetup --find --show --partscan "$work_img")
    parted -s "$loop" resizepart 2 100%
    e2fsck -fy "${loop}p2" || [ $? -le 1 ]
    resize2fs "${loop}p2"
    mount "${loop}p2" "$mnt"
    mount "${loop}p1" "$mnt/boot/firmware"
}

in_root() {
    systemd-nspawn --quiet --directory="$mnt" --machine=tvbench-image \
        --bind-ro=/etc/resolv.conf:/etc/resolv.conf "$@"
}

customise() {
    if [ "$(uname -m)" != aarch64 ]; then
        install -m 0755 /usr/bin/qemu-aarch64-static "$mnt/usr/bin/qemu-aarch64-static"
    fi
    install -d "$mnt/root/debs"
    cp "$debs"/tvbench_*.deb "$debs"/tvbench-os_*.deb "$mnt/root/debs/"

    in_root /bin/bash -euo pipefail -c '
        export DEBIAN_FRONTEND=noninteractive
        apt-get update
        apt-get install -y /root/debs/tvbench_*.deb /root/debs/tvbench-os_*.deb
        apt-get clean
    '

    echo "$hostname" > "$mnt/etc/hostname"
    sed -i "s/127.0.1.1.*/127.0.1.1\t$hostname/" "$mnt/etc/hosts"

    install -d -m 0700 "$mnt/root/.ssh"
    install -m 0600 "$TVBENCH_SSH_KEYS" "$mnt/root/.ssh/authorized_keys"
    install -d "$mnt/etc/ssh/sshd_config.d"
    cat > "$mnt/etc/ssh/sshd_config.d/10-tvbench.conf" <<'EOF'
PermitRootLogin prohibit-password
PasswordAuthentication no
KbdInteractiveAuthentication no
EOF

    install -d "$mnt/etc/cloud"
    touch "$mnt/etc/cloud/cloud-init.disabled"
    rm -f "$mnt/boot/firmware/user-data" "$mnt/boot/firmware/network-config" "$mnt/boot/firmware/meta-data"

    install -d "$mnt/var/log/journal"
    install -d "$mnt/etc/apt/sources.list.d"
    cat > "$mnt/etc/apt/sources.list.d/tvbench.sources" <<'EOF'
Types: deb
URIs:
Suites: stable
Components: main
Signed-By: /usr/share/keyrings/tvbench-archive-keyring.pgp
Enabled: no
EOF

    rm -rf "$mnt/root/debs" "$mnt/usr/bin/qemu-aarch64-static"
    : > "$mnt/etc/machine-id"
    rm -f "$mnt/etc/ssh/ssh_host_"*
}

main() {
    preflight
    fetch_base
    trap 'cleanup; rm -f "$work_img"' EXIT
    make_copy
    customise
    sync
    cleanup
    trap - EXIT
    mv "$work_img" "$out"
    echo "image: $out"
}

main "$@"

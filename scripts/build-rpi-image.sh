#!/bin/bash
set -euo pipefail
PATH=$PATH:/sbin:/usr/sbin

repo=$(cd "$(dirname "$0")/.." && pwd)

if [ "${1:-}" = --in-fakeroot ]; then
    shift
    work=$1
    board=$2
    . "$repo/scripts/rpi-boards.sh"
    root=$work/root
    boot=$work/boot
    rm -rf "$root" "$boot"
    mkdir -p "$root" "$boot"

    debugfs -R "rdump / $root" "$work/root.ext4" > /dev/null 2>&1 || true
    awk -F'\t' '$3 != 0 || $4 != 0 || $2 ~ /^[0-9][0-9][1-7][0-7][0-7][0-7]$/ { print }' "$work/source.table" |
        while IFS=$'\t' read -r path mode uid gid; do
            [ -e "$root/$path" ] && [ ! -L "$root/$path" ] || continue
            chown "$uid:$gid" "$root/$path"
            chmod "$(printf '%o' $((8#$mode & 8#7777)))" "$root/$path"
        done
    while IFS=$'\t' read -r path mode major minor; do
        mknod -m "$(printf '%o' $((8#$mode & 8#777)))" "$root/$path" c "$major" "$minor"
    done < "$work/devices.table"

    mcopy -i "$work/boot.fat" -s -p -m ::/ "$boot" > /dev/null

    board_purge_kernels "$root" "$board" > "$work/purge.log" 2>&1 || { cat "$work/purge.log" >&2; exit 1; }

    dpkg --root="$root" --unpack --force-not-root --force-architecture --force-script-chrootless \
        --no-triggers --force-depends "$work"/debs/*.deb > "$work/dpkg.log" 2>&1
    awk -v RS= -v ORS='\n\n' '
        {
            state = "installed"
            if ($0 ~ /\nTriggers-Pending:/) state = "triggers-pending"
            if ($0 ~ /\nTriggers-Awaited:/) state = "triggers-awaited"
            sub(/\nStatus: install ok (unpacked|installed|triggers-awaited|triggers-pending)/, "\nStatus: install ok " state)
            print
        }' "$root/var/lib/dpkg/status" > "$work/status.new"
    cat "$work/status.new" > "$root/var/lib/dpkg/status"
    if grep -qE '^Triggers-(Awaited|Pending):' "$root/var/lib/dpkg/status"; then
        install -d "$root/var/lib/tvbench"
        : > "$root/var/lib/tvbench/dpkg-configure-pending"
    fi
    : > "$root/var/lib/dpkg/triggers/Unincorp"
    rm -f "$root"/var/lib/dpkg/triggers/*.lock

    systemd-sysusers --root="$root" tvbench.conf
    systemd-tmpfiles --root="$root" --create tvbench.conf

    wants=$root/etc/systemd/system/multi-user.target.wants
    mkdir -p "$wants" "$root/etc/systemd/system/sockets.target.wants"
    rm -f "$wants/userconfig.service" "$wants/sshswitch.service" "$wants/avahi-daemon.service" \
        "$root/etc/systemd/system/sockets.target.wants/avahi-daemon.socket" \
        "$root/etc/systemd/system/dbus-org.freedesktop.Avahi.service"
    ln -sf /usr/lib/systemd/system/ssh.service "$wants/ssh.service"
    ln -sf /usr/lib/systemd/system/ssh.service "$root/etc/systemd/system/sshd.service"
    ln -sf /usr/lib/systemd/system/seatd.service "$wants/seatd.service"
    ln -sf /dev/null "$root/etc/systemd/system/getty@tty1.service"

    mkdir -p "$root/etc/cloud" "$root/var/log/journal" "$root/etc/apt/sources.list.d" "$root/etc/apt/apt.conf.d"
    : > "$root/etc/cloud/cloud-init.disabled"
    rm -f "$boot/user-data" "$boot/network-config" "$boot/meta-data"

    echo "$TVBENCH_HOSTNAME" > "$root/etc/hostname"
    sed -i "s/^127.0.1.1.*/127.0.1.1\t$TVBENCH_HOSTNAME/" "$root/etc/hosts"
    install -d -m 0700 "$root/root/.ssh"
    install -m 0600 "$TVBENCH_SSH_KEYS" "$root/root/.ssh/authorized_keys"
    install -m 0644 /dev/stdin "$root/etc/ssh/sshd_config.d/10-tvbench.conf" <<'EOF'
PermitRootLogin prohibit-password
PasswordAuthentication no
KbdInteractiveAuthentication no
EOF
    install -m 0644 /dev/stdin "$root/etc/apt/sources.list.d/tvbench.sources" <<'EOF'
Types: deb
URIs:
Suites: stable
Components: main
Signed-By: /usr/share/keyrings/tvbench-archive-keyring.pgp
Enabled: no
EOF
    install -m 0644 /dev/stdin "$root/etc/apt/apt.conf.d/20auto-upgrades" <<'EOF'
APT::Periodic::Update-Package-Lists "1";
APT::Periodic::Unattended-Upgrade "1";
EOF
    : > "$root/etc/machine-id"
    rm -f "$root"/etc/ssh/ssh_host_*

    board_apply "$root" "$boot"

    size=$(du -sb "$root" | cut -f1)
    root_mb=$(((size * 12 / 10) / 1048576 + 300))
    rm -f "$work/root.new"
    truncate -s "${root_mb}M" "$work/root.new"
    mke2fs -q -t ext4 -L rootfs -d "$root" -E root_owner=0:0 "$work/root.new"

    rm -f "$work/boot.new"
    truncate -s 512M "$work/boot.new"
    mkfs.vfat -F 32 -n bootfs -i "$TVBENCH_BOOT_SERIAL" "$work/boot.new" > /dev/null
    mcopy -i "$work/boot.new" -s -p -m "$boot"/* ::/
    exit 0
fi

board=${1:?usage: build-rpi-image.sh rpi4|rpi5}
. "$repo/scripts/rpi-boards.sh"
board_known "$board" || { echo "build-rpi-image: unknown board $board" >&2; exit 2; }

release=raspios_lite_arm64-2026-12-05
name=2026-12-05-raspios-trixie-arm64-lite
base_url=https://downloads.raspberrypi.com/raspios_lite_arm64/images/$release
xz_sha256=995fcc1c74bc91003f861cc381847328ac2f9718bf9b3bcf972dbb11862f1a2b
cache=${TVBENCH_CACHE_DIR:-/mnt/data/cargo-target/tvbench-image-cache}
debs_dir=${TVBENCH_DEB_DIR:-$repo/dist/linux-aarch64}
out=${TVBENCH_IMAGE_OUT:-$repo/dist/$board/tvbench-$board.img}
export TVBENCH_HOSTNAME=${TVBENCH_HOSTNAME:-tvbench}

die() { echo "build-rpi-image: $*" >&2; exit 1; }
for t in sfdisk mke2fs mkfs.vfat mcopy debugfs fakeroot dpkg apt-get xz jq curl; do
    command -v "$t" > /dev/null || die "missing tool $t"
done
[ -n "${TVBENCH_SSH_KEYS:-}" ] || die "set TVBENCH_SSH_KEYS to a public key file"
[ -s "$TVBENCH_SSH_KEYS" ] || die "TVBENCH_SSH_KEYS $TVBENCH_SSH_KEYS is missing or empty"
ssh-keygen -lf "$TVBENCH_SSH_KEYS" > /dev/null 2>&1 || die "TVBENCH_SSH_KEYS $TVBENCH_SSH_KEYS is not a public key file"
! ssh-keygen -lf "$TVBENCH_SSH_KEYS" | grep -qE ' test \(' || die "TVBENCH_SSH_KEYS $TVBENCH_SSH_KEYS has the comment test, use the real public key"
TVBENCH_SSH_KEYS=$(realpath "$TVBENCH_SSH_KEYS")
export TVBENCH_SSH_KEYS
os_deb=$(ls "$debs_dir"/tvbench-os_*_arm64.deb 2> /dev/null | tail -1)
[ -n "$os_deb" ] || die "no tvbench-os arm64 deb in $debs_dir: run scripts/build linux-aarch64"

mkdir -p "$cache"
xz=$cache/$name.img.xz
if [ ! -f "$xz" ]; then
    curl -fL -C - -o "$xz.part" "$base_url/$name.img.xz"
    mv "$xz.part" "$xz"
fi
echo "$xz_sha256  $xz" | sha256sum -c - > /dev/null || die "sha256 of $xz does not match the published value"

work=$(mktemp -d "$cache/work.XXXXXX")
trap 'rm -rf "$work"' EXIT
lite=$work/lite.img
xz -dkc "$xz" > "$lite"
read -r root_start root_size boot_start boot_size label_id < <(sfdisk -J "$lite" |
    jq -r '.partitiontable | [.partitions[1].start, .partitions[1].size, .partitions[0].start, .partitions[0].size, .id] | @tsv')
dd if="$lite" of="$work/root.ext4" bs=512 skip="$root_start" count="$root_size" status=none
dd if="$lite" of="$work/boot.fat" bs=512 skip="$boot_start" count="$boot_size" status=none
"$repo/scripts/image-table.sh" "$lite" 2 > "$work/source.table"
for path in $(awk -F'\t' '$2 ~ /^02/ { print $1 }' "$work/source.table"); do
    dev=$(debugfs -R "stat /$path" "$work/root.ext4" 2> /dev/null | sed -n 's/^Device major\/minor number: \([0-9a-f]*\):\([0-9a-f]*\) .*/\1 \2/p')
    mode=$(awk -F'\t' -v p="$path" '$1 == p { print $2 }' "$work/source.table")
    printf '%s\t%s\t%d\t%d\n' "$path" "$mode" "0x${dev% *}" "0x${dev#* }"
done > "$work/devices.table"
mkdir -p "$(dirname "${TVBENCH_SOURCE_TABLE:-$cache/source.table}")"
cp "$work/source.table" "${TVBENCH_SOURCE_TABLE:-$cache/source.table}"
export TVBENCH_LABEL_ID=${label_id#0x}
TVBENCH_BOOT_SERIAL=$(mdir -i "$work/boot.fat" :: | sed -n 's/^ Volume Serial Number is //p' | tr -d '-')
export TVBENCH_BOOT_SERIAL
rm -f "$lite"

debdir=$work/debs
mkdir -p "$debdir" "$work/apt/state/lists/partial" "$work/apt/cache/archives/partial"
debugfs -R "cat /var/lib/dpkg/status" "$work/root.ext4" 2> /dev/null > "$work/apt/status"
debugfs -R "cat /usr/share/keyrings/raspberrypi-archive-keyring.pgp" "$work/root.ext4" 2> /dev/null > "$work/rpi-keyring.pgp"
debian_key=${TVBENCH_DEBIAN_KEYRING:-/usr/share/keyrings/debian-archive-keyring.pgp}
[ -s "$debian_key" ] || die "no Debian archive keyring at $debian_key"
cat > "$work/apt/sources.list" <<EOF
deb [arch=arm64 signed-by=$debian_key] http://deb.debian.org/debian trixie main contrib non-free non-free-firmware
deb [arch=arm64 signed-by=$debian_key] http://deb.debian.org/debian trixie-updates main contrib non-free non-free-firmware
deb [arch=arm64 signed-by=$debian_key] http://deb.debian.org/debian-security trixie-security main contrib non-free non-free-firmware
deb [arch=arm64 signed-by=$work/rpi-keyring.pgp] http://archive.raspberrypi.com/debian trixie main
EOF
cp "$os_deb" "$work/tvbench-os.deb"
apt_opts=(-o Dir::State="$work/apt/state" -o Dir::State::status="$work/apt/status" -o Dir::Cache="$work/apt/cache"
    -o Dir::Etc::sourcelist="$work/apt/sources.list" -o Dir::Etc::sourceparts=/nonexistent
    -o Dir::Etc::preferences=/nonexistent -o Dir::Etc::preferencesparts=/nonexistent
    -o APT::Architecture=arm64 -o APT::Architectures=arm64 -o Debug::NoLocking=1
    -o Dir::Etc::trusted=/dev/null -o Dir::Etc::trustedparts=/nonexistent)
apt-get "${apt_opts[@]}" -qq update
apt-get "${apt_opts[@]}" -qq install -y -d --no-install-recommends "$work/tvbench-os.deb" > /dev/null
cp "$work"/apt/cache/archives/*.deb "$debdir/"
cp "$work/tvbench-os.deb" "$debdir/zz-tvbench-os.deb"

fakeroot -- bash ${TVBENCH_TRACE:+-x} "$0" --in-fakeroot "$work" "$board"

mkdir -p "$(dirname "$out")"
root_sectors=$(($(stat -c %s "$work/root.new") / 512))
boot_sectors=$(($(stat -c %s "$work/boot.new") / 512))
rm -f "$out"
truncate -s "$(((boot_start + boot_sectors + root_sectors + 2048) * 512))" "$out"
sfdisk -q "$out" <<EOF
label: dos
label-id: $label_id
unit: sectors

start=$boot_start, size=$boot_sectors, type=c
start=$((boot_start + boot_sectors)), size=$root_sectors, type=83
EOF
dd if="$work/boot.new" of="$out" bs=512 seek="$boot_start" conv=notrunc status=none
dd if="$work/root.new" of="$out" bs=512 seek="$((boot_start + boot_sectors))" conv=notrunc status=none
echo "image: $out ($(stat -c %s "$out") bytes, sparse)"

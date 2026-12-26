#!/bin/bash
set -uo pipefail
PATH=$PATH:/sbin:/usr/sbin

repo=$(cd "$(dirname "$0")/.." && pwd)
fail=0
check() {
    local name=$1
    shift
    if "$@" > /dev/null 2>&1; then
        echo "ok   $name"
    else
        echo "FAIL $name"
        fail=1
    fi
}

refuses_off_arm64() {
    [ "$(uname -m)" = aarch64 ] && return 0
    ! out=$("$repo/scripts/build-debian-image.sh" 2>&1) && grep -q "arm64 Linux machine" <<< "$out"
}

refuses_non_root() {
    [ "$(id -u)" = 0 ] && return 0
    [ "$(uname -m)" = aarch64 ] || return 0
    ! out=$("$repo/scripts/build-debian-image.sh" 2>&1) && grep -q "as root" <<< "$out"
}

rejects_wrong_arch_binaries() {
    local d
    d=$(mktemp -d)
    for b in tvbench tvbench-cec tvbench-bench tvbench-net tvbench-power tvbench-apt-helper tvbench-splash; do
        cp /bin/true "$d/$b"
    done
    [ "$(uname -m)" = aarch64 ] && return 0
    ! out=$(TVBENCH_BIN_DIR=$d TVBENCH_DEB_OUT=$d/out TVBENCH_DEB_WORK=$d/work "$repo/scripts/build-deb.sh" 2>&1) \
        && grep -q "not an AArch64 binary" <<< "$out"
    local rc=$?
    rm -rf "$d"
    return $rc
}

deb_contents_and_scripts() {
    local d
    d=$(mktemp -d)
    TVBENCH_BIN_DIR=$TVBENCH_BIN_DIR TVBENCH_DEB_OUT=$d/out TVBENCH_DEB_WORK=$d/work TVBENCH_VERSION=0.0.0+test \
        "$repo/scripts/build-deb.sh" > /dev/null || return 1
    local deb=$d/out/tvbench-os_0.0.0+test_arm64.deb plain=$d/out/tvbench_0.0.0+test_arm64.deb
    local os_info plain_info
    os_info=$(dpkg-deb --info "$deb")
    plain_info=$(dpkg-deb --info "$plain")
    grep -q 'Depends: .*seatd' <<< "$os_info" || return 1
    grep -qE 'Depends: .*\bcage\b' <<< "$os_info" && return 1
    grep -q 'Architecture: arm64' <<< "$os_info" || return 1
    grep -q 'Depends: .*openssh-server' <<< "$os_info" || return 1
    grep -qE 'Depends: .*(seatd|network-manager|openssh-server)' <<< "$plain_info" && return 1
    grep -q 'Conflicts: tvbench-os' <<< "$plain_info" || return 1
    grep -q 'Replaces: tvbench' <<< "$os_info" || return 1
    local list plain_list
    list=$(dpkg-deb --contents "$deb")
    plain_list=$(dpkg-deb --contents "$plain")
    for f in usr/bin/tvbench usr/bin/tvbench-cec usr/bin/tvbench-bench usr/bin/tvbench-splash usr/libexec/tvbench-start \
        usr/libexec/tvbench-apt-helper usr/lib/systemd/system/tvbench-apt-helper.path \
        usr/lib/systemd/system/tvbench-apt-helper.service etc/apt/apt.conf.d/51tvbench-keep-debs \
        etc/apt/sources.list.d/tvbench.sources usr/share/keyrings/tvbench-archive-keyring.pgp \
        usr/lib/systemd/system/tvbench.service usr/lib/udev/rules.d/71-tvbench-seat.rules \
        usr/share/tvbench/bench/player.toml usr/lib/tmpfiles.d/tvbench.conf \
        usr/lib/systemd/system/tvbench-first-boot.service usr/lib/systemd/system/tvbench-splash.service \
        etc/systemd/system/sysinit.target.wants/tvbench-splash.service usr/libexec/tvbench-ssh-switch \
        usr/lib/systemd/system/tvbench-ssh.path usr/lib/systemd/system/tvbench-ssh-switch.service \
        usr/lib/systemd/system/ssh.service.d/tvbench.conf; do
        grep -qE "\./$f( -> .*)?\$" <<< "$list" || return 1
    done
    for f in usr/bin/tvbench usr/bin/tvbench-bench usr/share/tvbench/bench/player.toml; do
        grep -q "\./$f\$" <<< "$plain_list" || return 1
    done
    for f in usr/bin/tvbench-cec usr/bin/tvbench-splash usr/libexec/tvbench-start usr/libexec/tvbench-apt-helper usr/lib/systemd/system/tvbench.service; do
        grep -q "\./$f\$" <<< "$plain_list" && return 1
    done
    dpkg-deb --extract "$deb" "$d/root"
    if grep -rhE '(^|[^a-z])/data($|/)|/boot/[a-z]' "$d/root/usr/lib/systemd/system" "$d/root/usr/libexec" | grep -qv '/boot/firmware'; then return 1; fi
    grep -q 'EnvironmentFile=-/boot/firmware/tvbench.env' "$d/root/usr/lib/systemd/system/tvbench.service" || return 1
    grep -q 'HOME=/var/lib/tvbench' "$d/root/usr/lib/systemd/system/tvbench.service" || return 1
    grep -q '^PathChanged=/var/lib/tvbench/ssh/enabled$' "$d/root/usr/lib/systemd/system/tvbench-ssh.path" || return 1
    grep -q 'TVBENCH_SSH_UNIT:-ssh.service}' "$d/root/usr/libexec/tvbench-ssh-switch" || return 1
    grep -q '^Before=ssh.service' "$d/root/usr/lib/systemd/system/tvbench-first-boot.service" || return 1
    grep -q 'ConditionPathExists=!/etc/ssh/ssh_host_ed25519_key' "$d/root/usr/lib/systemd/system/tvbench-first-boot.service" || return 1
    ! grep -q 'ConditionFirstBoot' "$d/root/usr/lib/systemd/system/tvbench-first-boot.service" || return 1
    ! grep -E '^SupplementaryGroups=' "$d/root/usr/lib/systemd/system/tvbench.service" | grep -qw seat || return 1
    ! grep -qw seat "$d/root/usr/lib/systemd/system/tvbench.service" || return 1
    dpkg-deb --control "$deb" "$d/ctl"
    local stubs=$d/stubs calls=$d/calls
    mkdir -p "$stubs"
    for c in systemd-sysusers systemd-tmpfiles; do
        printf '#!/bin/sh\necho "%s $*" >> "%s"\nexit 0\n' "$c" "$calls" > "$stubs/$c"
        chmod +x "$stubs/$c"
    done
    PATH=$stubs:$PATH sh "$d/ctl/postinst" configure || return 1
    grep -q 'systemd-sysusers tvbench.conf' "$calls" || return 1
    grep -q 'systemd-tmpfiles --create tvbench.conf' "$calls" || return 1
    [ ! -e "$d/ctl/prerm" ] && [ ! -e "$d/ctl/postrm" ] || return 1
    dpkg-deb --extract "$deb" "$d/root"
    grep -q '^u tvbench' "$d/root/usr/lib/sysusers.d/tvbench.conf" || return 1
    for u in tvbench tvbench-cec tvbench-first-boot; do
        [ -L "$d/root/etc/systemd/system/multi-user.target.wants/$u.service" ] || return 1
    done
    [ -L "$d/root/etc/systemd/system/sysinit.target.wants/tvbench-splash.service" ] || return 1
    grep -q '^Before=sysinit.target$' "$d/root/usr/lib/systemd/system/tvbench-splash.service" || return 1
    rm -rf "$d"
}

repo_signed_inrelease() {
    command -v reprepro > /dev/null && command -v gpg > /dev/null || return 0
    local d
    d=$(mktemp -d)
    export GNUPGHOME=$d/gnupg
    mkdir -m 0700 "$GNUPGHOME"
    gpg --batch --quick-generate-key --passphrase '' tvbench-test@example.com ed25519 sign never || return 1
    local id
    id=$(gpg --list-keys --with-colons tvbench-test@example.com | awk -F: '/^fpr/ {print $10; exit}')
    mkdir -p "$d/debs"
    [ -n "${TVBENCH_BIN_DIR:-}" ] || return 0
    TVBENCH_BIN_DIR=$TVBENCH_BIN_DIR TVBENCH_DEB_OUT=$d/debs TVBENCH_DEB_WORK=$d/work TVBENCH_VERSION=0.0.0+test \
        "$repo/scripts/build-deb.sh" > /dev/null || return 1
    TVBENCH_DEB_DIR=$d/debs TVBENCH_REPO_OUT=$d/apt TVBENCH_REPO_KEY_DIR=$GNUPGHOME TVBENCH_REPO_KEY_ID=$id \
        "$repo/scripts/build-repo.sh" > /dev/null || return 1
    [ -s "$d/apt/dists/stable/InRelease" ] || return 1
    gpg --verify "$d/apt/dists/stable/InRelease" || return 1
    [ -s "$d/apt/tvbench-archive-keyring.pgp" ] || return 1
    ls "$d/apt/pool/main/t/tvbench/"*.deb || return 1
    unset GNUPGHOME
    rm -rf "$d"
}

repo_refuses_key_inside_repo() {
    local out
    ! out=$(TVBENCH_REPO_KEY_DIR=$repo/scripts TVBENCH_REPO_KEY_ID=x "$repo/scripts/build-repo.sh" 2>&1) && grep -q outside <<< "$out"
}

if [ -n "${TVBENCH_BIN_DIR:-}" ]; then
    check "deb contents, info and maintainer scripts in a fake root" deb_contents_and_scripts
    check "apt repository has a signed InRelease" repo_signed_inrelease
fi
check "repository builder refuses a key inside the repo" repo_refuses_key_inside_repo

grow_root_keeps_disk_id() {
    local d before after
    d=$(mktemp -d)
    truncate -s 64M "$d/disk.img"
    printf 'label: dos\nlabel-id: 0xb14ff1ba\nunit: sectors\n\nstart=2048, size=8192, type=c\nstart=10240, size=20000, type=83\n' | sfdisk -q "$d/disk.img" || return 1
    before=$(od -An -tx1 -j440 -N4 "$d/disk.img")
    "$repo/scripts/units/tvbench-grow-root" "$d/disk.img" 2 || return 1
    after=$(od -An -tx1 -j440 -N4 "$d/disk.img")
    [ "$before" = "$after" ] || return 1
    sfdisk -d "$d/disk.img" | grep -q 'size= *120832,' || return 1
    "$repo/scripts/units/tvbench-grow-root" "$d/disk.img" 2 | grep -q 'already fills' || return 1
    rm -rf "$d"
}
check "grow helper fills the disk and keeps the disk id" grow_root_keeps_disk_id

board_apply_drops_resize() {
    local d
    d=$(mktemp -d)
    mkdir -p "$d/boot"
    printf 'console=serial0,115200 console=tty1 root=PARTUUID=aaaaaaaa-02 rootwait resize quiet\n' > "$d/boot/cmdline.txt"
    printf '[all]\n' > "$d/boot/config.txt"
    (
        . "$repo/scripts/rpi-boards.sh"
        export board=rpi5
        export TVBENCH_LABEL_ID=b14ff1ba
        board_apply "$d/root" "$d/boot"
    ) || return 1
    grep -q 'root=PARTUUID=b14ff1ba-02 rootwait loglevel=4 logo.nologo vt.global_cursor_default=0$' "$d/boot/cmdline.txt" || return 1
    rm -rf "$d"
}
check "board setup sets the PARTUUID and drops the resize word" board_apply_drops_resize

kernel_status_sample() {
    local p
    for p in linux-base linux-headers-6.1+rpt-common-rpi linux-kbuild-6.1+rpt linux-libc-dev \
        linux-{image,headers,base}-rpi-{v8,2712} linux-{image,headers,base}-6.1+rpt-rpi-{v8,2712} linux-image-arm64; do
        printf 'Package: %s\nStatus: install ok installed\n\n' "$p"
    done
    printf 'Package: linux-image-6.0+rpt-rpi-v6\nStatus: purge ok not-installed\n'
}
foreign_kernels_are_the_other_boards() {
    . "$repo/scripts/rpi-boards.sh"
    local board own other got want
    for board in rpi4 rpi5; do
        own=$(board_kernel_suffix "$board")
        other=rpi-2712
        [ "$own" = rpi-v8 ] || other=rpi-v8
        got=$(kernel_status_sample | board_foreign_kernels "$board" | sort | tr '\n' ' ')
        want=$(printf '%s\n' linux-{image,headers,base}-$other linux-{image,headers,base}-6.1+rpt-$other linux-image-arm64 | sort | tr '\n' ' ')
        [ "$got" = "$want" ] || { echo "$board: $got" >&2; return 1; }
    done
}
check "each board keeps only its own kernel packages" foreign_kernels_are_the_other_boards

triggers_status_sample() {
    printf 'Package: fontconfig-config\nStatus: install ok %s\nTriggers-Awaited: sgml-base\n\nPackage: b\nStatus: install ok installed\n' "$1"
}
trigger_rule_matches_dpkg() {
    . "$repo/scripts/dpkg-triggers-ok.sh"
    ! triggers_status_sample installed | dpkg_triggers_ok yes || return 1
    ! triggers_status_sample triggers-awaited | dpkg_triggers_ok no || return 1
    triggers_status_sample triggers-awaited | dpkg_triggers_ok yes || return 1
    printf 'Package: b\nStatus: install ok installed\n' | dpkg_triggers_ok no
}
check "trigger rule fails the issue status, wants the oneshot for awaited triggers" trigger_rule_matches_dpkg

for s in dpkg-triggers-ok.sh units/tvbench-dpkg-configure build-debian-image.sh build-deb.sh check-deb.sh build-repo.sh check-debian-image.sh check-debian-boot.sh qemu-boot-debian.sh test-debian-scripts.sh verify-card.sh check-rpi-image.sh build-rpi-image.sh units/tvbench-grow-root; do
    check "bash -n $s" bash -n "$repo/scripts/$s"
    check "shellcheck $s" shellcheck -S warning "$repo/scripts/$s"
done
builder_refuses_bad_keys() {
    [ "$(uname -m)" = aarch64 ] && [ "$(id -u)" = 0 ] || return 0
    local d out
    d=$(mktemp -d)
    ssh-keygen -q -t ed25519 -N '' -C test -f "$d/k"
    mkdir -p "$d/debs"
    : > "$d/debs/tvbench_x.deb"
    : > "$d/debs/tvbench-os_x.deb"
    export TVBENCH_DEB_DIR=$d/debs
    ! out=$(TVBENCH_SSH_KEYS=$d/k.pub "$repo/scripts/build-debian-image.sh" 2>&1) && grep -q 'comment test' <<< "$out" || return 1
    ! out=$(TVBENCH_SSH_KEYS=$d/missing.pub "$repo/scripts/build-debian-image.sh" 2>&1) && grep -q 'missing or empty' <<< "$out" || return 1
    ! out=$(env -u TVBENCH_SSH_KEYS "$repo/scripts/build-debian-image.sh" 2>&1) && grep -q 'set TVBENCH_SSH_KEYS' <<< "$out" || return 1
    rm -rf "$d"
}
check "image builder refuses a non arm64 host" refuses_off_arm64
check "image builder refuses a test key, a missing key and no key" builder_refuses_bad_keys
check "image builder refuses non root" refuses_non_root
check "deb builder rejects non aarch64 binaries" rejects_wrong_arch_binaries

verify_card_target_rules() {
    local d rc part
    d=$(mktemp -d)
    truncate -s 16M "$d/a.img"
    printf 'label: dos\nlabel-id: 0xb14ff1ba\nunit: sectors\n\nstart=2048, size=8192, type=c\nstart=10240, size=20000, type=83\n' | sfdisk -q "$d/a.img" || return 1
    truncate -s 4M "$d/boot.fat"
    mkfs.vfat -F 32 "$d/boot.fat" > /dev/null || return 1
    printf 'console=serial0,115200 root=PARTUUID=b14ff1ba-02 rootwait\n' > "$d/cmdline.txt"
    mcopy -i "$d/boot.fat" "$d/cmdline.txt" ::cmdline.txt || return 1
    dd if="$d/boot.fat" of="$d/a.img" bs=512 seek=2048 conv=notrunc status=none
    cp "$d/a.img" "$d/b.img"
    "$repo/scripts/verify-card.sh" "$d/a.img" "$d/b.img" > /dev/null || return 1
    "$repo/scripts/verify-card.sh" "$d/a.img" /dev/sda > /dev/null 2>&1
    [ $? -eq 2 ] || return 1
    "$repo/scripts/verify-card.sh" "$d/a.img" /dev/disk/by-id/no-such-disk > /dev/null 2>&1
    [ $? -eq 2 ] || return 1
    part=$(ls /dev/disk/by-id/*-part1 2> /dev/null | head -1)
    if [ -n "$part" ]; then
        "$repo/scripts/verify-card.sh" "$d/a.img" "$part" > /dev/null 2>&1
        [ $? -eq 2 ] || return 1
    fi
    rm -rf "$d"
}
check "verify-card refuses /dev/sdX, a missing by-id, a partition, and accepts a file" verify_card_target_rules

verify_card_needs_root() {
    [ "$(id -u)" = 0 ] && return 0
    local d dev out rc
    d=$(mktemp -d)
    truncate -s 16M "$d/a.img"
    printf 'label: dos\nlabel-id: 0xb14ff1ba\nunit: sectors\n\nstart=2048, size=8192, type=c\nstart=10240, size=20000, type=83\n' | sfdisk -q "$d/a.img" || return 1
    truncate -s 4M "$d/boot.fat"
    mkfs.vfat -F 32 "$d/boot.fat" > /dev/null || return 1
    printf 'console=serial0,115200 root=PARTUUID=b14ff1ba-02 rootwait\n' > "$d/cmdline.txt"
    mcopy -i "$d/boot.fat" "$d/cmdline.txt" ::cmdline.txt || return 1
    dd if="$d/boot.fat" of="$d/a.img" bs=512 seek=2048 conv=notrunc status=none
    dev=
    for b in /dev/disk/by-id/* /dev/sd? /dev/mmcblk? /dev/nvme?n?; do
        [ -b "$b" ] || continue
        resolved=$(readlink -f "$b")
        [ -e "/sys/class/block/$(basename "$resolved")/partition" ] && continue
        if ! dd if="$resolved" bs=1 count=1 of=/dev/null status=none 2> /dev/null; then dev=$b; break; fi
    done
    if [ -z "$dev" ]; then rm -rf "$d"; return 0; fi
    out=$("$repo/scripts/verify-card.sh" "$d/a.img" "$dev" 2>&1)
    rc=$?
    rm -rf "$d"
    [ "$rc" -eq 2 ] || return 1
    grep -q 'read the card as root: sudo scripts/verify-card.sh' <<< "$out" || return 1
    ! grep -q '^FAIL' <<< "$out" || return 1
    ! grep -q 'syntax error' <<< "$out" || return 1
}
check "verify-card on an unreadable target exits 2 with the root hint and no FAIL lines" verify_card_needs_root

verify_card_corrupt_id_fails() {
    local d out rc
    d=$(mktemp -d)
    truncate -s 16M "$d/a.img"
    printf 'label: dos\nlabel-id: 0xb14ff1ba\nunit: sectors\n\nstart=2048, size=8192, type=c\nstart=10240, size=20000, type=83\n' | sfdisk -q "$d/a.img" || return 1
    truncate -s 4M "$d/boot.fat"
    mkfs.vfat -F 32 "$d/boot.fat" > /dev/null || return 1
    printf 'console=serial0,115200 root=PARTUUID=b14ff1ba-02 rootwait\n' > "$d/cmdline.txt"
    mcopy -i "$d/boot.fat" "$d/cmdline.txt" ::cmdline.txt || return 1
    dd if="$d/boot.fat" of="$d/a.img" bs=512 seek=2048 conv=notrunc status=none
    cp "$d/a.img" "$d/b.img"
    printf 'X' | dd of="$d/b.img" bs=1 seek=440 conv=notrunc status=none
    out=$("$repo/scripts/verify-card.sh" "$d/a.img" "$d/b.img" 2>&1)
    rc=$?
    rm -rf "$d"
    [ "$rc" -eq 1 ] || return 1
    grep -q '^FAIL MBR disk id' <<< "$out" || return 1
}
check "verify-card fails on a corrupted disk id" verify_card_corrupt_id_fails

exit $fail

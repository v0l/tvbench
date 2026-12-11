#!/bin/bash
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
overlay=$repo/buildroot/board/tvbench/overlay
out=${TVBENCH_DEB_OUT:-$repo/out/deb}
work=${TVBENCH_DEB_WORK:-/mnt/data/tmp/tvbench-deb-$$}
bin_dir=${TVBENCH_BIN_DIR:-}
os_bin_dir=${TVBENCH_OS_BIN_DIR:-$bin_dir}

arch=${TVBENCH_DEB_ARCH:-arm64}
elf_machine=${TVBENCH_ELF_MACHINE:-AArch64}
source_date=${SOURCE_DATE_EPOCH:-$(date +%s)}
export SOURCE_DATE_EPOCH=$source_date

base=$(sed -n 's/^version = "\(.*\)"/\1/p' "$repo/Cargo.toml" | head -1)
count=$(git -C "$repo" rev-list --count HEAD 2> /dev/null || echo 0)
version=${TVBENCH_VERSION:-$base+git$count}
maintainer=${TVBENCH_MAINTAINER:-tvbench <tvbench@example.com>}

units="tvbench tvbench-cec tvbench-net tvbench-display-check tvbench-hdmi-link tvbench-wifi tvbench-boot-record tvbench-boot-frame tvbench-timeline tvbench-launcher-failed"
helpers="tvbench-start tvbench-core tvbench-display-check tvbench-hdmi-link tvbench-launcher-crash tvbench-wifi tvbench-boot-record tvbench-boot-diag tvbench-timeline"

depends_plain="libc6, libgcc-s1, libglib2.0-0t64, libavformat61, libavcodec61, libswresample5, libswscale8, libavutil59, libasound2t64, libvulkan1, mesa-vulkan-drivers, libudev1, xkb-data"
depends_app="libc6, libgcc-s1, libglib2.0-0t64, libavformat61, libavcodec61, libswresample5, libswscale8, libavutil59, libasound2t64, seatd, libseat1, libvulkan1, mesa-vulkan-drivers, v4l-utils, network-manager, libdrm2, libudev1, xkb-data, adduser"
depends_os="$depends_app, openssh-server, unattended-upgrades, fonts-dejavu-core, htop, nano"
die() { echo "build-deb: $*" >&2; exit 1; }

map_paths() {
    sed -E \
        -e 's#/data/tvbench#/var/lib/tvbench#g' \
        -e 's#/data/log#/var/log#g' \
        -e 's#TVBENCH_DATA_DIR:-/data\}#TVBENCH_DATA_DIR:-/var/lib/tvbench}#g' \
        -e 's#/boot($|[^-A-Za-z0-9_.])#/boot/firmware\1#g' \
        -e '/^Requires=data\.mount$/d' \
        -e 's#([= ])data\.mount( |$)#\1#g' \
        -e 's#([= ])boot\.mount( |$)#\1#g' \
        -e 's#^(SupplementaryGroups=.*) seat( |$)#\1\2#' \
        -e 's#[ ]+$##'
}

build_binaries() {
    if [ -n "$bin_dir" ] || [ -n "$os_bin_dir" ]; then
        for b in tvbench tvbench-bench; do
            [ -x "$bin_dir/$b" ] || die "$bin_dir/$b is missing or not executable"
        done
        for b in tvbench tvbench-cec tvbench-bench tvbench-net tvbench-apt-helper; do
            [ -x "$os_bin_dir/$b" ] || die "$os_bin_dir/$b is missing or not executable"
        done
        return
    fi
    case "$(uname -m)" in aarch64 | arm64) ;; *) die "build on an arm64 host or set TVBENCH_BIN_DIR and TVBENCH_OS_BIN_DIR to directories of arm64 binaries" ;; esac
    target=${CARGO_TARGET_DIR:-/mnt/data/cargo-target/tvbench-deb}
    (cd "$repo" && CARGO_TARGET_DIR=$target/plain cargo build --release --locked \
        -p tv-app --bin tvbench --bin tvbench-bench)
    (cd "$repo" && CARGO_TARGET_DIR=$target/os cargo build --release --locked \
        -p tv-app --features direct-drm --bin tvbench --bin tvbench-cec --bin tvbench-bench --bin tvbench-net)
    (cd "$repo" && CARGO_TARGET_DIR=$target/os cargo build --release --locked -p tvbench-apt-helper)
    bin_dir=$target/plain/release
    os_bin_dir=$target/os/release
}

stage_plain() {
    local root=$work/tvbench
    install -d -m 0755 "$root/DEBIAN" "$root/usr/bin" "$root/usr/share/tvbench/bench" "$root/usr/share/doc/tvbench"
    for b in tvbench tvbench-bench; do
        readelf -h "$bin_dir/$b" 2> /dev/null | grep -q "Machine:.*$elf_machine" || die "$bin_dir/$b is not an $elf_machine binary"
        install -m 0755 -s --strip-program="${TVBENCH_STRIP:-strip}" "$bin_dir/$b" "$root/usr/bin/$b"
    done
    install -m 0644 "$repo"/dist/bench/*.toml "$root/usr/share/tvbench/bench/"
    gzip -9n > "$root/usr/share/doc/tvbench/changelog.gz" <<EOF
tvbench ($version) stable; urgency=low

  * Package build.

 -- tvbench <tvbench@example.com>  $(date -R -u -d "@$source_date")
EOF
    install -m 0644 "$repo/LICENSE" "$root/usr/share/doc/tvbench/copyright"
    cat > "$root/DEBIAN/control" <<EOF
Package: tvbench
Version: $version
Architecture: $arch
Maintainer: $maintainer
Section: video
Priority: optional
Depends: $depends_plain
Conflicts: tvbench-os
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Description: media centre for a desktop session
 Home screen and player that run in a window. It does not manage the operating system.
EOF
}

stage_os() {
    local root=$work/tvbench-os
    bin_dir=$os_bin_dir
    install -d -m 0755 "$root/DEBIAN" "$root/usr/bin" "$root/usr/libexec" \
        "$root/usr/lib/systemd/system" "$root/usr/lib/udev/rules.d" \
        "$root/usr/lib/sysctl.d" "$root/usr/lib/tmpfiles.d" \
        "$root/usr/lib/systemd/journald.conf.d" "$root/usr/share/tvbench/bench" \
        "$root/usr/share/doc/tvbench-os" "$root/etc/NetworkManager/conf.d"
    for b in tvbench tvbench-cec tvbench-bench tvbench-net tvbench-apt-helper; do
        readelf -h "$bin_dir/$b" 2> /dev/null | grep -q "Machine:.*$elf_machine" || die "$bin_dir/$b is not an $elf_machine binary"
        dest=usr/bin
        [ "$b" = tvbench-apt-helper ] && dest=usr/libexec
        install -m 0755 -s --strip-program="${TVBENCH_STRIP:-strip}" "$bin_dir/$b" "$root/$dest/$b"
    done
    install -d -m 0755 "$root/etc/apt/apt.conf.d"
    install -m 0644 "$repo/dist/apt/tvbench-apt-helper.service" "$repo/dist/apt/tvbench-apt-helper.path" "$root/usr/lib/systemd/system/"
    install -m 0644 "$repo/dist/apt/51tvbench-keep-debs" "$root/etc/apt/apt.conf.d/"
    for h in $helpers; do
        map_paths < "$overlay/usr/libexec/$h" > "$root/usr/libexec/$h"
        chmod 0755 "$root/usr/libexec/$h"
    done
    for u in $units; do
        map_paths < "$overlay/usr/lib/systemd/system/$u.service" > "$root/usr/lib/systemd/system/$u.service"
        chmod 0644 "$root/usr/lib/systemd/system/$u.service"
    done
    install -m 0644 "$overlay/usr/lib/udev/rules.d/71-tvbench-seat.rules" "$root/usr/lib/udev/rules.d/"
    map_paths < "$overlay/usr/lib/sysctl.d/50-tvbench-crash.conf" > "$root/usr/lib/sysctl.d/50-tvbench-crash.conf"
    install -m 0644 "$overlay/usr/lib/systemd/journald.conf.d/tvbench.conf" "$root/usr/lib/systemd/journald.conf.d/"
    install -m 0644 "$repo"/dist/bench/*.toml "$root/usr/share/tvbench/bench/"
    gzip -9n > "$root/usr/share/doc/tvbench-os/changelog.gz" <<EOF
tvbench ($version) stable; urgency=low

  * Package build.

 -- tvbench <tvbench@example.com>  $(date -R -u -d "@$source_date")
EOF
    install -m 0644 "$repo/LICENSE" "$root/usr/share/doc/tvbench-os/copyright"
    install -m 0644 "$repo/scripts/units/tvbench-first-boot.service" "$root/usr/lib/systemd/system/tvbench-first-boot.service"
    cat > "$root/usr/lib/tmpfiles.d/tvbench.conf" <<'EOF'
d /var/lib/tvbench 0755 tvbench tvbench -
d /var/lib/tvbench/config 0700 tvbench tvbench -
d /var/lib/tvbench/cache 0755 tvbench tvbench -
d /var/lib/tvbench/diag 0755 tvbench tvbench -
d /var/lib/tvbench/diag/cores 0755 tvbench tvbench -
d /var/lib/tvbench/apt-request 0750 tvbench tvbench -
d /var/lib/tvbench-updates 0755 root root -
EOF
    chmod 0644 "$root/usr/lib/tmpfiles.d/tvbench.conf"

    cat > "$root/DEBIAN/control" <<EOF
Package: tvbench-os
Version: $version
Architecture: $arch
Maintainer: $maintainer
Section: video
Priority: optional
Depends: $depends_os
Conflicts: tvbench
Replaces: tvbench
Provides: tvbench
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Description: tvbench media centre system for a TV box
 Home screen and player presented straight to the display through KMS, built with the os
 feature: network setup, updates, CEC and display control. Includes ssh and unattended upgrades.
EOF

    cat > "$root/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = configure ]; then
    if ! getent passwd tvbench > /dev/null; then
        adduser --system --group --home /var/lib/tvbench --no-create-home \
            --shell /usr/sbin/nologin --gecos "tvbench launcher" tvbench
    fi
    for g in video audio render input; do
        if getent group "$g" > /dev/null; then
            adduser --quiet tvbench "$g" || true
        fi
    done
    install -d -m 0755 -o tvbench -g tvbench /var/lib/tvbench
    install -d -m 0700 -o tvbench -g tvbench /var/lib/tvbench/config
    install -d -m 0755 -o tvbench -g tvbench /var/lib/tvbench/cache /var/lib/tvbench/diag /var/lib/tvbench/diag/cores
    install -d -m 0750 -o tvbench -g tvbench /var/lib/tvbench/apt-request
    install -d -m 0755 -o root -g root /var/lib/tvbench-updates
    for u in tvbench-first-boot tvbench tvbench-cec tvbench-net tvbench-hdmi-link tvbench-wifi tvbench-boot-record tvbench-boot-frame tvbench-timeline tvbench-display-check; do
        deb-systemd-helper enable "$u.service" > /dev/null || true
    done
    deb-systemd-helper enable tvbench-apt-helper.path > /dev/null || true
    if [ -d /run/systemd/system ]; then
        systemctl daemon-reload || true
        udevadm control --reload || true
    fi
fi
exit 0
EOF
    cat > "$root/DEBIAN/prerm" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = remove ] && [ -d /run/systemd/system ]; then
    systemctl stop tvbench.service || true
    systemctl stop tvbench-apt-helper.path || true
fi
exit 0
EOF
    cat > "$root/DEBIAN/postrm" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = purge ]; then
    rm -rf /var/lib/tvbench /var/lib/tvbench-updates
    if getent passwd tvbench > /dev/null; then
        deluser --quiet --system tvbench || true
    fi
fi
if [ -d /run/systemd/system ]; then
    systemctl daemon-reload || true
fi
exit 0
EOF
    chmod 0755 "$root/DEBIAN/postinst" "$root/DEBIAN/prerm" "$root/DEBIAN/postrm"
}

build_one() {
    dpkg-deb --root-owner-group -Zxz --build "$work/$1" "$out/$1_${version}_$2.deb"
}

mkdir -p "$out" "$work"
trap 'rm -rf "$work"' EXIT

build_binaries
stage_plain
stage_os
build_one tvbench "$arch"
build_one tvbench-os "$arch"
ls -l "$out"/*.deb

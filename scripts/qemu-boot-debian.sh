#!/bin/bash
set -euo pipefail
PATH=$PATH:/sbin:/usr/sbin

img=${1:?usage: qemu-boot-debian.sh image.img [out-dir]}
out=${2:-${TVBENCH_BOOT_OUT:-/var/tmp/tvbench-boot}}
port=${SSH_PORT:-22600}
secs=${BOOT_SECS:-900}
mem=${BOOT_MEM:-3G}
kernel=${TVBENCH_QEMU_KERNEL:-$(ls /boot/vmlinuz-*-arm64 2> /dev/null | sort -V | tail -1)}
initrd=${TVBENCH_QEMU_INITRD:-$(ls /boot/initrd.img-*-arm64 2> /dev/null | sort -V | tail -1)}
pidfile=$out/qemu.pid

die() { echo "qemu-boot-debian: $*" >&2; exit 1; }

command -v qemu-system-aarch64 > /dev/null || die "missing qemu-system-aarch64 (package qemu-system-arm)"
[ -f "$img" ] || die "no image $img"
[ -r "$kernel" ] && [ -r "$initrd" ] || die "no readable kernel and initrd: set TVBENCH_QEMU_KERNEL and TVBENCH_QEMU_INITRD from the Debian generic arm64 cloud image"

mkdir -p "$out"
rm -f "$out/serial.log" "$out/debug.log" "$out/disk.qcow2" "$out/modules.img"
version=$(basename "$kernel" | sed 's/^vmlinuz-//')
modules=${TVBENCH_QEMU_MODULES:-/lib/modules/$version}
[ -d "$modules" ] || die "no module directory $modules for the kernel: set TVBENCH_QEMU_MODULES"
truncate -s 256M "$out/modules.img"
mke2fs -q -t ext4 -d "$modules" -L qemumods "$out/modules.img"
qemu-img create -q -f qcow2 -b "$(realpath "$img")" -F raw "$out/disk.qcow2"

cmdline="root=${TVBENCH_QEMU_ROOT:-/dev/vda2} rootwait rw console=ttyAMA0,115200 loglevel=6"
for unit in ${TVBENCH_QEMU_MASK:-boot-firmware.mount rpi-setup-loop@var-swap.service systemd-zram-setup@zram0.service dev-zram0.swap}; do
    cmdline="$cmdline systemd.mask=$unit"
done
cmdline="$cmdline modules-load=virtio_gpu systemd.mount-extra=/dev/vdb:/usr/lib/modules/$version:ext4:ro ${BOOT_APPEND:-}"
extra=()
if [ -n "${TVBENCH_BOOT_DEBUG_SHELL:-}" ]; then
    cmdline="$cmdline systemd.debug-shell=/dev/ttyAMA1"
    extra+=(-serial "unix:$out/debug.sock,server,nowait")
fi

qemu-system-aarch64 \
    -M virt -cpu cortex-a72 -smp "${BOOT_CPUS:-4}" -m "$mem" \
    -kernel "$kernel" -initrd "$initrd" -append "$cmdline" \
    -drive file="$out/disk.qcow2",if=none,format=qcow2,id=hd0 -device virtio-blk-pci,drive=hd0 \
    -drive file="$out/modules.img",if=none,format=raw,readonly=on,id=hd1 -device virtio-blk-pci,drive=hd1 \
    -netdev user,id=n0,hostfwd=tcp:127.0.0.1:"$port"-:22 -device virtio-net-pci,netdev=n0 \
    -device virtio-gpu-pci,xres=1280,yres=720 -device qemu-xhci -device usb-kbd \
    -display none -serial file:"$out/serial.log" "${extra[@]}" \
    -pidfile "$pidfile" -daemonize
echo "booting $img, serial $out/serial.log, ssh on 127.0.0.1:$port, pid $(cat "$pidfile")"

ssh_banner() {
    timeout 4 bash -c "exec 3<>/dev/tcp/127.0.0.1/$port && head -c 4 <&3" 2> /dev/null | grep -q SSH
}

waited=0
while [ "$waited" -lt "$secs" ]; do
    if ssh_banner; then
        echo "ssh banner after about $waited s"
        exit 0
    fi
    if grep -q 'login: ' "$out/serial.log" 2> /dev/null; then
        echo "login prompt after about $waited s, ssh gives no banner"
        exit 1
    fi
    sleep 5
    waited=$((waited + 5))
done
echo "no login prompt or ssh banner within $secs s"
exit 1

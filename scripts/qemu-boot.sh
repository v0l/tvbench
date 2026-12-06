#!/bin/bash
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
work=${TVBENCH_BUILD_DIR:-/mnt/data/cargo-target/tvbench-buildroot}
images=$work/output-qemu/images
out=${1:-$repo/out/qemu}
secs=${BOOT_SECS:-150}
mkdir -p "$out"
disk=$out/disk.img
cp --sparse=always "$images/tvbench-qemu.img" "$disk"
rm -f "$out/mon.sock"
timeout $((secs + 20)) qemu-system-aarch64 \
    -M virt -cpu cortex-a72 -smp 4 -m 3G \
    -kernel "$images/Image" \
    -append "root=PARTUUID=7b3c0bee-02 ro rootfstype=squashfs rootwait console=ttyAMA0,115200 console=tty1 loglevel=4" \
    -drive file="$disk",if=none,format=raw,id=hd0 -device virtio-blk-pci,drive=hd0 \
    -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
    -device virtio-gpu-pci,xres=1280,yres=720 -device qemu-xhci -device usb-kbd \
    -display none -serial file:"$out/serial.log" \
    -monitor unix:"$out/mon.sock",server,nowait &
pid=$!
sleep "$secs"
echo "screendump $out/screen.ppm" | socat - UNIX-CONNECT:"$out/mon.sock" >/dev/null || true
sleep 2
echo quit | socat - UNIX-CONNECT:"$out/mon.sock" >/dev/null || true
wait "$pid" || true

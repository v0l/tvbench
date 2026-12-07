#!/bin/bash
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
work=${TVBENCH_BUILD_DIR:-/mnt/data/cargo-target/tvbench-buildroot}
images=$work/output-qemu/images
out=${1:-$repo/out/qemu}
secs=${BOOT_SECS:-150}
mkdir -p "$out"
disk=$out/disk.img
if [ -z "${BOOT_KEEP_DISK:-}" ] || [ ! -e "$disk" ]; then
    cp --sparse=always "$images/tvbench-qemu.img" "$disk"
fi
if [ -n "${BOOT_ENV:-}" ]; then
    envfile=$(mktemp)
    printf '%s\n' $BOOT_ENV > "$envfile"
    mcopy -o -i "$disk@@512" "$envfile" ::tvbench.env
    rm -f "$envfile"
fi
for f in ${BOOT_COPY:-}; do
    mcopy -s -o -i "$disk@@512" "$f" ::
done
mon=$(mktemp -u /tmp/tvb-mon.XXXX)
timeout $((secs + 20)) qemu-system-aarch64 \
    -M virt -cpu cortex-a72 -smp 4 -m 3G \
    -kernel "$images/Image" \
    -append "${BOOT_CMDLINE:-root=PARTUUID=7b3c0bee-02 ro rootfstype=squashfs rootwait console=tty1 console=ttyAMA0,115200 loglevel=7 systemd.show_status=1 systemd.journald.forward_to_console=1} ${BOOT_APPEND:-}" \
    -drive file="$disk",if=none,format=raw,id=hd0 -device virtio-blk-pci,drive=hd0 \
    -netdev user,id=n0${SSH_PORT:+,hostfwd=tcp:127.0.0.1:$SSH_PORT-:22} -device virtio-net-pci,netdev=n0 \
    -device virtio-gpu-pci,xres=1280,yres=720 -device qemu-xhci -device usb-kbd \
    -display none -serial file:"$out/serial.log" \
    -monitor unix:"$mon",server,nowait ${QEMU_EXTRA:-} &
pid=$!
start=$SECONDS
for step in ${KEYS:-}; do
    at=${step%%:*}
    key=${step#*:}
    now=$((SECONDS - start))
    [ "$at" -gt "$now" ] && sleep $((at - now))
    echo "sendkey $key" | socat - UNIX-CONNECT:"$mon" >/dev/null || true
done
now=$((SECONDS - start))
[ "$secs" -gt "$now" ] && sleep $((secs - now))
echo "screendump $out/screen.ppm" | socat - UNIX-CONNECT:"$mon" >/dev/null || true
sleep 2
echo quit | socat - UNIX-CONNECT:"$mon" >/dev/null || true
wait "$pid" || true

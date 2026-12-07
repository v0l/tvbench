#!/bin/bash
set -eu
mkdir -p "${TARGET_DIR}/data" "${TARGET_DIR}/boot"
rm -f "${TARGET_DIR}/etc/os-release"
printf 'NAME=tvbench\nID=tvbench\nPRETTY_NAME="tvbench"\n' > "${TARGET_DIR}/usr/lib/os-release"
ln -sf ../usr/lib/os-release "${TARGET_DIR}/etc/os-release"
mkdir -p "${TARGET_DIR}/etc/systemd/system/multi-user.target.wants"
ln -sf /usr/lib/systemd/system/tvbench-growdata.service \
    "${TARGET_DIR}/etc/systemd/system/multi-user.target.wants/tvbench-growdata.service"
ln -sf /usr/lib/systemd/system/tvbench-timeline.service \
    "${TARGET_DIR}/etc/systemd/system/multi-user.target.wants/tvbench-timeline.service"
ln -sf /usr/lib/systemd/system/tvbench-hdmi-link.service \
    "${TARGET_DIR}/etc/systemd/system/multi-user.target.wants/tvbench-hdmi-link.service"
for unit in systemd-networkd.service systemd-networkd.socket systemd-networkd-wait-online.service \
    systemd-networkd-varlink.socket systemd-networkd-varlink-metrics.socket systemd-networkd-resolve-hook.socket \
    systemd-networkd-persistent-storage.service; do
    ln -sf /dev/null "${TARGET_DIR}/etc/systemd/system/${unit}"
done
fw="${TARGET_DIR}/lib/firmware/brcm"
if [ -d "${fw}" ]; then
    for ext in bin txt clm_blob; do
        src="${fw}/brcmfmac43455-sdio.raspberrypi,4-model-b.${ext}"
        dst="${fw}/brcmfmac43455-sdio.raspberrypi,5-model-b.${ext}"
        if [ -e "${src}" ] && [ ! -e "${dst}" ]; then
            ln -s "$(basename "${src}")" "${dst}"
        fi
    done
fi
exit 0

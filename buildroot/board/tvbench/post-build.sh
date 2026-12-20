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
mkdir -p "${TARGET_DIR}/var/log/journal"
for unit in tvbench-boot-record tvbench-boot-frame tvbench-journal-dir; do
    ln -sf "/usr/lib/systemd/system/${unit}.service" \
        "${TARGET_DIR}/etc/systemd/system/multi-user.target.wants/${unit}.service"
done
mkdir -p "${TARGET_DIR}/etc/systemd/system/sysinit.target.wants"
ln -sf /usr/lib/systemd/system/tvbench-splash.service \
    "${TARGET_DIR}/etc/systemd/system/sysinit.target.wants/tvbench-splash.service"
ln -sf /usr/lib/systemd/system/var-log-journal.mount \
    "${TARGET_DIR}/etc/systemd/system/sysinit.target.wants/var-log-journal.mount"
ln -sf /usr/lib/systemd/system/tvbench-hdmi-link.service \
    "${TARGET_DIR}/etc/systemd/system/multi-user.target.wants/tvbench-hdmi-link.service"
for unit in systemd-pstore.service systemd-networkd.service systemd-networkd.socket systemd-networkd-wait-online.service \
    systemd-networkd-varlink.socket systemd-networkd-varlink-metrics.socket systemd-networkd-resolve-hook.socket \
    systemd-networkd-persistent-storage.service getty@tty1.service; do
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
rm -rf "${TARGET_DIR}/root/.ssh"
rm -f "${TARGET_DIR}/etc/systemd/system/multi-user.target.wants/dropbear.service"
ln -sf /dev/null "${TARGET_DIR}/etc/systemd/system/dropbear.service"
rm -f "${TARGET_DIR}/etc/init.d/S50dropbear"
if [ -n "${TVBENCH_SSH_KEYS:-}" ]; then
    [ -s "${TVBENCH_SSH_KEYS}" ] || { echo "post-build: TVBENCH_SSH_KEYS is empty or missing" >&2; exit 1; }
    mkdir -p "${TARGET_DIR}/root/.ssh"
    cp "${TVBENCH_SSH_KEYS}" "${TARGET_DIR}/root/.ssh/authorized_keys"
    chmod 700 "${TARGET_DIR}/root" "${TARGET_DIR}/root/.ssh"
    chmod 600 "${TARGET_DIR}/root/.ssh/authorized_keys"
    echo "post-build: ssh keys installed for root"
else
    echo "post-build: ssh has no keys, nobody can log in"
fi
exit 0

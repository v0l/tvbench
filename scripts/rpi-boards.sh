#!/bin/bash
# shellcheck disable=SC2154

board_known() {
    case "$1" in rpi4 | rpi5) return 0 ;; *) return 1 ;; esac
}

board_kernel_pkg() {
    case "$1" in rpi4) echo linux-image-rpi-v8 ;; rpi5) echo linux-image-rpi-2712 ;; esac
}

board_kernel_suffix() {
    case "$1" in rpi4) echo rpi-v8 ;; rpi5) echo rpi-2712 ;; esac
}

board_other_suffix() {
    case "$1" in rpi4) echo rpi-2712 ;; rpi5) echo rpi-v8 ;; esac
}

board_boot_kernel() {
    case "$1" in rpi4) echo kernel8.img ;; rpi5) echo kernel_2712.img ;; esac
}

board_initramfs() {
    case "$1" in rpi4) echo initramfs8 ;; rpi5) echo initramfs_2712 ;; esac
}

board_boot_other_files() {
    case "$1" in
        rpi4) echo "kernel_2712.img initramfs_2712 bcm2712-d-rpi-5-b.dtb bcm2712-rpi-5-b.dtb bcm2712-rpi-500.dtb bcm2712-rpi-cm5-cm4io.dtb bcm2712-rpi-cm5-cm5io.dtb bcm2712-rpi-cm5l-cm4io.dtb bcm2712-rpi-cm5l-cm5io.dtb bcm2712d0-rpi-5-b.dtb" ;;
        rpi5) echo "kernel8.img initramfs8" ;;
    esac
}

board_config_lines() {
    case "$1" in
        rpi4) printf '%s\n' "[pi4]" "arm_boost=1" "[all]" ;;
        rpi5) printf '%s\n' "[pi5]" "dtoverlay=nospi10" "[all]" ;;
    esac
}

board_apply() {
    local boot=$2 f
    for f in $(board_boot_other_files "$board"); do
        rm -f "$boot/$f"
    done
    {
        grep -v '^$' "$boot/config.txt" | sed '/^\[pi5\]$/,/^\[all\]$/d; /^\[cm4\]$/,/^\[all\]$/d; /^\[cm5\]$/,/^\[all\]$/d'
        board_config_lines "$board"
    } > "$boot/config.new"
    mv "$boot/config.new" "$boot/config.txt"
    sed -i "s#root=PARTUUID=[^ ]*#root=PARTUUID=$TVBENCH_LABEL_ID-02#; s# resize\(\$\| \)#\1#g" "$boot/cmdline.txt"
    board_cmdline_apply "$boot/cmdline.txt"
}

board_cmdline_apply() {
    local cmd=$1 verb word
    while read -r verb word; do
        case $verb in
            drop) sed -i -E "s# $word( |\$)#\1#g; s#^$word( |\$)##" "$cmd" ;;
            add) grep -qw -- "$word" "$cmd" || sed -i "s#\$# $word#" "$cmd" ;;
        esac
    done < "$(dirname "${BASH_SOURCE[0]}")/boot-cmdline.conf"
}

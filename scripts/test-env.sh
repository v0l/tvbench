#!/bin/bash

tvbench_test_env() {
    local vars=("TVBENCH_DECODE=software" "TVBENCH_ISOLATE_LAN=1")
    if [ -f /usr/share/vulkan/icd.d/lvp_icd.json ] && [ -z "${VK_ICD_FILENAMES:-}" ]; then
        vars+=("VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json" "__EGL_VENDOR_LIBRARY_FILENAMES=/nonexistent")
    fi

    local v
    for v in "${vars[@]}"; do
        if [ -n "${NEXTEST_ENV:-}" ]; then
            printf '%s\n' "$v" >>"$NEXTEST_ENV"
        else
            export "${v?}"
        fi
        echo "test-env: $v" >&2
    done
}

tvbench_test_env

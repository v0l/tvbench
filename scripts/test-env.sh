#!/bin/bash

tvbench_test_env() {
    local repo target reg
    repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
    target=${CARGO_TARGET_DIR:-$repo/target}
    mkdir -p "$target" || return 1
    reg="$target/gst-registry-$(uname -m).bin"

    local vars=()
    if command -v gst-inspect-1.0 >/dev/null 2>&1; then
        GST_REGISTRY="$reg" gst-inspect-1.0 >/dev/null 2>&1
        if [ -s "$reg" ]; then
            vars+=("GST_REGISTRY=$reg" "GST_REGISTRY_UPDATE=no")
        fi
        local plugin ranks=""
        for plugin in nvcodec va vaapi v4l2codecs v4l2 qsv msdk; do
            ranks+=$(GST_REGISTRY="$reg" GST_REGISTRY_UPDATE=no gst-inspect-1.0 "$plugin" 2>/dev/null |
                awk '/^  [a-z0-9]+: / { name = $1; sub(":", "", name); if (name ~ /dec$|postproc$/) printf "%s:NONE,", name }')
        done
        if [ -n "$ranks" ]; then
            vars+=("GST_PLUGIN_FEATURE_RANK=${ranks%,}")
        fi
    fi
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

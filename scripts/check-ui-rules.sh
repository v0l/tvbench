#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
src=${UI_RULES_SRC:-$repo/crates/tv-app/src}
fail=0
bad() { echo "check-ui-rules: $1: $2" >&2; fail=1; }

views() {
    find "$src" -path "$src/view_*" -name '*.rs' | sort
}

rule() {
    local name=$1 pattern=$2
    shift 2
    local files=("$@")
    local hits
    hits=$(grep -nE "$pattern" "${files[@]}" 2>/dev/null || true)
    while IFS= read -r line; do
        [ -n "$line" ] && bad "$name" "${line#"$src"/}"
    done <<<"$hits"
}

mapfile -t view_files < <(views)
mapfile -t all_files < <(find "$src" -name '*.rs' | sort)

rule no-egui '(^|[^_a-z])egui(::|_)' "${all_files[@]}"
rule no-winit-in-views 'winit::|tv_core::input::Event|glass_bench_core::input::Event' "${view_files[@]}"
rule no-private-toast 'struct Toast\b' "${all_files[@]}"
rule no-private-cardlook 'struct CardLook\b' "${all_files[@]}"
rule no-hit-test-in-views '\.contains\((at|x|px|pos|pointer)' "${view_files[@]}"
rule settings-storage '"[^"]*\.json"|std::fs::write' "${view_files[@]}" "$src/settings_rows.rs" "$src/settings_registry.rs"
rule no-frame-lerp-scroll 'scroll[a-z_]* \+= \(' "${view_files[@]}"

text_owners='text_widget.rs|osk.rs|view_search.rs|view_setup/paint.rs|view_sources/paint.rs'
for f in "${all_files[@]}"; do
    rel=${f#"$src"/}
    if [[ ! $rel =~ ^($text_owners)$ ]] && grep -qE 'caret_x|fn paint_caret|display\(\)\.caret' "$f"; then
        if [[ $rel != app/pointer_input.rs && $rel != pointer.rs ]]; then
            bad text-field-owner "$rel paints or measures a text caret; use text_widget::paint"
        fi
    fi
done

for f in "${view_files[@]}"; do
    n=$(wc -l <"$f")
    [ "$n" -gt 600 ] && bad max-view-lines "${f#"$src"/} has $n lines, split it into a module"
done

[ "$fail" = 0 ] && echo "check-ui-rules: ok"
exit "$fail"

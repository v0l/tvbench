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
mapfile -t plain_view_files < <(printf '%s\n' "${view_files[@]}" | grep -v "^$src/view_settings/")
rule no-winit-in-views 'winit::|tv_core::input::Event|glass_bench_core::input::Event' "${plain_view_files[@]}"
rule no-private-toast 'struct Toast\b' "${all_files[@]}"
rule no-private-cardlook 'struct CardLook\b' "${all_files[@]}"
rule no-hit-test-in-views '\.contains\((at|x|px|pos|pointer)' "${view_files[@]}"
rule settings-storage '"[^"]*\.json"|std::fs::write' "${view_files[@]}" "$src/settings_rows.rs" "$src/settings_registry.rs"
rule no-frame-lerp-scroll 'scroll[a-z_]* \+= \(' "${view_files[@]}"

hover_scroll=$(awk '
    FNR == 1 { on = 0 }
    /^    (pub )?(\(crate\) )?fn (hover|player_hover|focus_at|focus_cell)\(/ { on = 1 }
    on && /(scroll_to|ensure_visible|set_offset|follow_focus|\.wheel\(|\.restore\()/ { print FILENAME":"FNR": "$0 }
    on && /^    }$/ { on = 0 }
' "${all_files[@]}")
[ -n "$hover_scroll" ] && bad no-scroll-from-hover "$hover_scroll"

mapfile -t settings_files < <(find "$src/view_settings" -name '*.rs' | sort)
rule shared-look '(^|[^a-zA-Z])(SurfaceStyle::new|Stack::new)|look\.set\(|Fx::(Fill|Glow|Border)|Theme::cinema|glass_row_style' "${settings_files[@]}"
mapfile -t row_painters < <(printf '%s\n' "$src/live_paint.rs" "$src/panel.rs")
rule shared-row-surface 'p\.fill\(rect, (18|24|28|30|36)\.0, paper' "${row_painters[@]}"
rule settings-rows-on-widgets 'p\.(fill|glow|text|push_clip)\(|ui::glass\(|TextStyle::new\(|paint_row\(' "${settings_files[@]}" "$src/settings_rows.rs"

text_owners='text_widget.rs|osk.rs|view_search.rs|view_setup/paint.rs|view_sources/paint.rs'
for f in "${all_files[@]}"; do
    rel=${f#"$src"/}
    if [[ ! $rel =~ ^($text_owners)$ ]] && grep -qE 'caret_x|fn paint_caret|display\(\)\.caret' "$f"; then
        if [[ $rel != app/pointer_input.rs ]]; then
            bad text-field-owner "$rel paints or measures a text caret; use text_widget::paint"
        fi
    fi
done

for f in "${view_files[@]}"; do
    n=$(wc -l <"$f")
    [ "$n" -gt 600 ] && bad max-view-lines "${f#"$src"/} has $n lines, split it into a module"
done

allow=${PAINTER_ALLOWLIST:-$repo/scripts/painter-allowlist.txt}
painters=$(grep -nE '^\s*(pub(\([a-z]+\))? )?fn paint_[a-z0-9_]+' "${all_files[@]}" 2>/dev/null |
    sed -E "s#^$src/##; s#^([^:]+):[0-9]+:.*fn (paint_[a-z0-9_]+).*#\1 \2#" | sort)
while IFS= read -r p; do
    [ -z "$p" ] && continue
    grep -qxF "$p" "$allow" || bad no-new-painter "$p is a new tvbench painter; build it from glass_bench_widgets or add the part to glass_bench"
done <<<"$painters"
while IFS= read -r a; do
    [ -z "$a" ] && continue
    grep -qxF "$a" <<<"$painters" || bad painter-allowlist-shrinks "$a is gone; delete its line from scripts/painter-allowlist.txt"
done <"$allow"

[ "$fail" = 0 ] && echo "check-ui-rules: ok"
exit "$fail"

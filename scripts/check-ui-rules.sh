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

direct_paint_ceiling=${DIRECT_PAINT_CEILING:-22}
direct_painters=$(printf '%s\n' "${all_files[@]}" | xargs awk '
    FNR == 1 { fn = "" }
    /^[ ]*(pub(\([a-z]+\))? )?(const )?fn [A-Za-z0-9_]+/ {
        s = $0
        sub(/^[ ]*(pub(\([a-z]+\))? )?(const )?fn /, "", s)
        sub(/[^A-Za-z0-9_].*/, "", s)
        fn = s
    }
    /(^|[^A-Za-z_])(p|painter)\.(fill|text|glow|ring|image|image_cover|radial|line|shadow)\(([^)]|$)/ {
        if (fn != "") calls[FILENAME " " fn]++
    }
    END { for (k in calls) print k }' | sed "s#^$src/##" | sort)
direct_count=$(grep -c . <<<"$direct_painters")
if [ "$direct_count" -gt "$direct_paint_ceiling" ]; then
    bad direct-paint "$direct_count functions draw with Painter primitives (fill, text, glow, ring, image, radial, line, shadow), ceiling $direct_paint_ceiling; build them from glass_bench_widgets or add the part to glass_bench. Found: $(tr '\n' ',' <<<"$direct_painters")"
fi

[ "$fail" = 0 ] && echo "check-ui-rules: ok"
exit "$fail"

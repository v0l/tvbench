#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail=0

expect() {
    local name=$1 file=$2 body=$3
    rm -rf "$tmp/src"
    mkdir -p "$tmp/src/view_demo" "$tmp/src/view_settings"
    printf '%s\n' "$body" >"$tmp/src/$file"
    out=$(UI_RULES_SRC="$tmp/src" "$repo/scripts/check-ui-rules.sh" 2>&1)
    if ! grep -q "check-ui-rules: $name:" <<<"$out"; then
        echo "test-ui-rules: $name did not fire for $file" >&2
        fail=1
    fi
}

expect no-egui view_demo/mod.rs 'use egui::Ui;'
expect shared-look view_settings/mod.rs 'let s = SurfaceStyle::new(rest);'
expect shared-row-surface live_paint.rs 'p.fill(rect, 30.0, paper(0.08));'
expect no-winit-in-views view_demo/mod.rs 'fn f(e: winit::event::WindowEvent) {}'
expect no-private-toast app.rs 'struct Toast { text: String }'
expect no-private-cardlook ui.rs 'struct CardLook { focus: f32 }'
expect no-hit-test-in-views view_demo/mod.rs 'if rect.contains(at.0, at.1) {}'
expect settings-storage view_demo/mod.rs 'let p = "prefs.json";'
expect no-frame-lerp-scroll view_demo/mod.rs 'self.scroll += (to - self.scroll) * 0.25;'
expect text-field-owner view_demo/mod.rs 'let caret_x = 4.0;'
expect max-view-lines view_demo/mod.rs "$(for i in $(seq 610); do echo "const A$i: u8 = 0;"; done)"

expect_direct() {
    local name=$1 body=$2 ceiling=$3 should=$4
    rm -rf "$tmp/src"
    mkdir -p "$tmp/src/view_demo" "$tmp/src/view_settings"
    printf '%s\n' "$body" >"$tmp/src/view_demo/mod.rs"
    out=$(UI_RULES_SRC="$tmp/src" DIRECT_PAINT_CEILING="$ceiling" "$repo/scripts/check-ui-rules.sh" 2>&1)
    if grep -q "check-ui-rules: $name:" <<<"$out"; then fired=yes; else fired=no; fi
    if [ "$fired" != "$should" ]; then
        echo "test-ui-rules: $name fired=$fired, wanted $should for ceiling $ceiling" >&2
        fail=1
    fi
}
expect_direct direct-paint $'fn show(p: &mut Painter) {\n    p.fill(rect, 8.0, color);\n}' 0 yes
expect_direct direct-paint $'fn show(p: &mut Painter) {\n    p.text(0.0, 0.0, "x", style);\n}' 0 yes
expect_direct direct-paint $'fn show_menu(p: &mut Painter) {\n    glass_bench_ui::glass(p, rect);\n}' 0 no
expect_direct direct-paint $'fn paint_menu(p: &mut Painter) {\n    st.menu.show(p, rect);\n}' 0 no
expect_direct direct-paint $'fn show(p: &mut Painter) {\n    p.fill(rect, 8.0, color);\n}' 1 no

rm -rf "$tmp/src"
mkdir -p "$tmp/src/view_demo"
echo 'fn ok() {}' >"$tmp/src/view_demo/mod.rs"
UI_RULES_SRC="$tmp/src" DIRECT_PAINT_CEILING=0 "$repo/scripts/check-ui-rules.sh" >/dev/null || {
    echo "test-ui-rules: a clean tree failed" >&2
    fail=1
}

[ "$fail" = 0 ] && echo "test-ui-rules: ok"
exit "$fail"

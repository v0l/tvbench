#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)

fake_dep() {
    local path=$1 crate=$2 msg=$3
    rm -rf "$path"
    mkdir -p "$path/src"
    local pname="lumina_video_core"
    case "$crate" in
        glass_bench_core) pname=glass_bench_core ;;
        glass_bench_ui) pname=glass_bench_ui ;;
        hwmedia) pname=hwmedia ;;
    esac
    cat > "$path/Cargo.toml" <<EOF
[package]
name = "$pname"
version = "0.0.0"
edition = "2021"
EOF
    echo "pub fn f() {}" > "$path/src/lib.rs"
    git -C "$path" init -q -b main
    git -C "$path" config user.email t@example.com
    git -C "$path" config user.name t
    git -C "$path" add -A
    git -C "$path" commit -qm "$msg"
}

fixture=$(mktemp -d)
trap 'rm -rf "$fixture"' EXIT

make_tree() {
    local dir=$1
    mkdir -p "$dir/crates/tv-app/src" "$dir/scripts" "$dir/remotes"
    echo "" > "$dir/crates/tv-app/src/lib.rs"
    cp "$repo/scripts/check-pins.sh" "$dir/scripts/check-pins.sh"
}

write_pins() {
    local dir=$1 gbrev=$2 lumrev=$3 extra=${4:-}
    local gb="$dir/remotes/glass_bench" lum="$dir/remotes/lumina-video" hw="$dir/remotes/hwmedia"
    cat > "$dir/Cargo.toml" <<EOF
[workspace]
members = ["crates/tv-app"]

[workspace.dependencies]
glass_bench_core = { git = "file://$gb", rev = "$gbrev" }
lumina_video_core = { git = "file://$lum", rev = "$lumrev" }
hwmedia = { git = "file://$hw" }
$extra
EOF
    local extra_dep=""
    [ -n "$extra" ] && extra_dep="glass_bench_ui = { workspace = true }"
    cat > "$dir/crates/tv-app/Cargo.toml" <<EOF
[package]
name = "tv-app"
version = "0.0.0"
edition = "2021"

[dependencies]
glass_bench_core = { workspace = true }
lumina_video_core = { workspace = true }
hwmedia = { workspace = true }
$extra_dep
EOF
}

run_check() {
    local dir=$1
    (cd "$dir" && FAKE_REMOTE_DIR="$dir/remotes" scripts/check-pins.sh "$dir" 2>&1)
}

pass=0
fail=0
ok() { echo "ok - $1"; pass=$((pass + 1)); }
bad() { echo "not ok - $1"; fail=$((fail + 1)); }

d="$fixture/ok"
make_tree "$d/tree"
fake_dep "$d/tree/remotes/glass_bench" glass_bench_core glass-one
fake_dep "$d/tree/remotes/lumina-video" lumina_video_core lumina-one
fake_dep "$d/tree/remotes/hwmedia" hwmedia hw-one
gbrev=$(git -C "$d/tree/remotes/glass_bench" rev-parse HEAD)
lumrev=$(git -C "$d/tree/remotes/lumina-video" rev-parse HEAD)
write_pins "$d/tree" "$gbrev" "$lumrev"
out=$(run_check "$d/tree"); rc=$?
if [ $rc -eq 0 ]; then ok "one rev per owned dependency at the remote heads passes"; else bad "one rev at the remote heads passes: $out"; fi

d="$fixture/two-revs"
make_tree "$d/tree"
fake_dep "$d/tree/remotes/glass_bench" glass_bench_core glass-one
fake_dep "$d/tree/remotes/lumina-video" lumina_video_core lumina-one
fake_dep "$d/tree/remotes/hwmedia" hwmedia hw-one
fake_dep "$d/gb2" glass_bench_core glass-one
gbrev=$(git -C "$d/tree/remotes/glass_bench" rev-parse HEAD)
lumrev=$(git -C "$d/tree/remotes/lumina-video" rev-parse HEAD)
write_pins "$d/tree" "$gbrev" "$lumrev" "glass_bench_ui = { git = \"file://$d/gb2\" }"
out=$(run_check "$d/tree"); rc=$?
if [ $rc -ne 0 ] && echo "$out" | grep -qi "revs\|more than one\|second"; then ok "two revs for one repo fail"; else bad "two revs for one repo fail (rc=$rc): $out"; fi

d="$fixture/branch"
make_tree "$d/tree"
fake_dep "$d/tree/remotes/glass_bench" glass_bench_core glass-one
fake_dep "$d/tree/remotes/lumina-video" lumina_video_core lumina-one
fake_dep "$d/tree/remotes/hwmedia" hwmedia hw-one
lumrev=$(git -C "$d/tree/remotes/lumina-video" rev-parse HEAD)
write_pins "$d/tree" x "$lumrev"
sed -i "s|rev = \"x\"|branch = \"main\"|" "$d/tree/Cargo.toml"
out=$(run_check "$d/tree"); rc=$?
if [ $rc -ne 0 ] && echo "$out" | grep -qi "branch"; then ok "a branch pin fails"; else bad "a branch pin fails (rc=$rc): $out"; fi

d="$fixture/stale"
make_tree "$d/tree"
fake_dep "$d/tree/remotes/glass_bench" glass_bench_core glass-first
fake_dep "$d/tree/remotes/lumina-video" lumina_video_core lumina-one
fake_dep "$d/tree/remotes/hwmedia" hwmedia hw-one
git -C "$d/tree/remotes/glass_bench" commit -q --allow-empty -m "Add svg slot"
gbrev=$(git -C "$d/tree/remotes/glass_bench" log --format=%H | sed -n 2p)
lumrev=$(git -C "$d/tree/remotes/lumina-video" rev-parse HEAD)
write_pins "$d/tree" "$gbrev" "$lumrev"
out=$(run_check "$d/tree"); rc=$?
if [ $rc -ne 0 ] && echo "$out" | grep -q "behind" && echo "$out" | grep -q "Add svg slot"; then ok "a stale pin fails with the commit count and subjects"; else bad "a stale pin fails with the commit count and subjects (rc=$rc): $out"; fi

d="$fixture/expired"
make_tree "$d/tree"
fake_dep "$d/tree/remotes/glass_bench" glass_bench_core glass-first
fake_dep "$d/tree/remotes/lumina-video" lumina_video_core lumina-one
fake_dep "$d/tree/remotes/hwmedia" hwmedia hw-one
git -C "$d/tree/remotes/glass_bench" commit -q --allow-empty -m "later change"
gbrev=$(git -C "$d/tree/remotes/glass_bench" log --format=%H | sed -n 2p)
lumrev=$(git -C "$d/tree/remotes/lumina-video" rev-parse HEAD)
write_pins "$d/tree" "$gbrev" "$lumrev"
cat > "$d/tree/scripts/pins-allowed.toml" <<EOF
[[allow]]
repo = "glass_bench"
rev = "$gbrev"
reason = "waiting on the svg example merge"
expires = "2020-01-01"
EOF
out=$(run_check "$d/tree"); rc=$?
if [ $rc -ne 0 ] && echo "$out" | grep -qi "expired"; then ok "an allowlist entry past its expiry fails"; else bad "an allowlist entry past its expiry fails (rc=$rc): $out"; fi

d="$fixture/valid"
make_tree "$d/tree"
fake_dep "$d/tree/remotes/glass_bench" glass_bench_core glass-first
fake_dep "$d/tree/remotes/lumina-video" lumina_video_core lumina-one
fake_dep "$d/tree/remotes/hwmedia" hwmedia hw-one
git -C "$d/tree/remotes/glass_bench" commit -q --allow-empty -m "later change"
gbrev=$(git -C "$d/tree/remotes/glass_bench" log --format=%H | sed -n 2p)
lumrev=$(git -C "$d/tree/remotes/lumina-video" rev-parse HEAD)
write_pins "$d/tree" "$gbrev" "$lumrev"
cat > "$d/tree/scripts/pins-allowed.toml" <<EOF
[[allow]]
repo = "glass_bench"
rev = "$gbrev"
reason = "waiting on the svg example merge"
expires = "2099-01-01"
EOF
out=$(run_check "$d/tree"); rc=$?
if [ $rc -eq 0 ]; then ok "an allowlist entry with a reason and a future expiry passes while valid"; else bad "an allowlist entry with a reason and a future expiry passes while valid: $out"; fi

chain_tree() {
    local d=$1
    make_tree "$d/tree"
    fake_dep "$d/tree/remotes/glass_bench" glass_bench_core glass-one
    fake_dep "$d/tree/remotes/hwmedia" hwmedia hw-one
    git -C "$d/tree/remotes/hwmedia" commit -q --allow-empty -m "Windows sink fixtures"
    hwold=$(git -C "$d/tree/remotes/hwmedia" log --format=%H | sed -n 2p)
    fake_dep "$d/tree/remotes/lumina-video" lumina_video_core lumina-one
    printf '\n[package.metadata.pins]\nhwmedia = { git = "x", rev = "%s" }\n' "$hwold" >> "$d/tree/remotes/lumina-video/Cargo.toml"
    git -C "$d/tree/remotes/lumina-video" commit -qam "Pin hwmedia"
    gbrev=$(git -C "$d/tree/remotes/glass_bench" rev-parse HEAD)
    lumrev=$(git -C "$d/tree/remotes/lumina-video" rev-parse HEAD)
    write_pins "$d/tree" "$gbrev" "$lumrev"
}

d="$fixture/chain_ok"
chain_tree "$d"
sed -i "s|^hwmedia = .*|hwmedia = { git = \"file://$d/tree/remotes/hwmedia\", rev = \"$hwold\" }|" "$d/tree/Cargo.toml"
out=$(run_check "$d/tree"); rc=$?
if [ $rc -eq 0 ]; then ok "hwmedia at the rev lumina pins passes while behind its own main"; else bad "hwmedia at the rev lumina pins passes (rc=$rc): $out"; fi

d="$fixture/chain_off"
chain_tree "$d"
hwnew=$(git -C "$d/tree/remotes/hwmedia" rev-parse HEAD)
sed -i "s|^hwmedia = .*|hwmedia = { git = \"file://$d/tree/remotes/hwmedia\", rev = \"$hwnew\" }|" "$d/tree/Cargo.toml"
out=$(run_check "$d/tree"); rc=$?
if [ $rc -ne 0 ] && echo "$out" | grep -q "differs from the rev lumina-video pins"; then ok "hwmedia ahead of the rev lumina pins fails"; else bad "hwmedia ahead of the rev lumina pins fails (rc=$rc): $out"; fi

echo "test-check-pins: $pass passed, $fail failed"
[ "$fail" -eq 0 ]
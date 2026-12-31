#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)

fake_dep() {
    local path=$1 crate=$2 msg=$3
    rm -rf "$path"
    mkdir -p "$path/src"
    local pname="lumina_video_core"
    case "$crate" in
        glasswork_core) pname=glasswork_core ;;
        glasswork_ui) pname=glasswork_ui ;;
        hwmedia) pname=hwmedia ;;
        sharebench) pname=sharebench ;;
        lumina-video-core) pname=lumina-video-core ;;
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
    fake_dep "$dir/remotes/sharebench" sharebench share-one
}

write_pins() {
    local dir=$1 gbrev=$2 lumrev=$3 extra=${4:-}
    local gb="$dir/remotes/glasswork" lum="$dir/remotes/lumina-video" hw="$dir/remotes/hwmedia"
    cat > "$dir/Cargo.toml" <<EOF
[workspace]
members = ["crates/tv-app"]

[workspace.dependencies]
glasswork_core = { git = "file://$gb", rev = "$gbrev" }
lumina_video_core = { git = "file://$lum", rev = "$lumrev" }
hwmedia = { git = "file://$hw" }
sharebench = { git = "file://$dir/remotes/sharebench", rev = "$(git -C "$dir/remotes/sharebench" rev-parse HEAD)" }
$extra
EOF
    local extra_dep=""
    [ -n "$extra" ] && extra_dep="glasswork_ui = { workspace = true }"
    cat > "$dir/crates/tv-app/Cargo.toml" <<EOF
[package]
name = "tv-app"
version = "0.0.0"
edition = "2021"

[dependencies]
glasswork_core = { workspace = true }
lumina_video_core = { workspace = true }
hwmedia = { workspace = true }
sharebench = { workspace = true }
$extra_dep
EOF
}

run_check() {
    local dir=$1
    shift
    (cd "$dir" && GITHUB_ACTIONS= FAKE_REMOTE_DIR="$dir/remotes" scripts/check-pins.sh "$@" "$dir" 2>&1)
}

pass=0
fail=0
ok() { echo "ok - $1"; pass=$((pass + 1)); }
bad() { echo "not ok - $1"; fail=$((fail + 1)); }

d="$fixture/ok"
make_tree "$d/tree"
fake_dep "$d/tree/remotes/glasswork" glasswork_core glass-one
fake_dep "$d/tree/remotes/lumina-video" lumina_video_core lumina-one
fake_dep "$d/tree/remotes/hwmedia" hwmedia hw-one
gbrev=$(git -C "$d/tree/remotes/glasswork" rev-parse HEAD)
lumrev=$(git -C "$d/tree/remotes/lumina-video" rev-parse HEAD)
write_pins "$d/tree" "$gbrev" "$lumrev"
out=$(run_check "$d/tree"); rc=$?
if [ $rc -eq 0 ]; then ok "one rev per owned dependency at the remote heads passes"; else bad "one rev at the remote heads passes: $out"; fi

d="$fixture/two-revs"
make_tree "$d/tree"
fake_dep "$d/tree/remotes/glasswork" glasswork_core glass-one
fake_dep "$d/tree/remotes/lumina-video" lumina_video_core lumina-one
fake_dep "$d/tree/remotes/hwmedia" hwmedia hw-one
gbrev=$(git -C "$d/tree/remotes/glasswork" rev-parse HEAD)
lumrev=$(git -C "$d/tree/remotes/lumina-video" rev-parse HEAD)
sed -i 's/glasswork_core/glasswork_ui/' "$d/tree/remotes/glasswork/Cargo.toml"
git -C "$d/tree/remotes/glasswork" commit -qam glass-two
gb2rev=$(git -C "$d/tree/remotes/glasswork" rev-parse HEAD)
write_pins "$d/tree" "$gbrev" "$lumrev" "glasswork_ui = { git = \"file://$d/tree/remotes/glasswork\", rev = \"$gb2rev\" }"
out=$(run_check "$d/tree"); rc=$?
if [ $rc -ne 0 ] && echo "$out" | grep -q "2 revs"; then ok "two revs for one repo fail"; else bad "two revs for one repo fail (rc=$rc): $out"; fi
out=$(run_check "$d/tree" --require-latest); rc=$?
if [ $rc -ne 0 ] && echo "$out" | grep -q "2 revs"; then ok "two revs for one repo fail with --require-latest"; else bad "two revs fail with --require-latest (rc=$rc): $out"; fi

d="$fixture/branch"
make_tree "$d/tree"
fake_dep "$d/tree/remotes/glasswork" glasswork_core glass-one
fake_dep "$d/tree/remotes/lumina-video" lumina_video_core lumina-one
fake_dep "$d/tree/remotes/hwmedia" hwmedia hw-one
lumrev=$(git -C "$d/tree/remotes/lumina-video" rev-parse HEAD)
write_pins "$d/tree" x "$lumrev"
sed -i "s|rev = \"x\"|branch = \"main\"|" "$d/tree/Cargo.toml"
out=$(run_check "$d/tree"); rc=$?
if [ $rc -ne 0 ] && echo "$out" | grep -qi "branch"; then ok "a branch pin fails"; else bad "a branch pin fails (rc=$rc): $out"; fi
out=$(run_check "$d/tree" --require-latest); rc=$?
if [ $rc -ne 0 ] && echo "$out" | grep -q "pinned by branch"; then ok "a branch pin fails with --require-latest"; else bad "a branch pin fails with --require-latest (rc=$rc): $out"; fi

d="$fixture/path"
make_tree "$d/tree"
fake_dep "$d/tree/remotes/glasswork" glasswork_core glass-one
fake_dep "$d/tree/remotes/lumina-video" lumina_video_core lumina-one
fake_dep "$d/tree/remotes/hwmedia" hwmedia hw-one
fake_dep "$d/tree/local/glasswork" glasswork_core glass-local
gbrev=$(git -C "$d/tree/remotes/glasswork" rev-parse HEAD)
lumrev=$(git -C "$d/tree/remotes/lumina-video" rev-parse HEAD)
write_pins "$d/tree" "$gbrev" "$lumrev"
printf '\n[patch."file://%s"] # v0l\nglasswork_core = { path = "local/glasswork" }\n' "$d/tree/remotes/glasswork" >> "$d/tree/Cargo.toml"
for flag in "" --require-latest; do
    out=$(run_check "$d/tree" $flag); rc=$?
    if [ $rc -ne 0 ] && echo "$out" | grep -q "override is not allowed"; then ok "a path override fails $flag"; else bad "a path override fails $flag (rc=$rc): $out"; fi
done

d="$fixture/stale"
make_tree "$d/tree"
fake_dep "$d/tree/remotes/glasswork" glasswork_core glass-first
fake_dep "$d/tree/remotes/lumina-video" lumina_video_core lumina-one
fake_dep "$d/tree/remotes/hwmedia" hwmedia hw-one
git -C "$d/tree/remotes/glasswork" commit -q --allow-empty -m "Add svg slot"
gbrev=$(git -C "$d/tree/remotes/glasswork" log --format=%H | sed -n 2p)
lumrev=$(git -C "$d/tree/remotes/lumina-video" rev-parse HEAD)
write_pins "$d/tree" "$gbrev" "$lumrev"
out=$(run_check "$d/tree"); rc=$?
if [ $rc -eq 0 ] && echo "$out" | grep -q "WARNING glasswork pin .* 1 commit(s) behind" && echo "$out" | grep -q "Add svg slot"; then ok "a stale pin warns with the commit count and subjects"; else bad "a stale pin warns with the commit count and subjects (rc=$rc): $out"; fi
out=$(run_check "$d/tree" --require-latest); rc=$?
if [ $rc -ne 0 ] && echo "$out" | grep -q "1 commit(s) behind" && echo "$out" | grep -q "Add svg slot"; then ok "a stale pin fails with --require-latest"; else bad "a stale pin fails with --require-latest (rc=$rc): $out"; fi
out=$(cd "$d/tree" && GITHUB_ACTIONS=true FAKE_REMOTE_DIR="$d/tree/remotes" scripts/check-pins.sh "$d/tree" 2>&1)
if echo "$out" | grep -q "^::warning::check-pins: glasswork"; then ok "a stale pin is annotated in CI"; else bad "a stale pin is annotated in CI: $out"; fi
for i in $(seq 50); do git -C "$d/tree/remotes/glasswork" commit -q --allow-empty -m "more $i"; done
out=$(run_check "$d/tree" --require-latest); rc=$?
if [ $rc -ne 0 ] && echo "$out" | grep -q "behind"; then ok "a pin older than the fetched history fails with --require-latest"; else bad "a pin older than the fetched history fails with --require-latest (rc=$rc): $out"; fi
rm -rf "$d/tree/remotes/glasswork"
out=$(run_check "$d/tree"); rc=$?
if [ $rc -eq 0 ] && echo "$out" | grep -q "WARNING no network"; then ok "unreadable remote heads only warn"; else bad "unreadable remote heads only warn (rc=$rc): $out"; fi
out=$(run_check "$d/tree" --require-latest); rc=$?
if [ $rc -ne 0 ] && echo "$out" | grep -q "cannot be verified"; then ok "--require-latest fails when the remote heads cannot be read"; else bad "--require-latest fails when the remote heads cannot be read (rc=$rc): $out"; fi

d="$fixture/expired"
make_tree "$d/tree"
fake_dep "$d/tree/remotes/glasswork" glasswork_core glass-first
fake_dep "$d/tree/remotes/lumina-video" lumina_video_core lumina-one
fake_dep "$d/tree/remotes/hwmedia" hwmedia hw-one
git -C "$d/tree/remotes/glasswork" commit -q --allow-empty -m "later change"
gbrev=$(git -C "$d/tree/remotes/glasswork" log --format=%H | sed -n 2p)
lumrev=$(git -C "$d/tree/remotes/lumina-video" rev-parse HEAD)
write_pins "$d/tree" "$gbrev" "$lumrev"
cat > "$d/tree/scripts/pins-allowed.toml" <<EOF
[[allow]]
repo = "glasswork"
rev = "$gbrev"
reason = "waiting on the svg example merge"
expires = "2020-01-01"
EOF
out=$(run_check "$d/tree"); rc=$?
if [ $rc -eq 0 ] && echo "$out" | grep -q "WARNING .*expired"; then ok "an allowlist entry past its expiry warns"; else bad "an allowlist entry past its expiry warns (rc=$rc): $out"; fi
out=$(run_check "$d/tree" --require-latest); rc=$?
if [ $rc -ne 0 ] && echo "$out" | grep -qi "expired"; then ok "an allowlist entry past its expiry fails with --require-latest"; else bad "an allowlist entry past its expiry fails with --require-latest (rc=$rc): $out"; fi

d="$fixture/valid"
make_tree "$d/tree"
fake_dep "$d/tree/remotes/glasswork" glasswork_core glass-first
fake_dep "$d/tree/remotes/lumina-video" lumina_video_core lumina-one
fake_dep "$d/tree/remotes/hwmedia" hwmedia hw-one
git -C "$d/tree/remotes/glasswork" commit -q --allow-empty -m "later change"
gbrev=$(git -C "$d/tree/remotes/glasswork" log --format=%H | sed -n 2p)
lumrev=$(git -C "$d/tree/remotes/lumina-video" rev-parse HEAD)
write_pins "$d/tree" "$gbrev" "$lumrev"
cat > "$d/tree/scripts/pins-allowed.toml" <<EOF
[[allow]]
repo = "glasswork"
rev = "$gbrev"
reason = "waiting on the svg example merge"
expires = "2099-01-01"
EOF
out=$(run_check "$d/tree" --require-latest); rc=$?
if [ $rc -eq 0 ]; then ok "an allowlist entry with a reason and a future expiry passes while valid"; else bad "an allowlist entry with a reason and a future expiry passes while valid: $out"; fi

chain_tree() {
    local d=$1
    make_tree "$d/tree"
    fake_dep "$d/tree/remotes/glasswork" glasswork_core glass-one
    fake_dep "$d/tree/remotes/hwmedia" hwmedia hw-one
    git -C "$d/tree/remotes/hwmedia" commit -q --allow-empty -m "Windows sink fixtures"
    hwold=$(git -C "$d/tree/remotes/hwmedia" log --format=%H | sed -n 2p)
    fake_dep "$d/tree/remotes/lumina-video" lumina_video_core lumina-one
    printf '\n[package.metadata.pins]\nhwmedia = { git = "x", rev = "%s" }\n' "$hwold" >> "$d/tree/remotes/lumina-video/Cargo.toml"
    git -C "$d/tree/remotes/lumina-video" commit -qam "Pin hwmedia"
    gbrev=$(git -C "$d/tree/remotes/glasswork" rev-parse HEAD)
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

bump_tree() {
    local d=$1 tree=$d/tree gb=$d/remotes/glasswork lum=$d/remotes/lumina-video
    fake_dep "$gb" glasswork_core glass-one
    git -C "$gb" commit -q --allow-empty -m glass-two
    local gbold
    gbold=$(git -C "$gb" rev-parse HEAD~1)
    fake_dep "$lum" lumina-video-core lumina-one
    git -C "$lum" commit -q --allow-empty -m lumina-two
    local lumold
    lumold=$(git -C "$lum" rev-parse HEAD~1)
    mkdir -p "$tree/crates/tv-core/src" "$tree/crates/tv-app/src" "$tree/crates/tv-android/src" "$tree/scripts"
    for crate in tv-core tv-app tv-android; do
        echo "" > "$tree/crates/$crate/src/lib.rs"
        printf '[package]\nname = "%s"\nversion = "0.0.0"\nedition = "2021"\n\n[dependencies]\n' "$crate" > "$tree/crates/$crate/Cargo.toml"
        if [ "$crate" = tv-core ]; then
            printf 'glasswork_core = { workspace = true }\n' >> "$tree/crates/$crate/Cargo.toml"
        fi
        printf 'lumina-video-core = { default-features = false, git = "file://%s", rev = "%s" }\n' "$lum" "$lumold" >> "$tree/crates/$crate/Cargo.toml"
    done
    printf '[workspace]\nmembers = ["crates/tv-core", "crates/tv-app", "crates/tv-android"]\n\n[workspace.dependencies]\nglasswork_core = { git = "file://%s", rev = "%s" }\nlumina-video-core = { git = "file://%s", rev = "%s" }\n' "$gb" "$gbold" "$lum" "$lumold" > "$tree/Cargo.toml"
    cp "$repo/scripts/check-pins.sh" "$tree/scripts/check-pins.sh"
    cp "$repo/scripts/bump-pins.sh" "$tree/scripts/bump-pins.sh"
    chmod +x "$tree/scripts/check-pins.sh" "$tree/scripts/bump-pins.sh"
    git -C "$tree" init -q -b main
    git -C "$tree" config user.email t@example.com
    git -C "$tree" config user.name t
    git -C "$tree" add -A
    git -C "$tree" commit -qm fixture
}

run_bump() {
    local d=$1
    shift
    (cd "$d/tree" && FAKE_REMOTE_DIR="$d/remotes" PATH="${BUMP_PATH:-$PATH}" scripts/bump-pins.sh "$@" 2>&1)
}

d="$fixture/bump_lumina"
bump_tree "$d"
lumnew=$(git -C "$d/remotes/lumina-video" rev-parse HEAD)
out=$(run_bump "$d" lumina-video); rc=$?
okpins=1
for f in "$d/tree/Cargo.toml" "$d/tree/crates/tv-core/Cargo.toml" "$d/tree/crates/tv-app/Cargo.toml" "$d/tree/crates/tv-android/Cargo.toml"; do
    grep -q "lumina-video-core = .*rev = \"$lumnew\"" "$f" || okpins=0
done
diffok=0
echo "$out" | grep -q '^-lumina-video-core' && echo "$out" | grep -q '^+lumina-video-core' && diffok=1
if [ $rc -eq 0 ] && [ $okpins -eq 1 ] && [ $diffok -eq 1 ]; then ok "bump-pins moves the lumina-video rev in every manifest to the remote head and prints the diff"; else bad "bump-pins moves the lumina-video rev in every manifest and prints the diff (rc=$rc): $out"; fi

d="$fixture/bump_glass"
bump_tree "$d"
gbnew=$(git -C "$d/remotes/glasswork" rev-parse HEAD)
out=$(run_bump "$d" glasswork); rc=$?
if [ $rc -eq 0 ] && grep -q "glasswork_core = .*rev = \"$gbnew\"" "$d/tree/Cargo.toml"; then ok "bump-pins moves the glasswork rev to the remote head"; else bad "bump-pins moves the glasswork rev (rc=$rc): $out"; fi

bump_hwmedia_tree() {
    local d=$1 tree=$d/tree lum=$d/remotes/lumina-video hw=$d/remotes/hwmedia crate
    bump_tree "$d"
    fake_dep "$hw" hwmedia hw-one
    hwold=$(git -C "$hw" rev-parse HEAD)
    git -C "$hw" commit -q --allow-empty -m hw-two
    hwpin=$(git -C "$hw" rev-parse HEAD)
    git -C "$hw" commit -q --allow-empty -m hw-three
    printf '\n[package.metadata.pins]\nhwmedia = { git = "x", rev = "%s" }\n' "$hwold" >> "$lum/Cargo.toml"
    git -C "$lum" commit -qam pin-old
    local lumold
    lumold=$(git -C "$lum" rev-parse HEAD)
    sed -i "s|$hwold|$hwpin|" "$lum/Cargo.toml"
    git -C "$lum" commit -qam pin-new
    sed -i -E "/^lumina-video-core = /s/rev = \"[0-9a-f]+\"/rev = \"$lumold\"/" "$tree/Cargo.toml" "$tree"/crates/*/Cargo.toml
    for crate in tv-app tv-android; do
        printf 'hwmedia = { git = "file://%s", rev = "%s" }\n' "$hw" "$hwold" >> "$tree/crates/$crate/Cargo.toml"
    done
    git -C "$tree" commit -qam hwmedia
}

hwmedia_lines_at() {
    local tree=$1 rev=$2 crate
    for crate in tv-app tv-android; do
        grep -q "^hwmedia = .*rev = \"$rev\"" "$tree/crates/$crate/Cargo.toml" || return 1
    done
}

d="$fixture/bump_chain"
bump_hwmedia_tree "$d"
out=$(run_bump "$d" lumina-video); rc=$?
if [ $rc -eq 0 ] && hwmedia_lines_at "$d/tree" "$hwpin"; then ok "a lumina-video bump moves every hwmedia line to the rev lumina pins"; else bad "a lumina-video bump moves every hwmedia line (rc=$rc): $out"; fi

d="$fixture/bump_hwmedia"
bump_hwmedia_tree "$d"
lumnew=$(git -C "$d/remotes/lumina-video" rev-parse HEAD)
sed -i -E "/^lumina-video-core = /s/rev = \"[0-9a-f]+\"/rev = \"$lumnew\"/" "$d/tree/Cargo.toml" "$d/tree"/crates/*/Cargo.toml
git -C "$d/tree" commit -qam lumina-bumped
out=$(run_bump "$d" hwmedia); rc=$?
if [ $rc -eq 0 ] && hwmedia_lines_at "$d/tree" "$hwpin"; then ok "bump-pins hwmedia moves every stale hwmedia line to the rev lumina pins"; else bad "bump-pins hwmedia moves every stale hwmedia line (rc=$rc): $out"; fi

d="$fixture/bump_all"
bump_hwmedia_tree "$d"
fake_dep "$d/remotes/sharebench" sharebench share-one
printf 'sharebench = { git = "file://%s", rev = "%s" }\n' "$d/remotes/sharebench" "$(git -C "$d/remotes/sharebench" rev-parse HEAD)" >> "$d/tree/crates/tv-app/Cargo.toml"
git -C "$d/tree" commit -qam sharebench
out=$(run_bump "$d"); rc=$?
if [ $rc -eq 0 ] && hwmedia_lines_at "$d/tree" "$hwpin"; then ok "a full bump moves hwmedia with lumina-video"; else bad "a full bump moves hwmedia with lumina-video (rc=$rc): $out"; fi

d="$fixture/bump_sed_fail"
bump_tree "$d"
printf '#!/bin/sh\nexit 1\n' > "$d/sed"
chmod +x "$d/sed"
out=$(BUMP_PATH="$d:$PATH" run_bump "$d" lumina-video); rc=$?
if [ $rc -ne 0 ] && echo "$out" | grep -qi "sed"; then ok "bump-pins exits non zero when a sed step fails"; else bad "bump-pins exits non zero when a sed step fails (rc=$rc): $out"; fi

d="$fixture/bump_not_head"
bump_tree "$d"
lumold=$(git -C "$d/remotes/lumina-video" rev-parse HEAD~1)
printf '#!/bin/bash\nif [ "${1:-}" = "--rev" ]; then echo "%s"; exit 0; fi\nexit 0\n' "$lumold" > "$d/tree/scripts/check-pins.sh"
chmod +x "$d/tree/scripts/check-pins.sh"
git -C "$d/tree" add -A
git -C "$d/tree" commit -qm stub
out=$(run_bump "$d" lumina-video); rc=$?
if [ $rc -ne 0 ] && echo "$out" | grep -q "remote head"; then ok "bump-pins fails when the resolved rev is not the remote head"; else bad "bump-pins fails when the resolved rev is not the remote head (rc=$rc): $out"; fi

direct=$(grep -rn --include='*.sh' -E 'sed -i' "$repo/scripts" | grep -v '/test-' | grep -E 'Cargo\.toml|Cargo\.lock|pins-allowed' || true)
if [ -z "$direct" ]; then ok "no script edits a manifest or pin file with a bare sed -i"; else bad "no script edits a manifest or pin file with a bare sed -i: $direct"; fi

if grep -q 'check-pins.sh --require-latest' "$repo/.github/workflows/release.yml" && ! grep -q -- '--require-latest' "$repo/.github/workflows/ci.yml" "$repo/scripts/ci-local"; then ok "only the release workflow requires the latest pins"; else bad "only the release workflow requires the latest pins"; fi

echo "test-check-pins: $pass passed, $fail failed"
[ "$fail" -eq 0 ]
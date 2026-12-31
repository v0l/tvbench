#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

if [ "${1:-}" = "--help" ]; then
    cat <<'HELP'
usage: scripts/check-pins.sh [--require-latest] [--rev <dep>] [dir]

Checks that each owned dependency (glasswork, lumina-video, hwmedia, sharebench) has
exactly one rev in the tree and no branch, tag, path or patch override. A pin
behind its remote main is a warning; with --require-latest (the release
workflow) it fails, and so do remote heads that cannot be read. --rev <dep> prints only the one resolved rev
of <dep> and exits. dir checks another tree. Chain order to bump:
hwmedia, lumina-video, glasswork. A deliberately older pin needs an entry
in scripts/pins-allowed.toml with a reason and an expiry date.
FAKE_REMOTE_DIR points the remotes at a directory holding fake repos,
used by scripts/test-check-pins.sh.
HELP
    exit 0
fi

deps=(glasswork lumina-video hwmedia sharebench)
target_dir=$repo
rev_dep=""
require_latest=""
if [ "${1:-}" = "--require-latest" ]; then
    require_latest=1
    shift
fi
if [ "${1:-}" = "--rev" ]; then
    rev_dep=${2:-}
    shift 2
fi
chain_only=""
if [ "${1:-}" = "--chain-rev" ]; then
    chain_only=1
    rev_dep=lumina-video
    shift
fi
if [ $# -gt 0 ]; then
    target_dir=$1
fi
allowed_file=$repo/scripts/pins-allowed.toml
if [ $# -gt 0 ]; then
    allowed_file=$target_dir/scripts/pins-allowed.toml
fi
today=$(date -u +%Y-%m-%d)

meta_json=$(mktemp)
trap 'rm -f "$meta_json"' EXIT
(cd "$target_dir" && cargo metadata --format-version 1) > "$meta_json" 2>"$meta_json.err" || { echo "check-pins: cargo metadata failed in $target_dir"; sed 's/^/  /' "$meta_json.err" >&2; exit 1; }

fetch_url() {
    local dep=$1
    if [ -n "${FAKE_REMOTE_DIR:-}" ]; then
        echo "file://${FAKE_REMOTE_DIR%/}/$dep"
        return
    fi
    case "$dep" in
        glasswork) echo https://github.com/v0l/glasswork ;;
        lumina-video) echo https://github.com/v0l/lumina-video.git ;;
        hwmedia) echo https://github.com/v0l/hwmedia ;;
        sharebench) echo https://github.com/v0l/sharebench ;;
    esac
}

match_base() {
    python3 - "$1" <<'EOF'
import sys, urllib.parse
u = sys.argv[1].rstrip("/")
print(urllib.parse.urlparse(u).path if u.startswith("file://") else u.rstrip("/"))
EOF
}

network=1
declare -A head
if [ -z "$rev_dep" ]; then
for dep in "${deps[@]}"; do
    u=$(fetch_url "$dep")
    if h=$(git ls-remote "$u" refs/heads/main 2>/dev/null | cut -f1) && [ -n "$h" ]; then
        head[$dep]=$h
    elif h=$(git ls-remote "$u" HEAD 2>/dev/null | cut -f1) && [ -n "$h" ]; then
        head[$dep]=$h
    else
        network=0
    fi
done
fi

fail=0
declare -A rev_of
declare -A manifest_of

lumina_hwmedia_rev() {
    local manifest=${manifest_of[lumina-video]:-}
    [ -f "$manifest" ] || return 0
    sed -n 's/^hwmedia *= *{.*rev *= *"\([0-9a-f]\{40\}\)".*/\1/p' "$manifest" | head -1
}

if [ -n "$rev_dep" ]; then quiet=1; echo "resolving owned dependencies from cargo metadata:" >&2; else echo "resolving owned dependencies from cargo metadata:"; fi
for dep in "${deps[@]}"; do
    base=$(match_base "$(fetch_url "$dep")")
    rows=$(BASE="$base" python3 - "$meta_json" <<'EOF'
import json, os, re, sys
base = os.environ["BASE"]
out = []
for pkg in json.load(open(sys.argv[1]))["packages"]:
    src = pkg.get("source") or ""
    if not src.startswith("git+"):
        continue
    rest = src[len("git+"):]
    repo = rest.split("#", 1)[0]
    pkgbase = repo.split("?", 1)[0]
    if not pkgbase.endswith(base) and not base.endswith(pkgbase):
        continue
    rev = re.search(r"rev=([0-9a-f]{7,40})", src)
    branch = re.search(r"branch=([^&?#]+)", src)
    tag = re.search(r"tag=([^&?#]+)", src)
    out.append((rev.group(1) if rev else "", branch.group(1) if branch else "",
                tag.group(1) if tag else "", pkg["manifest_path"]))
for rev, branch, tag, manifest in sorted(set(out)):
    print("%s\t%s\t%s\t%s" % (rev or "-", branch or "-", tag or "-", manifest))
EOF
    ) || { echo "check-pins: resolver crashed for $dep" >&2; exit 1; }
    if [ -z "$rows" ]; then
        if [ -n "$rev_dep" ]; then
            if [ "$dep" = "$rev_dep" ]; then
                echo "check-pins: $rev_dep is not resolved by any dependency" >&2
                exit 1
            fi
            continue
        fi
        echo "  $dep: not resolved by any dependency"
        fail=1
        continue
    fi
    [ -n "${quiet:-}" ] && { rev_of[$dep]=$(echo "$rows" | awk -F'\t' '$1 != "-" {print $1; exit}'); manifest_of[$dep]=$(echo "$rows" | awk -F'\t' '$1 != "-" {print $4; exit}'); continue; }
    nrev=$(echo "$rows" | awk -F'\t' '$1 != "-" {print $1}' | sort -u | wc -l)
    if echo "$rows" | awk -F'\t' '$2 != "-" {f=1} END {exit !f}'; then
        echo "  $dep: pinned by branch ($(echo "$rows" | awk -F'\t' '$2 != "-" {print $2}' | sort -u | tr '\n' ' ')): pins must be revs"
        fail=1
    fi
    if echo "$rows" | awk -F'\t' '$3 != "-" {f=1} END {exit !f}'; then
        echo "  $dep: pinned by tag ($(echo "$rows" | awk -F'\t' '$3 != "-" {print $3}' | sort -u | tr '\n' ' ')): pins must be revs"
        fail=1
    fi
    if [ "$nrev" -gt 1 ]; then
        echo "  $dep: $nrev revs in the tree, exactly one is allowed:"
        echo "$rows" | sed 's/^/    /'
        fail=1
    elif [ "$nrev" -eq 1 ]; then
        rev=$(echo "$rows" | awk -F'\t' '$1 != "-" {print $1; exit}')
        rev_of[$dep]=$rev
        manifest_of[$dep]=$(echo "$rows" | awk -F'\t' '$1 != "-" {print $4; exit}')
        echo "  $dep: $rev"
        echo "$rows" | sed 's/^/    /'
    fi
done

patches=$(grep -rn '^\[patch\.' --include=Cargo.toml "$target_dir" 2>/dev/null | grep -v vendor | grep -i "v0l" || true)
if [ -n "$patches" ] && [ -z "$rev_dep" ]; then
    echo "check-pins: a committed [patch] override is not allowed:"
    echo "$patches" | sed 's/^/  /'
    fail=1
fi

allow_check() {
    local dep=$1 rev=$2
    [ -f "$allowed_file" ] || { echo "MISS"; return 0; }
    ALLOWED_FILE="$allowed_file" DEP="$dep" REV="$rev" TODAY="$today" python3 - <<'EOF'
import os, re, sys
text = open(os.environ["ALLOWED_FILE"]).read()
dep, rev, today = os.environ["DEP"], os.environ["REV"], os.environ["TODAY"]
for block in re.split(r"\n(?=\[\[allow\]\])", text):
    m = re.search(r'repo\s*=\s*"([^"]+)"', block)
    if not m or m.group(1) != dep:
        continue
    r = re.search(r'rev\s*=\s*"([0-9a-f]{7,40})"', block)
    if not r or not r.group(1).startswith(rev[:7]):
        continue
    reason = re.search(r'reason\s*=\s*"([^"]*)"', block)
    expires = re.search(r'expires\s*=\s*"(\d{4}-\d{2}-\d{2})"', block)
    if not reason or not reason.group(1).strip():
        print("allowlist entry for %s has no reason naming what blocks the bump" % dep)
        sys.exit(2)
    if not expires:
        print("allowlist entry for %s has no expiry date" % dep)
        sys.exit(2)
    if expires.group(1) < today:
        print("allowlist entry for %s expired on %s (today %s), bump it or renew the reason" % (dep, expires.group(1), today))
        sys.exit(2)
    print("ALLOW %s pinned at %s until %s: %s" % (dep, rev[:7], expires.group(1), reason.group(1)))
    sys.exit(0)
print("MISS")
EOF
}

if [ -n "$chain_only" ]; then
    lumina_hwmedia_rev
    exit 0
fi

nstale=0
stale() {
    nstale=$((nstale + 1))
    if [ -n "$require_latest" ]; then
        echo "check-pins: $1"
        fail=1
    elif [ -n "${GITHUB_ACTIONS:-}" ]; then
        echo "::warning::check-pins: $1"
    else
        echo "check-pins: WARNING $1"
    fi
}

for dep in "${deps[@]}"; do
    rev=${rev_of[$dep]:-}
    [ -n "$rev" ] || continue
    if [ -n "$rev_dep" ]; then
        if [ "$dep" = "$rev_dep" ]; then
            echo "$rev"
            exit 0
        fi
        continue
    fi
    remote=${head[$dep]:-}
    if [ "$dep" = hwmedia ]; then
        chain=$(lumina_hwmedia_rev)
        if [ -n "$chain" ]; then
            if [ "$rev" != "$chain" ]; then
                echo "check-pins: hwmedia pin $rev differs from the rev lumina-video pins ($chain): the app follows the rev lumina pins, a lumina bump moves hwmedia"
                fail=1
            fi
            continue
        fi
    fi
    if [ -z "$remote" ]; then
        continue
    fi
    if [ "$rev" = "$remote" ]; then
        continue
    fi
    ar=$(allow_check "$dep" "$rev"); ar_rc=$?
    if [ $ar_rc -ne 0 ]; then
        stale "$ar"
        continue
    fi
    if [ "${ar%% *}" = "ALLOW" ]; then
        echo "check-pins: $ar"
        continue
    fi
    u=$(fetch_url "$dep")
    tmp=$(mktemp -d)
    if git init -q "$tmp" && git -C "$tmp" fetch -q --depth=50 "$u" main 2>/dev/null; then
        behind=$(git -C "$tmp" rev-list --count "$rev..FETCH_HEAD" 2>/dev/null || echo "")
        if [ "$behind" != "0" ]; then
            stale "$dep pin $rev is ${behind:-an unknown number of} commit(s) behind main (${remote:0:7}); bump chain order hwmedia, lumina-video, glasswork:"
            git -C "$tmp" log --format='    %h %s' "$rev..FETCH_HEAD" 2>/dev/null | head -20
        fi
    else
        stale "$dep pin $rev is behind main (${remote:0:7}), its history could not be fetched"
    fi
    rm -rf "$tmp"
done

if [ $network -eq 0 ] && [ -n "$require_latest" ]; then
    echo "check-pins: a remote head could not be read, so the latest pins cannot be verified"
    fail=1
elif [ $network -eq 0 ]; then
    echo "check-pins: WARNING no network: freshness against the remote heads was skipped, this run proved nothing about staleness"
fi

if [ "$fail" -ne 0 ]; then
    echo "check-pins: FAIL"
    exit 1
fi
if [ "$nstale" -eq 0 ] && [ $network -eq 1 ]; then
    echo "check-pins: ok, one rev per owned dependency, none behind"
else
    echo "check-pins: ok, one rev per owned dependency"
fi
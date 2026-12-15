#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

usage="usage: check-test-budget.sh [--runs N] [--only AREA] [--junit JUNIT_XML] [--areas|--no-areas]"
runs=${TEST_BUDGET_RUNS:-3}
only=""
junit=""
areas=1
while [ $# -gt 0 ]; do
    case "$1" in
        --runs) runs=${2:?$usage}; shift 2 ;;
        --only) only=${2:?$usage}; shift 2 ;;
        --junit) junit=${2:?$usage}; shift 2 ;;
        --no-areas) areas=0; shift ;;
        --areas) areas=1; shift ;;
        *) echo "$usage" >&2; exit 2 ;;
    esac
done

ceiling=600
per_test=60
fail=0

if [ -n "$junit" ]; then
    python3 - "$junit" "$ceiling" "$per_test" <<'EOF' || fail=1
import sys, xml.etree.ElementTree as ET
junit, ceiling, per_test = sys.argv[1], float(sys.argv[2]), float(sys.argv[3])
root = ET.parse(junit).getroot()
bad = 0
for case in root.iter("testcase"):
    t = float(case.get("time") or 0)
    if t > per_test:
        print(f"OVER single test {case.get('classname')} {case.get('name')} took {t:.1f} s, the limit is {per_test:.0f} s")
        bad = 1
w = float(root.get("time") or 0)
print(f"{'ok' if w <= ceiling else 'OVER':4} {'whole run wall time':28} {w:7.1f} s of {ceiling:5.0f} s")
sys.exit(1 if bad or w > ceiling else 0)
EOF
fi

[ "$areas" = 1 ] || exit $fail

rows=$(python3 - "$repo/docs/testing.md" <<'EOF'
import re, sys
in_table = False
for line in open(sys.argv[1]):
    if line.startswith("| Area | Filter | Budget"):
        in_table = True
        continue
    if in_table:
        if not line.startswith("|"):
            break
        cells = [c.strip().strip("`").replace("\\|", "|") for c in re.split(r"(?<!\\)\|", line.strip().strip("|"))]
        if len(cells) >= 3 and cells[2].rstrip("s").replace(".", "").isdigit():
            print("\t".join([cells[0], cells[1], cells[2].rstrip("s")]))
EOF
)
if [ -z "$rows" ]; then
    echo "no budget table in docs/testing.md" >&2
    exit 1
fi

log=$(mktemp)
trap 'rm -f "$log"' EXIT

while IFS=$'\t' read -r area filter budget; do
    if [ -n "$only" ] && [ "$only" != "$area" ]; then
        continue
    fi
    walls=()
    slowest=0
    slowest_name=""
    for _ in $(seq "$runs"); do
        cargo nextest run --workspace --profile ci -E "$filter" --status-level pass --final-status-level none >"$log" 2>&1
        status=$?
        wall=$(sed -n 's/.*Summary \[ *\([0-9.]*\)s\].*/\1/p' "$log" | tail -1)
        if [ -z "$wall" ]; then
            echo "OVER $area: nextest gave no summary (exit $status)"
            tail -20 "$log"
            fail=1
            continue 2
        fi
        [ "$status" = 0 ] || { echo "FAIL $area: tests failed"; grep -E "^ *(FAIL|SIGABRT|TIMEOUT)" "$log" | sort -u; fail=1; }
        walls+=("$wall")
        read -r t n < <(sed -n 's/^ *PASS \[ *\([0-9.]*\)s\] ([^)]*) \(.*\)$/\1 \2/p' "$log" | sort -rn | head -1)
        if [ -n "${t:-}" ] && awk "BEGIN{exit !($t > $slowest)}"; then
            slowest=$t
            slowest_name=$n
        fi
    done
    [ "${#walls[@]}" -gt 0 ] || continue
    median=$(printf '%s\n' "${walls[@]}" | sort -n | awk '{a[NR]=$1} END{print a[int((NR+1)/2)]}')
    spread=$(printf '%s\n' "${walls[@]}" | sort -n | awk 'NR==1{lo=$1} {hi=$1} END{printf "%.1f to %.1f", lo, hi}')
    mark=ok
    if awk "BEGIN{exit !($median > $budget)}"; then
        mark=OVER
        fail=1
    fi
    printf '%-4s %-24s wall %6.1f s median of %s (%s) of %5.0f s, slowest test %.1f s\n' "$mark" "$area" "$median" "${#walls[@]}" "$spread" "$budget" "$slowest"
    if awk "BEGIN{exit !($slowest > $per_test)}"; then
        echo "OVER single test $slowest_name took $slowest s, the limit is $per_test s"
        fail=1
    fi
done <<<"$rows"
exit $fail

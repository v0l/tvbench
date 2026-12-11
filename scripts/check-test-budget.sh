#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

junit=${1:?usage: check-test-budget.sh JUNIT_XML}
ceiling=600
per_test=60

python3 - "$junit" "$ceiling" "$per_test" "$repo/docs/testing.md" <<'EOF'
import re, sys, xml.etree.ElementTree as ET
junit, ceiling, per_test, doc = sys.argv[1:5]
ceiling, per_test = float(ceiling), float(per_test)
budgets = []
in_table = False
for line in open(doc):
    if line.startswith("| Area | Filter | Budget"):
        in_table = True
        continue
    if in_table:
        if not line.startswith("|"):
            break
        cells = [c.strip().strip("`").replace("\\|", "|") for c in re.split(r"(?<!\\)\|", line.strip().strip("|"))]
        if len(cells) >= 3 and cells[2].rstrip("s").replace(".", "").isdigit():
            budgets.append((cells[0], cells[1], float(cells[2].rstrip("s"))))
if not budgets:
    sys.exit("no budget table in docs/testing.md")

root = ET.parse(junit).getroot()
tests = []
for case in root.iter("testcase"):
    name = f"{case.get('classname')} {case.get('name')}"
    tests.append((name, float(case.get("time") or 0)))

fail = 0
for area, pattern, budget in budgets:
    rx = re.compile(pattern)
    total = sum(t for n, t in tests if rx.search(n))
    mark = "ok" if total <= budget else "OVER"
    if total > budget:
        fail = 1
    print(f"{mark:4} {area:28} {total:7.1f} s of {budget:5.0f} s")
for n, t in tests:
    if t > per_test:
        print(f"OVER single test {n} took {t:.1f} s, the limit is {per_test:.0f} s")
        fail = 1
w = float(root.get("time") or 0)
print(f"{'ok' if w <= ceiling else 'OVER':4} {'whole run wall time':28} {w:7.1f} s of {ceiling:5.0f} s")
if w > ceiling:
    fail = 1
sys.exit(fail)
EOF

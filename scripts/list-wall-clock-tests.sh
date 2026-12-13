#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

pattern='Instant::now|SystemTime::now|Duration::from_|thread::sleep|wait_until|wait_for|\.elapsed\(\)|recv_timeout|wait_timeout|for _ in 0\.\.[0-9]{2,}|while .*(elapsed|deadline)'

python3 - "$pattern" <<'EOF'
import re, subprocess, sys, collections
rx = re.compile(sys.argv[1])
files = subprocess.run(
    ["git", "ls-files", "crates/tv-app", "crates/tv-core", "crates/tv-providers", "crates/tv-store"],
    capture_output=True, text=True, check=True).stdout.split()
files = [f for f in files if f.endswith(".rs")]
hits = collections.OrderedDict()
for f in files:
    lines = open(f, errors="replace").read().split("\n")
    is_test_file = "/tests/" in f or f.endswith("_tests.rs") or "/tests.rs" in f
    in_tests = is_test_file
    name = None
    depth_start = None
    for i, line in enumerate(lines):
        if re.match(r"\s*#\[cfg\(test\)\]", line):
            in_tests = True
        m = re.match(r"\s*(?:pub\s+)?(?:async\s+)?fn\s+(\w+)", line)
        if m:
            name = m.group(1)
        if in_tests and name and rx.search(line):
            hits.setdefault((f, name), []).append(i + 1)
for (f, name), ls in hits.items():
    print(f"{f}::{name} lines {','.join(map(str, ls))}")
print(f"{len(hits)} functions in test code use a wall clock, sleep, poll or frame count wait", file=sys.stderr)
EOF

#!/usr/bin/env bash
set -euo pipefail
pi=${1:?usage: pi-quality-matrix.sh <pi host> [label]}
label=${2:-run}
out=${OUT:-bench-$label}
mkdir -p "$out"
ssh "root@$pi" 'systemctl stop tvbench.service' || true
for q in low medium high; do
  ssh "root@$pi" "tvbench --bench --bench-scenario menus --bench-quality $q --bench-out /data/tvbench/bench-$label-$q"
  mkdir -p "$out/$q"
  scp -q "root@$pi:/data/tvbench/bench-$label-$q/*" "$out/$q/"
  for f in "$out/$q"/*.json; do tvbench-bench report "$f"; done | tee "$out/$q/report.txt"
done
ssh "root@$pi" 'systemctl start tvbench.service' || true

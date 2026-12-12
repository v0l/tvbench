#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
src=$(git ls-files 'crates/*/src/**.rs' 'crates/*/src/*.rs' | grep -v '/tests\.rs$\|_tests\.rs$\|/bin/')
count() {
    local label=$1 pattern=$2
    echo "== $label"
    echo "$src" | xargs grep -cE "$pattern" | grep -v ':0$' | sed 's/:/ /' | awk '{print $2, $1; t+=$2} END {print t+0, "total"}' | sort -rn
}
count "Key::Back arms" 'Key::Back'
count "fn press" 'fn press\('
count "KeyName::Back or Escape" 'KeyName::(Back|Escape)'
count "is_back" 'is_back'

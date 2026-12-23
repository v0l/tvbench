#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
dir=${WORKFLOWS_DIR:-$repo/.github/workflows}

status=0
for f in "$dir"/*.yml "$dir"/*.yaml; do
    [ -e "$f" ] || continue
    name=$(basename "$f")
    while IFS= read -r hit; do
        lineno=${hit%%:*}
        echo "check-workflow-pins: $name:$lineno: download from a moving 'latest' tag: $(sed -n "${lineno}p" "$f" | sed 's/^ *//')" >&2
        status=1
    done < <(grep -n 'releases/download/latest/' "$f" || true)
done

while IFS= read -r line; do
    file=${line%%:*}
    rest=${line#*:}
    lineno=${rest%%:*}
    url=$(grep -oE "https?://[^\"' ]+" <<<"$rest" | head -1)
    [ -n "$url" ] || continue
    window=$(sed -n "$((lineno + 1)),$((lineno + 12))p" "$file")
    if ! grep -qE 'sha256sum -c|Get-FileHash' <<<"$window"; then
        echo "check-workflow-pins: $(basename "$file"):$lineno: download of $url has no sha256 check in the step" >&2
        status=1
    fi
done < <(grep -nE '(curl|wget|Invoke-WebRequest)[^#]*https?://' "$dir"/*.yml "$dir"/*.yaml 2>/dev/null || true)

exit "$status"

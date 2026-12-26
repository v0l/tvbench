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

actions=$(dirname "$dir")/actions
while IFS= read -r line; do
    file=${line%%:*}
    rest=${line#*:}
    lineno=${rest%%:*}
    value=$(sed -E "s/^[0-9]+:[ -]*uses: *//; s/[\"']//g" <<<"$rest")
    action=${value%% *}
    case "$action" in ./*) continue ;; esac
    if ! grep -qE '@[0-9a-f]{40}$' <<<"$action"; then
        echo "check-workflow-pins: ${file#"$(dirname "$dir")"/}:$lineno: $action is not pinned to a full commit sha" >&2
        status=1
    elif ! grep -qE ' # *[^ ]' <<<"$value"; then
        echo "check-workflow-pins: ${file#"$(dirname "$dir")"/}:$lineno: $action has no comment naming the version" >&2
        status=1
    fi
done < <(grep -rHnE --include='*.yml' --include='*.yaml' '^[ -]*uses:' "$dir" "$actions" 2>/dev/null || true)

for f in "$dir"/*.yml "$dir"/*.yaml; do
    [ -e "$f" ] || continue
    granted=$(awk '/^permissions:/ { on = 1; print; next } /^[^ #]/ { on = 0 } on' "$f")
    if [ -z "$granted" ]; then
        echo "check-workflow-pins: $(basename "$f") has no workflow level permissions, so every job gets the repo default" >&2
        status=1
    elif grep -q 'write' <<<"$granted"; then
        echo "check-workflow-pins: $(basename "$f") grants write to every job: move it to the job that needs it" >&2
        status=1
    fi
done

exit "$status"

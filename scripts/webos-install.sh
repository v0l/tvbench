#!/bin/bash
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
. "$repo/scripts/webos-lib.sh"

usage() {
    cat <<EOF
usage: webos-install.sh <tv-address> [--route telnet|ssh] [--ipk file] [--dry-run]

Installs the tvbench ipk on a rooted LG webOS TV and checks the app is listed.
  --route telnet  Homebrew Channel root shell on port 23 (default)
  --route ssh     Developer Mode jail on port 9922 (key \$WEBOS_SSH_KEY)
  --dry-run       print the plan, touch nothing
EOF
}

webos_parse_args "$@"

if [ -z "$ipk" ]; then
    ipk=$(ls -1 "$repo"/target/webos/"$webos_app_id"_*_arm.ipk 2>/dev/null | tail -1 || true)
fi
[ -n "$ipk" ] || webos_die "no ipk found, run scripts/webos-package.sh or pass --ipk"
[ -f "$ipk" ] || [ "$dry_run" = 1 ] || webos_die "$ipk does not exist"
name=$(basename "$ipk")
remote_ipk=$webos_remote_tmp/$name
install_json="{\"id\":\"$webos_app_id\",\"ipkUrl\":\"$remote_ipk\",\"subscribe\":false}"

echo "plan: install $name on $tv by $route, app id $webos_app_id"
echo "plan: only $remote_ipk, the app dir and $webos_data_dir are written, nothing else"

serve_pid=
serve_dir=
cleanup() {
    [ -n "$serve_pid" ] && kill "$serve_pid" 2>/dev/null || true
    [ -n "$serve_dir" ] && rm -rf "$serve_dir"
}
trap cleanup EXIT

if [ "$route" = telnet ]; then
    serve_host=${WEBOS_SERVE_HOST:-$(ip -4 route get "$tv" 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p' | head -1)}
    [ -n "$serve_host" ] || {
        if [ "$dry_run" = 1 ]; then
            serve_host=DESKTOP_ADDRESS
        else
            webos_die "no route to $tv, set WEBOS_SERVE_HOST to this desktop's address as the TV sees it"
        fi
    }
    port=${WEBOS_SERVE_PORT:-8765}
    serve_dir=$(mktemp -d /tmp/tvbench-serve.XXXXXX)
    [ -f "$ipk" ] && cp "$ipk" "$serve_dir/$name"
    webos_show python3 -m http.server "$port" --bind 0.0.0.0 --directory "$serve_dir"
    if [ "$dry_run" = 0 ]; then
        python3 -m http.server "$port" --bind 0.0.0.0 --directory "$serve_dir" >/dev/null 2>&1 &
        serve_pid=$!
        sleep 1
    fi
    webos_remote "wget -O $remote_ipk http://$serve_host:$port/$name
ls -l $remote_ipk"
else
    webos_show "ssh to prisoner@$tv:9922: cat > $remote_ipk < $ipk"
    if [ "$dry_run" = 0 ]; then
        webos_ssh_cmd "cat > $remote_ipk" <"$ipk"
    fi
fi

webos_remote "luna-send -n 1 -f luna://com.webos.appInstallService/dev/install '$install_json'"

[ "$dry_run" = 1 ] || sleep 10

list_cmd="luna-send -n 1 -f luna://com.webos.applicationManager/listApps '{}'"
webos_show "verify: $list_cmd must mention \"$webos_app_id\""
if [ "$dry_run" = 1 ]; then
    webos_remote "$list_cmd | grep -c '\"$webos_app_id\"'"
    echo "dry run: nothing was touched"
    exit 0
fi

if [ "$route" = ssh ]; then
    listing=$(webos_ssh_cmd "$list_cmd" || true)
else
    listing=$(webos_telnet "$list_cmd" || true)
fi
if grep -q "\"id\": *\"$webos_app_id\"" <<<"$listing"; then
    echo "installed: $webos_app_id is in the launcher list"
else
    echo "webos-install: $webos_app_id not listed after install" >&2
    exit 1
fi
webos_remote "rm -f $remote_ipk"

#!/bin/bash
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
. "$repo/scripts/webos-lib.sh"

usage() {
    cat <<EOF
usage: webos-home.sh <tv-address> [--remove] [--dry-run]

Makes tvbench the home screen of a rooted webOS TV: it launches at boot and when the Home key
is pressed. Needs the Homebrew Channel init.d hook. Nothing on a system partition is written.
  --remove   take the hook away again, the stock home screen comes back at the next boot
EOF
}

remove=0
args=()
for a in "$@"; do
    case "$a" in
        --remove) remove=1 ;;
        *) args+=("$a") ;;
    esac
done
webos_parse_args "${args[@]}"

dir=$webos_data_dir
hook=/var/lib/webosbrew/init.d/60-tvbench-home
script=$dir/tvbench-home.sh

if [ "$remove" = 1 ]; then
    webos_remote "pkill -f $script
rm -f $hook $script $dir/tvbench-home-watch.py"
    echo "removed: reboot to bring the stock home screen back"
    exit 0
fi

serve_pid=
serve_dir=$(mktemp -d /tmp/tvbench-home.XXXXXX)
trap '[ -n "$serve_pid" ] && kill "$serve_pid" 2>/dev/null; rm -rf "$serve_dir"' EXIT
cp "$repo/scripts/webos-home-run.sh" "$serve_dir/tvbench-home.sh"
cp "$repo/scripts/webos-home-watch.py" "$serve_dir/tvbench-home-watch.py"
serve_host=${WEBOS_SERVE_HOST:-$(ip -4 route get "$tv" 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p' | head -1)}
[ -n "$serve_host" ] || [ "$dry_run" = 1 ] || webos_die "set WEBOS_SERVE_HOST to this desktop's address as the TV sees it"
port=${WEBOS_SERVE_PORT:-8766}
webos_show python3 -m http.server "$port" --directory "$serve_dir"
if [ "$dry_run" = 0 ]; then
    python3 -m http.server "$port" --bind 0.0.0.0 --directory "$serve_dir" >/dev/null 2>&1 &
    serve_pid=$!
    sleep 1
fi

webos_remote "mkdir -p $dir
wget -q -O $dir/tvbench-home-watch.py http://${serve_host:-DESKTOP_ADDRESS}:$port/tvbench-home-watch.py
wget -q -O $script http://${serve_host:-DESKTOP_ADDRESS}:$port/tvbench-home.sh
chmod 755 $script
ln -sf $script $hook
pkill -f '$script watch' || true
nohup sh $script watch >/dev/null 2>&1 </dev/null &
nohup sh $script boot >/dev/null 2>&1 </dev/null &"
echo "installed: tvbench launches at boot and on Home"

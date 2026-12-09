#!/bin/bash
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
. "$repo/scripts/webos-lib.sh"

usage() {
    cat <<EOF
usage: webos-remove.sh <tv-address> [--route telnet|ssh] [--dry-run]

Removes only the tvbench app ($webos_app_id) and its data dir ($webos_data_dir).
EOF
}

webos_parse_args "$@"

case "$webos_data_dir" in
    /media/developer/tvbench | /media/developer/*/tvbench | /media/developer/*"$webos_app_id"*) ;;
    *) webos_die "data dir must be named tvbench or contain the app id under /media/developer, got $webos_data_dir" ;;
esac
case "$webos_data_dir" in
    *..* | *[!A-Za-z0-9._/-]*) webos_die "bad data dir $webos_data_dir" ;;
esac
case "$webos_app_id" in
    *[!A-Za-z0-9._-]* | "") webos_die "bad app id" ;;
esac

echo "plan: remove $webos_app_id and $webos_data_dir from $tv by $route"

remove_json="{\"id\":\"$webos_app_id\",\"subscribe\":false}"
webos_remote "luna-send -n 1 -f luna://com.webos.appInstallService/dev/remove '$remove_json'"
[ "$dry_run" = 1 ] || sleep 8
webos_remote "rm -rf $webos_data_dir
rm -f $webos_remote_tmp/${webos_app_id}_*_arm.ipk"

list_cmd="luna-send -n 1 -f luna://com.webos.applicationManager/listApps '{}'"
webos_show "verify: $list_cmd must not mention \"$webos_app_id\""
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
    echo "webos-remove: $webos_app_id is still listed" >&2
    exit 1
fi
echo "removed: $webos_app_id is not in the launcher list"

#!/bin/bash

webos_app_id=${WEBOS_APP_ID:-org.tvbench.app}
webos_data_dir=${WEBOS_DATA_DIR:-/media/developer/tvbench}
webos_ssh_key=${WEBOS_SSH_KEY:-$HOME/.ssh/lgtv4_webos_rsa}
webos_remote_tmp=/tmp

webos_die() {
    echo "$(basename "$0"): $*" >&2
    exit 1
}

webos_parse_args() {
    dry_run=0
    route=telnet
    tv=
    ipk=
    while [ $# -gt 0 ]; do
        case "$1" in
            --dry-run) dry_run=1 ;;
            --route)
                shift
                route=${1:-}
                ;;
            --ipk)
                shift
                ipk=${1:-}
                ;;
            -h | --help)
                usage
                exit 0
                ;;
            -*) webos_die "unknown option $1" ;;
            *)
                [ -z "$tv" ] || webos_die "one TV address only"
                tv=$1
                ;;
        esac
        shift
    done
    [ -n "$tv" ] || { usage >&2; webos_die "the TV address is required, none is assumed"; }
    case "$tv" in
        *[!A-Za-z0-9._-]* | -*) webos_die "bad address $tv" ;;
    esac
    case "$route" in
        telnet | ssh) ;;
        *) webos_die "route must be telnet or ssh" ;;
    esac
}

webos_show() {
    echo "+ $*"
}

webos_run() {
    webos_show "$@"
    [ "$dry_run" = 1 ] && return 0
    "$@"
}

webos_ssh_cmd() {
    ssh -i "$webos_ssh_key" -p 9922 -o HostKeyAlgorithms=+ssh-rsa -o PubkeyAcceptedAlgorithms=+ssh-rsa \
        -o StrictHostKeyChecking=accept-new -o BatchMode=yes -o ConnectTimeout=10 "prisoner@$tv" "$@"
}

webos_telnet() {
    local script=$1 line
    while IFS= read -r line; do
        [ -n "$line" ] && echo "  tv# $line"
    done <<<"$script"
    [ "$dry_run" = 1 ] && return 0
    (
        printf '%s\n' "$script"
        echo exit
        sleep "${WEBOS_TELNET_WAIT:-8}"
    ) | timeout 60 nc "$tv" 23
}

webos_remote() {
    local script=$1
    if [ "$route" = ssh ]; then
        local line
        while IFS= read -r line; do
            [ -n "$line" ] && echo "  tv# $line"
        done <<<"$script"
        [ "$dry_run" = 1 ] && return 0
        webos_ssh_cmd "$script"
    else
        webos_telnet "$script"
    fi
}

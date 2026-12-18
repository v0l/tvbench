#!/bin/sh
APP_ID=org.tvbench.app
HOME_CODE=${TVBENCH_HOME_CODE:-773}
LOG=/tmp/tvbench-home.log
DIR=$(dirname "$0")
HOME_BIN=/usr/bin/com.webos.app.home
ORIG=/tmp/tvbench-home-orig
STUB=/tmp/tvbench-home-stub.sh
APP_DIR=/media/developer/apps/usr/palm/applications/$APP_ID
KEEP=/media/developer/tvbench/keep-stock-home

launch() {
    luna-send -n 1 -f luna://com.webos.applicationManager/launch "{\"id\":\"$APP_ID\"}" </dev/null 2>&1
}

wait_for_app_manager() {
    until luna-send -n 1 -f luna://com.webos.applicationManager/getForegroundAppInfo '{}' </dev/null 2>/dev/null | grep -q '"returnValue": true'; do
        sleep 2
    done
}

replace_home() {
    grep -q " $HOME_BIN " /proc/mounts && return 0
    [ -e "$KEEP" ] && return 0
    cp "$HOME_BIN" "$ORIG" || return 1
    cat >"$STUB" <<EOF
#!/bin/sh
if [ -x "$APP_DIR/tvbench" ] && [ ! -e "$KEEP" ]; then
    exec "$APP_DIR/tvbench" "\$@"
fi
exec $ORIG "\$@"
EOF
    chmod 755 "$STUB"
    mount --bind "$STUB" "$HOME_BIN"
}

DAEMONS="/usr/sbin/amazon-alexa-adapter /usr/sbin/iot-client /usr/sbin/tts /usr/sbin/airplay /media/cryptofs/apps/usr/palm/services/amazon.service/amazon.service"
IDLE_STUB=/tmp/tvbench-idle.sh

idle_updates() {
    printf '#!/bin/sh\nexec sleep 2147483647\n' >"$IDLE_STUB"
    chmod 755 "$IDLE_STUB"
    for bin in /usr/sbin/update /usr/sbin/certupdmgr; do
        [ -f "$bin" ] || continue
        grep -q " $bin " /proc/mounts || mount --bind "$IDLE_STUB" "$bin"
    done
}

idle_daemons() {
    printf '#!/bin/sh\nexec sleep 2147483647\n' >"$IDLE_STUB"
    chmod 755 "$IDLE_STUB"
    for bin in $DAEMONS; do
        [ -f "$bin" ] || continue
        grep -q " $bin " /proc/mounts || mount --bind "$IDLE_STUB" "$bin"
        for pid in $(ps -eo pid,args | grep -F "$bin" | grep -v grep | while read p rest; do echo "$p"; done); do
            case "$(tr '\0' ' ' </proc/$pid/cmdline)" in
                *sleep*) ;;
                *) kill "$pid" 2>/dev/null ;;
            esac
        done
    done
}

stop_services() {
    wait_for_app_manager
    sleep 20
    idle_daemons
    for unit in airplay-adaptor chip-service miracast appcasting update certupdmgr; do
        systemctl mask --runtime "$unit.service" >/dev/null 2>&1
        systemctl stop "$unit.service" >/dev/null 2>&1
    done
    systemctl mask --runtime certupdmgr.timer >/dev/null 2>&1
    systemctl stop certupdmgr.timer >/dev/null 2>&1
    systemctl daemon-reload >/dev/null 2>&1
}

case "${1:-}" in
    start | "")
        idle_updates
        replace_home
        stop_services &
        nohup sh "$0" watch >/dev/null 2>&1 </dev/null &
        nohup sh "$0" boot >/dev/null 2>&1 </dev/null &
        ;;
    watch)
        exec python3 "$DIR/tvbench-home-watch.py" "$HOME_CODE" "$APP_ID" "$LOG" </dev/null
        ;;
    boot)
        wait_for_app_manager
        sleep 5
        launch >/dev/null
        ;;
    *)
        echo "usage: tvbench-home.sh start|boot|watch" >&2
        exit 2
        ;;
esac

#!/usr/bin/env bash
set -u
host=${1:?usage: scripts/pi-playback-suite.sh <pi> [cut ...]}
shift
fixtures=${TVBENCH_FIXTURES:-/var/lib/tvbench/fixtures}
bin=${TVBENCH_BIN:-/usr/bin/tvbench}
bench=${TVBENCH_BENCH_BIN:-/usr/bin/tvbench-bench}
secs=${TVBENCH_SUITE_SECS:-20}
mode=${TVBENCH_SUITE_MODE:-headless}
ssh_opts=${TVBENCH_SSH_OPTS:--i $HOME/.ssh/agents}

if [ $# -gt 0 ]; then
    cuts="$*"
else
    cuts="bbb_h264_1080p_aac.mp4 bbb_h264_1080p_ac3.mkv bbb_hevc8_1080p_aac.mp4 tos_h264_4k_aac.mp4 tos_hevc8_4k_ac3.mkv tos_hevc10_4k_aac.mkv"
fi

remote() {
    ssh $ssh_opts "root@$host" "$@"
}

remote bash -s -- "$fixtures" "$bin" "$bench" "$secs" "$mode" $cuts <<'REMOTE'
set -u
fixtures=$1 bin=$2 bench=$3 secs=$4 mode=$5
shift 5
out=/var/lib/tvbench/suite
rm -rf "$out"
install -d -m 0755 -o tvbench -g tvbench "$out"
was_active=0
systemctl is-active --quiet tvbench.service && was_active=1
systemctl stop tvbench.service
for i in 1 2 3 4 5 6 7 8 9 10; do pgrep -x cage >/dev/null || break; sleep 1; done
install -d -m 0700 -o tvbench -g tvbench /run/tvbench
dirs=""
for cut in "$@"; do
    d="$out/${cut%.*}"
    install -d -m 0755 -o tvbench -g tvbench "$d"
    env_line="XDG_RUNTIME_DIR=/run/tvbench HOME=/var/lib/tvbench TVBENCH_CONFIG_DIR=/var/lib/tvbench/config TVBENCH_CACHE=/var/lib/tvbench/cache TVBENCH_DIAG_DIR=/var/lib/tvbench/diag TVBENCH_TRACE=warn"
    args="--bench --bench-scenario conformance --bench-item $fixtures/$cut --bench-secs $secs --bench-out $d"
    if [ "$mode" = direct ]; then
        su -s /bin/sh tvbench -c "export $env_line LIBSEAT_BACKEND=seatd TVBENCH_KIOSK=1 TVBENCH_DISPLAY=direct; timeout $((secs + 60)) $bin $args > $d/run.log 2>&1"
    elif [ "$mode" = window ]; then
        rm -f /run/tvbench/wayland-0 /run/tvbench/wayland-0.lock
        su -s /bin/sh tvbench -c "export $env_line LIBSEAT_BACKEND=seatd WLR_LIBINPUT_NO_DEVICES=1; timeout $((secs + 60)) cage -s -- $bin $args > $d/run.log 2>&1"
    else
        su -s /bin/sh tvbench -c "export $env_line; timeout $((secs + 60)) $bin --bench-headless $args > $d/run.log 2>&1"
    fi
    dirs="$dirs $d"
done
"$bench" conformance $dirs
status=$?
rm -rf /run/tvbench/* 2>/dev/null
[ "$was_active" = 1 ] && systemctl start tvbench.service
exit $status
REMOTE

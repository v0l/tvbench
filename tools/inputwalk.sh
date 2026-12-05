#!/usr/bin/env bash
set -uo pipefail
SIZE=${1:?size WxH}
MODE=${2:-mouse}
OUT=${3:-/tmp/s1950/walk}
TARGET=${CARGO_TARGET_DIR:?}/debug
W=${SIZE%x*}; H=${SIZE#*x}
cfg=$(mktemp -d /tmp/tvb-iw.XXXX)
px() { awk -v s="$(echo "$H" | awk '{print $1/1080}')" -v x="$1" -v y="$2" 'BEGIN{printf "%d,%d", x*s, y*s}'; }
c() { echo "click:$(px "$1" "$2")"; }
r() { echo "rclick:$(px "$1" "$2")"; }
m() { echo "move:$(px "$1" "$2")"; }
case $MODE in
mouse)
  STEPS="wait:6 $(m 672 800) wait:1 shot:01_hover_card $(c 672 800) wait:2 shot:02_details $(m 300 700) wait:1 shot:03_details_hover_button $(r 300 700) wait:2 shot:04_back_with_right_click $(m 900 800) scroll:3 wait:1 shot:05_wheel_page $(c 195 88) wait:2 shot:06_search_by_click type:lighthouse wait:2 shot:07_search_typed $(c 1100 88) wait:2 shot:08_settings $(m 1000 400) wait:1 shot:09_settings_hover"
  ;;
keys)
  STEPS="wait:6 shot:01_home key:Tab wait:1 shot:02_tab key:Tab key:Tab wait:1 shot:03_tab_to_row key:End wait:1 shot:04_end key:Home wait:1 shot:05_home key:Return wait:2 shot:06_details key:Escape wait:2 shot:07_escape key:/ wait:2 shot:08_search_slash type:light wait:2 shot:09_search_typed type:千と千尋 wait:2 shot:10_search_cjk key:Escape wait:1 shot:10_back"
  ;;
esac
HSWAY_RES=$SIZE HSWAY_ENV="TVBENCH_SKIP_SETUP=1 TVBENCH_CONFIG_DIR=$cfg" HSWAY_STEPS="$STEPS" ~/.agents/bin/hsway 2 "$OUT/${MODE}_$SIZE" "$TARGET/tvbench"
rm -rf "$cfg"

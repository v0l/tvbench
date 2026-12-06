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
playermouse|playerkeys)
  TOKEN=$(cat /tmp/jf1948/token)
  UID_=$(cat /tmp/jf1948/userid)
  printf '[[provider]]\nid = "jellyfin"\ntype = "jellyfin"\nenabled = true\nname = "Test Jellyfin"\nurl = "http://127.0.0.1:18097"\ncredentials = "jellyfin"\n' > "$cfg/providers.toml"
  printf '{"jellyfin":"%s:%s"}' "$UID_" "$TOKEN" > "$cfg/credentials.json"
  OPEN="wait:12 key:Up key:Up wait:1 key:Right key:Return wait:6 key:Right wait:1 key:Return wait:6 key:Return wait:14"
  if [ "$MODE" = playermouse ]; then
    STEPS="$OPEN shot:01_playing_no_cursor $(m 900 300) wait:1 $(m 940 320) wait:2 shot:02_pointer_shows_bar $(m 793 869) wait:1 shot:03_hover_chip_forward $(c 593 869) wait:2 shot:04_click_pause_chip $(m 400 736) wait:1 down $(m 900 736) wait:1 shot:05_dragging_seek_bar up wait:3 shot:06_after_seek_release $(c 593 869) wait:3 shot:07_click_play_chip $(c 960 300) wait:2 shot:08_click_video"
  else
    STEPS="$OPEN shot:01_playing key:Up wait:1 shot:02_bar key:Up key:Right wait:1 shot:03_scrub key:Return wait:2 shot:04_seeked key:Down key:Right key:Right key:Right key:Right key:Right key:Return wait:2 shot:05_audio_menu key:Escape key:Escape wait:1 shot:06_back_to_video"
  fi
  HSWAY_RES=$SIZE HSWAY_ENV="TVBENCH_TRACE=1 TVBENCH_CONFIG_DIR=$cfg PULSE_SERVER=unix:/run/user/$(id -u)/pulse/native PULSE_SINK=tvb1948 EGUI_VID_PULSE_AUDIO=1" HSWAY_STEPS="$STEPS" ~/.agents/bin/hsway 2 "$OUT/${MODE}_$SIZE" "$TARGET/tvbench"
  rm -rf "$cfg"
  exit 0
  ;;
esac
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

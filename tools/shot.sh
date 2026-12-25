#!/bin/bash
# One screenshot of the main window on the demo vault: tools/shot.sh OUT.png [dark|light] [WxH]
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
OUT=$(realpath -m "${1:?usage: shot.sh OUT.png [dark|light] [WxH]}")
gui_init "${2:-dark}" "${3:-1100x720}"
[ -z "${SHOT_NOTE:-}" ] || touch "$VAULT/$SHOT_NOTE"
app_start "$WORK/app.log"
wait_for "$WORK/app.log" "vault opened" 30 || { cat "$WORK/app.log" >&2; gdie "the app did not start"; }
sleep "${SHOT_WAIT:-3}"
shot "$OUT"
echo "$OUT rss_kb=$(awk '/VmRSS/{print $2}' /proc/$APP_PID/status)"

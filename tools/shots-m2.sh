#!/bin/bash
# Screenshots of the rich view, checklist, Settings and link popup on the demo vault: tools/shots-m2.sh OUTDIR dark|light
# Writes main, checklist, popup, narrow and settings shots.
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
OUT=$(realpath -m "${1:?usage: shots-m2.sh OUTDIR dark|light}")
THEME=${2:-dark}
mkdir -p "$OUT"
gui_init "$THEME" 1100x720
app_start "$WORK/app.log"
wait_for "$WORK/app.log" "vault opened" 30 || { cat "$WORK/app.log" >&2; gdie "the app did not start"; }
sleep 3
shot "$OUT/main-$THEME.png"
keys Down
sleep 0.8
shot "$OUT/checklist-$THEME.png"
# Settings drawer
vdesk sh wtype -M ctrl -k comma -m ctrl > /dev/null
sleep 1
shot "$OUT/settings-$THEME.png"
vdesk sh wtype -M ctrl -k comma -m ctrl > /dev/null
sleep 0.5
# The [[ popup in a new note
chord ctrl n
typed "# Kitchen notes"
keys Return
typed "Pick colors: [[Pai"
sleep 1
shot "$OUT/popup-$THEME.png"
echo "rss_kb=$(awk '/VmRSS/{print $2}' /proc/$APP_PID/status)"

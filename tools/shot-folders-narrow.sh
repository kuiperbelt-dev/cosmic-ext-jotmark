#!/bin/bash
# Folders in the narrow layout: tools/shot-folders-narrow.sh OUTDIR dark|light. A 420x720 window shows the folder
# list, a folder's right-click menu, the "Move to…" list and the new folder field.
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
. "$(dirname "$0")/vptr.sh"
OUT=$(realpath -m "${1:?usage: shot-folders-narrow.sh OUTDIR dark|light}")
THEME=${2:-dark}
mkdir -p "$OUT"
gui_init "$THEME" 420x720
vptr_up 420 720
app_start "$WORK/app.log"
wait_for "$WORK/app.log" "vault opened" 30 || { cat "$WORK/app.log" >&2; gdie "the app did not start"; }
sleep 3
click 32 24
sleep 0.5
shot "$OUT/narrow-folders-$THEME.png"
vptr move 80 229
vptr wait 0.3
vptr rightclick
sleep 0.8
shot "$OUT/narrow-folder-menu-$THEME.png"
click 130 338
sleep 0.8
shot "$OUT/narrow-move-$THEME.png"
keys Escape
sleep 0.5
click 376 137
typed "Projects"
shot "$OUT/narrow-new-folder-$THEME.png"
app_alive || gdie "the app stopped"

#!/bin/bash
# The narrow layout: tools/shot-narrow.sh OUTDIR dark|light. A 420x720 window shows the list, then a note.
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
OUT=$(realpath -m "${1:?usage: shot-narrow.sh OUTDIR dark|light}")
THEME=${2:-dark}
mkdir -p "$OUT"
gui_init "$THEME" 420x720
app_start "$WORK/app.log"
wait_for "$WORK/app.log" "vault opened" 30 || { cat "$WORK/app.log" >&2; gdie "the app did not start"; }
sleep 3
shot "$OUT/narrow-list-$THEME.png"
keys Return
sleep 1
shot "$OUT/narrow-note-$THEME.png"

#!/bin/bash
# The first-run Quick Note key offer and its Settings row, in vdesk: tools/shot-key.sh OUTDIR
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
OUT=$(realpath -m "${1:?usage: shot-key.sh OUTDIR}")
mkdir -p "$OUT"
for theme in dark light; do
    OFFER=1 gui_init "$theme" 1100x720
    app_start "$WORK/app.log"
    wait_for "$WORK/app.log" "vault opened" 30 || gdie "the app did not start"
    sleep 3
    shot "$OUT/key-offer-$theme.png"
    chord ctrl comma
    sleep 1
    shot "$OUT/key-settings-$theme.png"
    gui_cleanup
    GUI_PIDS=()
    VD_UP=0
    WORK=
done

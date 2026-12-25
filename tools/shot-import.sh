#!/bin/bash
# Google Keep import in vdesk with real clicks and the portal's file chooser: tools/shot-import.sh OUTDIR
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
. "$GUI_HERE/vptr.sh"
OUT=$(realpath -m "${1:?usage: shot-import.sh OUTDIR}")
mkdir -p "$OUT"
for theme in dark light; do
    gui_init "$theme" 1100x720
    "$GUI_HERE/make-demo-takeout.py" "$WORK/takeout.zip"
    vdesk portal > /dev/null
    vdesk choose "$WORK/takeout.zip"
    vptr_up 1100 720
    app_start "$WORK/app.log"
    wait_for "$WORK/app.log" "vault opened" 30 || gdie "the app did not start"
    sleep 3
    click() { vptr "move $1 $2"; vptr down; vptr up; sleep 0.8; }
    click 86 27
    shot "$OUT/file-menu-$theme.png"
    click ${IMPORT_AT:-165 127}
    shot "$OUT/import-choose-$theme.png"
    click ${ZIP_AT:-767 408}
    sleep 2
    shot "$OUT/import-preview-$theme.png"
    click ${GO_AT:-772 475}
    sleep 2
    shot "$OUT/import-done-$theme.png"
    gui_cleanup
    GUI_PIDS=()
    VD_UP=0
    WORK=
    [ -z "${ONE:-}" ] || break
done

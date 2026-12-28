#!/bin/bash
# Google Keep import in vdesk with real clicks: tools/shot-import.sh OUTDIR
# The export is found in a made-up download folder, and later picked with the portal's file chooser. Takeout is never
# opened: a stand-in for xdg-open writes down the address it is handed.
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
. "$GUI_HERE/vptr.sh"
OUT=$(realpath -m "${1:?usage: shot-import.sh OUTDIR}")
mkdir -p "$OUT"
REAL_PATH=$PATH
for theme in dark light; do
    export PATH=$REAL_PATH
    gui_init "$theme" 1100x720
    mkdir -p "$HOME_DIR/Downloads" "$WORK/bin"
    echo 'XDG_DOWNLOAD_DIR="$HOME/Downloads"' > "$HOME_DIR/.config/user-dirs.dirs"
    printf '#!/bin/sh\necho "$1" >> "%s"\n' "$WORK/opened" > "$WORK/bin/xdg-open"
    chmod +x "$WORK/bin/xdg-open"
    "$GUI_HERE/make-demo-takeout.py" "$WORK/takeout.zip"
    vdesk portal > /dev/null
    vdesk choose "$WORK/takeout.zip"
    vptr_up 1100 720
    export PATH=$WORK/bin:$REAL_PATH
    app_start "$WORK/app.log"
    export PATH=$REAL_PATH
    wait_for "$WORK/app.log" "vault opened" 30 || gdie "the app did not start"
    sleep 3
    click() { vptr "move $1 $2"; vptr down; vptr up; sleep 0.8; }
    open_import() {
        click 86 27
        click ${IMPORT_AT:-165 163}
    }
    open_import
    shot "$OUT/import-choose-$theme.png"
    [ "${STOP:-}" = choose ] && { cp "$OUT/import-choose-$theme.png" "$OUT/stop.png"; break; }
    click ${TAKEOUT_AT:-376 287}
    wait_for "$WORK/opened" . 5 || gdie "Open Google Takeout opened nothing"
    [ "$(cat "$WORK/opened")" = "https://takeout.google.com/settings/takeout/custom/keep" ] || gdie "another address was opened"
    cp "$WORK/takeout.zip" "$HOME_DIR/Downloads/takeout-20261227T162503Z-1-001.zip"
    wait_for "$WORK/app.log" "an export is in the download folder" 10 || gdie "the export was not found"
    sleep 1
    shot "$OUT/import-found-$theme.png"
    [ "${STOP:-}" = found ] && break
    click ${FOUND_AT:-404 421}
    sleep 1
    shot "$OUT/import-preview-$theme.png"
    [ "${STOP:-}" = preview ] && break
    click ${ARCHIVED_AT:-400 314}
    shot "$OUT/import-preview-without-archived-$theme.png"
    [ "${STOP:-}" = without ] && break
    click ${GO_AT:-772 486}
    sleep 2
    shot "$OUT/import-done-$theme.png"
    [ "${STOP:-}" = done ] && break
    # A later import brings just the archived notes, this time through the file chooser.
    click ${CLOSE_AT:-777 476}
    open_import
    click ${ZIP_AT:-767 486}
    sleep 2
    shot "$OUT/import-again-$theme.png"
    gui_cleanup
    GUI_PIDS=()
    VD_UP=0
    WORK=
    [ -z "${ONE:-}" ] || break
done

#!/bin/bash
# View menu, keyboard shortcuts, About, the empty folder and a 360 px window, in vdesk: tools/shot-finish.sh OUTDIR
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
. "$GUI_HERE/vptr.sh"
OUT=$(realpath -m "${1:?usage: shot-finish.sh OUTDIR}")
mkdir -p "$OUT"
click() { vptr "move $1 $2"; vptr down; vptr up; sleep 0.8; }
finish() {
    gui_cleanup
    GUI_PIDS=()
    VD_UP=0
    WORK=
}
run() {
    wait_for "$WORK/app.log" "vault opened" 30 || gdie "the app did not start"
    sleep 3
}
for theme in ${THEMES:-dark light}; do
    OFFER=0
    gui_init "$theme" 1100x720
    vptr_up 1100 720
    mkdir -p "$HOME_DIR/.local/share/icons/hicolor/scalable/apps"
    cp "$GUI_REPO"/res/io.github.prestonbrown.cosmic_ext_jotmark.svg "$HOME_DIR/.local/share/icons/hicolor/scalable/apps/"
    app_start "$WORK/app.log"
    run
    click ${VIEW_X:-178} 27
    shot "$OUT/view-menu-$theme.png"
    click ${VIEW_X:-178} 27
    chord ctrl question
    sleep 1
    shot "$OUT/shortcuts-$theme.png"
    keys Escape
    click ${VIEW_X:-178} 27
    click ${ABOUT_X:-230} ${ABOUT_Y:-201}
    sleep 1
    shot "$OUT/about-$theme.png"
    finish

    gui_init "$theme" 1100x720
    find "$VAULT" -mindepth 1 -delete
    app_start "$WORK/app.log"
    run
    shot "$OUT/empty-$theme.png"
    finish

    gui_init "$theme" 360x640
    long="$VAULT/Home/A very long note name that goes on well past the width of a narrow window.md"
    printf '# A very long note title that goes on well past the width of a narrow window\n\ntext\n' > "$long"
    OFFER=1
    app_start "$WORK/app.log"
    run
    shot "$OUT/narrow-list-$theme.png"
    keys Return
    sleep 0.5
    shot "$OUT/narrow-note-$theme.png"
    keys Escape
    keys F9
    shot "$OUT/narrow-folders-$theme.png"
    keys F9
    chord ctrl comma
    sleep 1
    shot "$OUT/narrow-settings-$theme.png"
    finish
done

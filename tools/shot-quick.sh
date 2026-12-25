#!/bin/bash
# Quick Note in vdesk: types a note, screenshots it, closes with Escape and checks the file.
# tools/shot-quick.sh OUTDIR
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
OUT=$(realpath -m "${1:?usage: shot-quick.sh OUTDIR}")
mkdir -p "$OUT"
for theme in dark light; do
    gui_init "$theme" 700x500
    app_start "$WORK/quick.log" quick-note
    sleep 3
    typed "Call the framer"
    keys Return
    typed "- [ ] bring the measurements"
    shot "$OUT/quick-note-$theme.png"
    keys Escape
    for _ in $(seq 50); do app_alive || break; sleep 0.1; done
    app_alive && gdie "Escape did not close the window"
    grep -qx -- '- \[ \] bring the measurements' "$VAULT/Quick Notes/Call the framer.md" || gdie "the note was not saved"
    gsay "$theme: saved"
    gui_cleanup
    GUI_PIDS=()
    VD_UP=0
    WORK=
done

# The close button and a plain kill save too.
. "$GUI_HERE/vptr.sh"
for way in button kill; do
    gui_init dark 700x500
    vptr_up 700 500
    app_start "$WORK/quick.log" quick-note
    sleep 3
    typed "Saved by $way"
    if [ "$way" = button ]; then vptr "move 555 107"; vptr "down"; vptr "up"; else kill "$APP_PID"; fi
    for _ in $(seq 50); do app_alive || break; sleep 0.1; done
    app_alive && gdie "$way did not end the window"
    grep -qx "Saved by $way" "$VAULT/Quick Notes/Saved by $way.md" || gdie "$way did not save"
    gsay "$way: saved"
    gui_cleanup
    GUI_PIDS=()
    VD_UP=0
    WORK=
done

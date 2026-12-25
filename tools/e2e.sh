#!/bin/bash
# Drives the window in vdesk on a made-up vault: new note, typing, list continuation, checklist keys,
# autosave, rename after the title, an outside edit, search. Exits non-zero on the first failed check.
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
gui_init dark 1100x720
app_start "$WORK/app.log"
wait_for "$WORK/app.log" "vault opened" 30 || { cat "$WORK/app.log" >&2; gdie "the app did not start"; }
sleep 3
check() { # check DESC COMMAND...
    local d=$1; shift
    if "$@"; then gsay "ok: $d"; else gdie "$d"; fi
}
chord ctrl n
typed "# Trip plan"
keys Return
typed "- [ ] tent"
keys Return
typed "stove"
sleep 2.5
F="$VAULT/Trip plan.md"
check "autosave named the file after the title" test -f "$F"
check "no Untitled left" test ! -e "$VAULT/Untitled.md"
check "Enter continued the checklist" grep -qx -- '- \[ \] stove' "$F"
chord ctrl Return
sleep 2.5
check "Ctrl+Enter checked the item" grep -qx -- '- \[x\] stove' "$F"
shot "${E2E_SHOT:-$WORK/after-typing.png}"
# An outside edit of the open note shows up in the editor and the file.
printf '# Trip plan\n\noutside line\n' > "$F"
sleep 2
shot "${E2E_SHOT2:-$WORK/after-outside.png}"
# Search finds a note by its text.
chord ctrl f
typed "plumber"
sleep 1
shot "${E2E_SHOT3:-$WORK/search.png}"
check "the app is still running" app_alive

# Text typed just before the process is stopped, or before the compositor goes, is saved.
# restart NAME: a new window on a new note with the text typed and not yet autosaved.
restart() {
    app_start "$WORK/$1.log"
    wait_for "$WORK/$1.log" "vault opened" 30 || { cat "$WORK/$1.log" >&2; gdie "the app did not start"; }
    sleep 3
    chord ctrl n
    typed "# $1"
}
gone() { for _ in $(seq 100); do app_alive || return 0; sleep 0.1; done; return 1; }
has_text() { grep -rqx -- "# $1" "$VAULT"; }

kill "$APP_PID"
gone || gdie "kill did not end the first window"
restart "Stopped by kill"
kill "$APP_PID"
check "kill ended the window" gone
check "kill lost no text" has_text "Stopped by kill"

# Quitting with a menu open, or just after one, saves the text and ends without a crash.
. "$GUI_HERE/vptr.sh"
vptr_up 1100 720
click() { vptr "move $1 $2"; vptr down; vptr up; sleep 0.3; }
ended_cleanly() { gone && wait "$APP_PID"; }
FILE_MENU="83 27" QUIT_ITEM="${QUIT_AT:-150 200}" VIEW_MENU="178 27" CLOSE_BUTTON="1076 24"

restart "Quit from the menu"
click $FILE_MENU
click $QUIT_ITEM
check "Quit in the menu ended the window cleanly" ended_cleanly
check "Quit in the menu lost no text" has_text "Quit from the menu"

restart "Quit by key"
click $VIEW_MENU
chord ctrl q
check "Ctrl+Q with a menu open ended the window cleanly" ended_cleanly
check "Ctrl+Q with a menu open lost no text" has_text "Quit by key"

restart "Closed by the button"
click $VIEW_MENU
click $VIEW_MENU
click $CLOSE_BUTTON
check "the close button after a menu ended the window cleanly" ended_cleanly
check "the close button lost no text" has_text "Closed by the button"

app_start "$WORK/quick.log" quick-note
sleep 3
typed "# Quick quit"
chord ctrl q
check "Ctrl+Q ended Quick Note cleanly" ended_cleanly
check "Quick Note saved its text" has_text "Quick quit"

restart "Compositor gone"
vdesk stop > /dev/null
VD_UP=0
check "the window ended with the compositor" gone
check "a lost compositor lost no text" has_text "Compositor gone"
echo PASS

#!/bin/bash
# When a new note's file gets its name, in vdesk with real keys: not while its first line is written, but at Enter,
# when it is left and when the window is closed. A killed app leaves Untitled with all its text.
# Runs with either editor (NEW_EDITOR=1). Coordinates are for the 1100x720 window on the demo vault.
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
. "$(dirname "$0")/vptr.sh"
gui_init dark 1100x720
vptr_up 1100 720
check() { local d=$1; shift; if "$@"; then gsay "ok: $d"; else ls "$VAULT" >&2; gdie "$d"; fi; }
holds() { [ "$(cat "$VAULT/$1")" = "$2" ]; }
none() { [ ! -e "$VAULT/$1" ]; }
ended() { for _ in $(seq 100); do app_alive || return 0; sleep 0.1; done; return 1; }
start() {
    app_start "$WORK/$1.log"
    wait_for "$WORK/$1.log" "vault opened" 30 || gdie "the app did not start"
    sleep 2
}

start one
chord ctrl n
typed "Shop"
sleep 2.5
check "half a title is saved as Untitled" holds Untitled.md "Shop"
typed "ping list"
keys Return
sleep 2.5
check "Enter names the file" holds "Shopping list.md" "Shopping list"
check "and Untitled is gone" none Untitled.md
typed "milk"
sleep 2.5
check "the text goes on in it" holds "Shopping list.md" $'Shopping list\nmilk'

chord ctrl n
typed "# Left alone"
sleep 2.5
check "nor is half a heading a name" holds Untitled.md "# Left alone"
click 380 180
sleep 1
check "another note names the one that is left" holds "Left alone.md" "# Left alone"

chord ctrl n
typed "Closed early"
click 1076 24
check "the window closed" ended
check "closing names the note" holds "Closed early.md" "Closed early"
check "no Untitled is left" none Untitled.md

start two
chord ctrl n
typed "Killed"
sleep 2.5
kill -9 "$APP_PID"
check "the app was killed" ended
check "a killed app leaves Untitled with its text" holds Untitled.md "Killed"
gsay PASS

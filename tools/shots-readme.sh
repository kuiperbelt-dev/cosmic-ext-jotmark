#!/bin/bash
# The pictures main.png and cards.png of the README and the store page, on the made-up notes: tools/shots-readme.sh OUTDIR
set -euo pipefail
cd "$(dirname "$0")/.."
. tools/gui-lib.sh
. tools/vptr.sh
OUT=$(mkdir -p "${1:?usage: shots-readme.sh OUTDIR}" && realpath "$1")
gui_init dark 1100x720
vptr_up 1100 720
# color NAME NOTE: colors a note and keeps its time.
color() {
    touch -r "$VAULT/$2" "$WORK/time"
    if [ "$(head -n 1 "$VAULT/$2")" = --- ]; then
        sed -i "1a color: $1" "$VAULT/$2"
    else
        sed -i "1i ---\ncolor: $1\n---" "$VAULT/$2"
    fi
    touch -r "$WORK/time" "$VAULT/$2"
}
color blue "Home/Kitchen renovation.md"
color green "Travel/Camping trip.md"
color yellow "Recipes/Starter feeding schedule.md"
color purple "Home/Gift ideas.md"
color green "Garden/Garden plan 2027.md"
app_start "$WORK/app.log"
wait_for "$WORK/app.log" "vault opened" 30 || gdie "the app did not start"
sleep 3
shot "$OUT/main.png"
# The button for the cards, by the list's title.
click 380 76
vptr move 640 715
sleep 1.5
shot "$OUT/cards.png"
app_alive || gdie "the app ended"

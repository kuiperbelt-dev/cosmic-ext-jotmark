#!/bin/bash
# Each note keeps its own scroll place, in vdesk with a real wheel: two long notes, clicked by turns.
#   E2E_SHOTS=DIR keeps the pictures
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
. "$(dirname "$0")/vptr.sh"
gui_init dark 1100x720
rm -rf "$VAULT"
mkdir -p "$VAULT"
long() { printf '# %s\n\n' "$1"; for i in $(seq 1 "$2"); do printf '%s line %s of the text\n\n' "$1" "$i"; done; }
long Boats 80 > "$VAULT/Boats.md"
long Apples 120 > "$VAULT/Apples.md"
printf '# Short\n\nOne line.\n' > "$VAULT/Short.md"
touch -d '2026-01-03 12:00' "$VAULT/Boats.md"
touch -d '2026-01-02 12:00' "$VAULT/Apples.md"
touch -d '2026-01-01 12:00' "$VAULT/Short.md"
vptr_up 1100 720
app_start "$WORK/app.log"
wait_for "$WORK/app.log" "vault opened" 30 || gdie "the app did not start"
sleep 3
OUTD=${E2E_SHOTS:-$WORK}
mkdir -p "$OUTD"
LIST_X=${LIST_X:-330}
ROW1=${ROW1:-180} ROW2=${ROW2:-255} ROW3=${ROW3:-330}
# The note's text alone, without its scroll bar and the column where the caret blinks.
note() { vptr move 760 700; sleep 1.5; shot "$OUTD/$1.png"; ffmpeg -y -loglevel error -i "$OUTD/$1.png" -vf crop=430:480:570:180 -f rawvideo "$WORK/$1.raw"; }
same() { cmp -s "$WORK/$1.raw" "$WORK/$2.raw"; }
wheel() { vptr move 760 400; vptr wait 0.2; vptr scroll "$1"; sleep 0.6; }
row() { click "$LIST_X" "$1"; }
check() { local d=$1; shift; if "$@"; then gsay "ok: $d"; else gdie "$d"; fi; }
not() { ! "$@"; }

row "$ROW1"; note boats-top
row "$ROW2"; note apples-top
check "two notes look different" not same boats-top apples-top
row "$ROW1"; wheel 12; note boats-down
check "the wheel scrolls" not same boats-top boats-down
row "$ROW2"; note apples-first
check "another note starts at its top" same apples-first apples-top
wheel 25; note apples-down
row "$ROW1"; note boats-back
check "the first note is where it was left" same boats-back boats-down
row "$ROW3"; row "$ROW2"; note apples-back
check "also after a short note in between" same apples-back apples-down
check "the app is running" app_alive
gsay PASS
